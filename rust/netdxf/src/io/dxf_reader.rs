use std::io::{BufReader, Read, Seek, SeekFrom};

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

use crate::aci_color::AciColor;
use crate::blocks::{Block, BlockTypeFlags};
use crate::clipping_boundary::ClippingBoundary;
use crate::clipping_boundary_type::ClippingBoundaryType;
use crate::dxf_class::DxfClass;
use crate::dxf_document::DxfDocument;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::*;
use crate::error::{DxfError, Result};
use crate::header::{AttMode, DxfVersion, HeaderVariable, HeaderVariableCode, HeaderVariableValue, PointShape};
use crate::io::binary_code_value_reader::{BinaryCodeValueReader, BINARY_DXF_SENTINEL};
use crate::io::code_value_reader::{decode_hex, ICodeValueReader};
use crate::io::dxf_mtext_columns::DxfMTextColumns;
use crate::io::dxf_tag::DxfTag as IoDxfTag;
use crate::io::text_code_value_reader::TextCodeValueReader;
use crate::lineweight::Lineweight;
use crate::math_helper::MathHelper;
use crate::objects::*;
use crate::tables::*;
use crate::transparency::Transparency;
use crate::units::*;
use crate::vector2::Vector2;
use crate::vector3::Vector3;
use crate::x_data::XData;
use crate::x_data_code::XDataCode;
use crate::x_data_record::{XDataRecord, XDataValue};

/// High-performance DXF file reader supporting ASCII and Binary formats (`netDxf.IO.DxfReader`).
pub struct DxfReader;

impl DxfReader {
    /// Checks whether a stream is binary DXF and extracts `$ACADVER`.
    /// Always restores the stream position to its original offset.
    pub fn check_version<R: Read + Seek>(stream: R) -> Result<(DxfVersion, bool)> {
        let (ver, is_bin, _) = Self::check_version_and_code_page(stream)?;
        Ok((ver, is_bin))
    }

    fn check_version_and_code_page<R: Read + Seek>(
        mut stream: R,
    ) -> Result<(DxfVersion, bool, Option<String>)> {
        let start_pos = stream.stream_position()?;
        let mut sentinel = [0u8; 22];
        let is_binary = match stream.read_exact(&mut sentinel) {
            Ok(()) => &sentinel == BINARY_DXF_SENTINEL,
            Err(_) => false,
        };
        stream.seek(SeekFrom::Start(start_pos))?;

        let probe_res = {
            let buf = BufReader::new(&mut stream);
            if is_binary {
                match BinaryCodeValueReader::new(buf, WINDOWS_1252, false) {
                    Ok(mut reader) => {
                        reader.set_skip_comments(true);
                        Self::scan_header_probe(&mut reader)
                    }
                    Err(_) => Ok((DxfVersion::Unknown, None)),
                }
            } else {
                let mut reader = TextCodeValueReader::new(buf, WINDOWS_1252);
                reader.set_skip_comments(true);
                Self::scan_header_probe(&mut reader)
            }
        };

        stream.seek(SeekFrom::Start(start_pos))?;
        match probe_res {
            Ok((version, cp)) => Ok((version, is_binary, cp)),
            Err(_) => Ok((DxfVersion::Unknown, false, None)),
        }
    }

    fn scan_header_probe(reader: &mut dyn ICodeValueReader) -> Result<(DxfVersion, Option<String>)> {
        let mut version = DxfVersion::Unknown;
        let mut code_page: Option<String> = None;
        let mut in_section = false;
        let mut in_header = false;
        let mut expect_section_name = false;
        while match reader.next() {
            Ok(true) => true,
            Ok(false) => false,
            Err(e) => {
                if version != DxfVersion::Unknown {
                    return Ok((version, code_page));
                }
                return Err(e);
            }
        } {
            let code = reader.code();
            if expect_section_name {
                expect_section_name = false;
                if code == 2 {
                    in_section = true;
                    in_header = reader
                        .value()
                        .as_str()
                        .eq_ignore_ascii_case(DxfObjectCode::HEADER_SECTION);
                } else {
                    in_section = false;
                    in_header = false;
                }
                continue;
            }
            if code == 0 {
                let s = reader.value().as_str();
                if s.eq_ignore_ascii_case(DxfObjectCode::BEGIN_SECTION) && !in_section {
                    expect_section_name = true;
                } else if s.eq_ignore_ascii_case(DxfObjectCode::END_SECTION) {
                    if in_header {
                        break;
                    }
                    in_section = false;
                    in_header = false;
                } else if s.eq_ignore_ascii_case(DxfObjectCode::END_OF_FILE) {
                    break;
                }
            } else if in_header && code == 9 {
                let var_name = reader.value().as_str();
                if var_name.eq_ignore_ascii_case(HeaderVariableCode::ACAD_VER) {
                    if reader.next()? && reader.code() == 1 {
                        version = DxfVersion::from_code(reader.value().as_str());
                    }
                    if version.uses_utf8() {
                        break;
                    }
                } else if var_name.eq_ignore_ascii_case(HeaderVariableCode::DWG_CODE_PAGE)
                    && reader.next()?
                    && reader.code() == 3
                {
                    code_page = Some(reader.value().as_str().to_string());
                }
                if version != DxfVersion::Unknown && code_page.is_some() {
                    break;
                }
            }
        }
        Ok((version, code_page))
    }

    /// Reads an entire DXF document from any seekable reader (ASCII or Binary).
    pub fn read<R: Read + Seek>(mut stream: R) -> Result<DxfDocument> {
        let (version, is_binary, code_page) = Self::check_version_and_code_page(&mut stream)?;
        let encoding: &'static Encoding = if version.uses_utf8() {
            UTF_8
        } else if let Some(ref cp) = code_page {
            crate::io::DxfR12Codec::resolve_encoding(cp)
        } else {
            WINDOWS_1252
        };

        let buf = BufReader::with_capacity(64 * 1024, stream);
        if is_binary {
            let mut reader = BinaryCodeValueReader::new(buf, encoding, false)?;
            Self::read_document(&mut reader)
        } else {
            let mut reader = TextCodeValueReader::new(buf, encoding);
            Self::read_document(&mut reader)
        }
    }

    fn read_document(reader: &mut dyn ICodeValueReader) -> Result<DxfDocument> {
        let mut doc = DxfDocument::new();
        doc.comments.clear();

        if !reader.next()? {
            return Err(DxfError::UnexpectedEof);
        }

        while !reader.is_eof() {
            let code = reader.code();
            if code == 999 {
                doc.comments.push(reader.value().as_str().to_string());
                if !reader.next()? {
                    break;
                }
                continue;
            }

            if code == 0 {
                let val = reader.value().as_str().to_ascii_uppercase();
                if val == DxfObjectCode::END_OF_FILE {
                    break;
                }
                if val == DxfObjectCode::BEGIN_SECTION {
                    reader.set_skip_comments(true);
                    if !reader.next()? {
                        break;
                    }
                    if reader.code() == 2 {
                        let section = reader.value().as_str().to_ascii_uppercase();
                        match section.as_str() {
                            DxfObjectCode::HEADER_SECTION => Self::read_header(reader, &mut doc)?,
                            DxfObjectCode::CLASSES_SECTION => Self::read_classes(reader, &mut doc)?,
                            DxfObjectCode::TABLES_SECTION => Self::read_tables(reader, &mut doc)?,
                            DxfObjectCode::BLOCKS_SECTION => Self::read_blocks(reader, &mut doc)?,
                            DxfObjectCode::ENTITIES_SECTION => Self::read_entities(reader, &mut doc)?,
                            DxfObjectCode::OBJECTS_SECTION => Self::read_objects(reader, &mut doc)?,
                            DxfObjectCode::THUMBNAIL_IMAGE_SECTION => {
                                Self::read_thumbnail(reader, &mut doc)?
                            }
                            _ => Self::skip_section(reader)?,
                        }
                    }
                }
            }

            if !reader.next()? {
                break;
            }
        }

        // Update num_handles from handle_seed if present
        if let Ok(seed) = u64::from_str_radix(doc.drawing_variables.handle_seed.trim(), 16) {
            if seed > doc.num_handles {
                doc.num_handles = seed;
            }
        }

        Ok(doc)
    }

    #[inline]
    fn at_section_end(reader: &dyn ICodeValueReader) -> bool {
        reader.is_eof()
            || (reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_SECTION))
    }

    fn skip_section(reader: &mut dyn ICodeValueReader) -> Result<()> {
        while reader.next()? {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_SECTION)
            {
                return Ok(());
            }
        }
        Ok(())
    }

    fn read_header(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !Self::at_section_end(reader) {
            if reader.code() == 9 {
                let var_name = reader.value().as_str().to_ascii_uppercase();
                if !reader.next()? {
                    break;
                }
                let hv = &mut doc.drawing_variables;
                match var_name.as_str() {
                    HeaderVariableCode::ACAD_VER => {
                        hv.acad_ver = DxfVersion::from_code(reader.value().as_str());
                    }
                    HeaderVariableCode::DWG_CODE_PAGE => {
                        hv.dwg_code_page = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::LAST_SAVED_BY => {
                        hv.last_saved_by = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::HANDLE_SEED => {
                        hv.handle_seed = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::ANGBASE => hv.angbase = reader.value().as_f64(),
                    HeaderVariableCode::ANGDIR => {
                        if let Some(d) = AngleDirection::from_i16(reader.value().as_i16()) {
                            hv.angdir = d;
                        }
                    }
                    HeaderVariableCode::ATT_MODE => {
                        if let Some(m) = AttMode::from_i16(reader.value().as_i16()) {
                            hv.att_mode = m;
                        }
                    }
                    HeaderVariableCode::A_UNITS => {
                        if let Some(u) = AngleUnitType::from_i16(reader.value().as_i16()) {
                            hv.a_units = u;
                        }
                    }
                    HeaderVariableCode::A_UPREC => hv.a_uprec = reader.value().as_i16(),
                    HeaderVariableCode::CE_COLOR => {
                        hv.ce_color = AciColor::from_cad_index(reader.value().as_i16());
                    }
                    HeaderVariableCode::CE_LT_SCALE => hv.ce_lt_scale = reader.value().as_f64(),
                    HeaderVariableCode::CE_LTYPE => {
                        hv.ce_ltype = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::CE_LWEIGHT => {
                        if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                            hv.ce_lweight = lw;
                        }
                    }
                    HeaderVariableCode::C_LAYER => {
                        hv.c_layer = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::CML_JUST => {
                        if let Some(j) = MLineJustification::from_i16(reader.value().as_i16()) {
                            hv.cml_just = j;
                        }
                    }
                    HeaderVariableCode::CML_SCALE => hv.cml_scale = reader.value().as_f64(),
                    HeaderVariableCode::CML_STYLE => {
                        hv.cml_style = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::DIM_STYLE => {
                        hv.dim_style = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::TEXT_SIZE => hv.text_size = reader.value().as_f64(),
                    HeaderVariableCode::TEXT_STYLE => {
                        hv.text_style = reader.value().as_str().to_string();
                    }
                    HeaderVariableCode::L_UNITS => {
                        if let Some(u) = LinearUnitType::from_i16(reader.value().as_i16()) {
                            hv.l_units = u;
                        }
                    }
                    HeaderVariableCode::L_UPREC => hv.l_uprec = reader.value().as_i16(),
                    HeaderVariableCode::MIRR_TEXT => hv.mirr_text = reader.value().as_bool(),
                    HeaderVariableCode::EXTNAMES => hv.extnames = reader.value().as_bool(),
                    HeaderVariableCode::INS_UNITS => {
                        if let Some(u) = DrawingUnits::from_i16(reader.value().as_i16()) {
                            hv.ins_units = u;
                        }
                    }
                    HeaderVariableCode::LT_SCALE => hv.lt_scale = reader.value().as_f64(),
                    HeaderVariableCode::LW_DISPLAY => hv.lw_display = reader.value().as_bool(),
                    HeaderVariableCode::PD_MODE => {
                        if let Some(p) = PointShape::from_i16(reader.value().as_i16()) {
                            hv.pd_mode = p;
                        }
                    }
                    HeaderVariableCode::PD_SIZE => hv.pd_size = reader.value().as_f64(),
                    HeaderVariableCode::P_LINE_GEN => hv.p_line_gen = reader.value().as_i16(),
                    HeaderVariableCode::PS_LT_SCALE => hv.ps_lt_scale = reader.value().as_i16(),
                    HeaderVariableCode::SPLINE_SEGS => hv.spline_segs = reader.value().as_i16(),
                    HeaderVariableCode::SURF_U => hv.surf_u = reader.value().as_i16(),
                    HeaderVariableCode::SURF_V => hv.surf_v = reader.value().as_i16(),
                    HeaderVariableCode::TD_CREATE => {
                        if let Ok(t) = DrawingTime::from_julian_calendar(reader.value().as_f64()) {
                            hv.td_create = t;
                        }
                    }
                    HeaderVariableCode::TDU_CREATE => {
                        if let Ok(t) = DrawingTime::from_julian_calendar(reader.value().as_f64()) {
                            hv.tdu_create = t;
                        }
                    }
                    HeaderVariableCode::TD_UPDATE => {
                        if let Ok(t) = DrawingTime::from_julian_calendar(reader.value().as_f64()) {
                            hv.td_update = t;
                        }
                    }
                    HeaderVariableCode::TDU_UPDATE => {
                        if let Ok(t) = DrawingTime::from_julian_calendar(reader.value().as_f64()) {
                            hv.tdu_update = t;
                        }
                    }
                    HeaderVariableCode::TDIN_DWG => {
                        if let Ok(d) = DrawingTime::editing_time(reader.value().as_f64()) {
                            hv.tdin_dwg = d;
                        }
                    }
                    HeaderVariableCode::INS_BASE
                    | HeaderVariableCode::UCS_ORG
                    | HeaderVariableCode::UCS_X_DIR
                    | HeaderVariableCode::UCS_Y_DIR => {
                        let mut v = Vector3::ZERO;
                        while matches!(reader.code(), 10 | 20 | 30) {
                            match reader.code() {
                                10 => v.x = reader.value().as_f64(),
                                20 => v.y = reader.value().as_f64(),
                                30 => v.z = reader.value().as_f64(),
                                _ => {}
                            }
                            if !reader.next()? {
                                break;
                            }
                        }
                        match var_name.as_str() {
                            HeaderVariableCode::INS_BASE => hv.ins_base = v,
                            HeaderVariableCode::UCS_ORG => hv.ucs_org = v,
                            HeaderVariableCode::UCS_X_DIR => hv.ucs_x_dir = v,
                            HeaderVariableCode::UCS_Y_DIR => hv.ucs_y_dir = v,
                            _ => {}
                        }
                        continue;
                    }
                    _ => {
                        // Store unrecognized header variable as custom variable
                        let code = reader.code();
                        if code == 10 {
                            let mut v = Vector3::new(reader.value().as_f64(), 0.0, 0.0);
                            let mut has_y = false;
                            let mut has_z = false;
                            while reader.next()? {
                                match reader.code() {
                                    20 => {
                                        v.y = reader.value().as_f64();
                                        has_y = true;
                                    }
                                    30 => {
                                        v.z = reader.value().as_f64();
                                        has_z = true;
                                    }
                                    _ => break,
                                }
                            }
                            let (group_code, val) = if has_z {
                                (30, HeaderVariableValue::Vector3(v))
                            } else if has_y {
                                (20, HeaderVariableValue::Vector3(v))
                            } else {
                                (10, HeaderVariableValue::Float(v.x))
                            };
                            hv.custom_variables.insert(
                                var_name.clone(),
                                HeaderVariable::new(var_name, group_code, val),
                            );
                            continue;
                        }
                        let val = match crate::io::dxf_group_code::DxfGroupCode::try_get_value_type(code) {
                            Some(crate::io::dxf_group_code::DxfTagValueType::Double) => {
                                HeaderVariableValue::Float(reader.value().as_f64())
                            }
                            Some(crate::io::dxf_group_code::DxfTagValueType::Int16) => {
                                HeaderVariableValue::Int16(reader.value().as_i16())
                            }
                            Some(crate::io::dxf_group_code::DxfTagValueType::Int32) => {
                                HeaderVariableValue::Int32(reader.value().as_i32())
                            }
                            Some(crate::io::dxf_group_code::DxfTagValueType::Boolean) => {
                                HeaderVariableValue::Bool(reader.value().as_bool())
                            }
                            _ => match reader.value() {
                                crate::io::CodeValue::Double(d) => HeaderVariableValue::Float(*d),
                                crate::io::CodeValue::Int16(n) => HeaderVariableValue::Int16(*n),
                                crate::io::CodeValue::Int32(n) => HeaderVariableValue::Int32(*n),
                                crate::io::CodeValue::Bool(b) => HeaderVariableValue::Bool(*b),
                                other => HeaderVariableValue::String(other.to_string_value()),
                            },
                        };
                        hv.custom_variables
                            .insert(var_name.clone(), HeaderVariable::new(var_name, code, val));
                    }
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_classes(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !Self::at_section_end(reader) {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::CLASS)
            {
                let mut cls = DxfClass::new("", "", "");
                while reader.next()? {
                    if reader.code() == 0 {
                        break;
                    }
                    match reader.code() {
                        1 => cls.dxf_name = reader.value().as_str().to_string(),
                        2 => cls.cpp_class_name = reader.value().as_str().to_string(),
                        3 => cls.application_name = reader.value().as_str().to_string(),
                        90 => cls.proxy_capabilities = reader.value().as_i32(),
                        91 => cls.instance_count = reader.value().as_i32(),
                        280 => cls.was_a_proxy = reader.value().as_i16() != 0,
                        281 => cls.is_an_entity = reader.value().as_i16() != 0,
                        _ => {}
                    }
                }
                if !cls.dxf_name.is_empty() {
                    doc.classes.push(cls);
                }
                continue;
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_tables(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !Self::at_section_end(reader) {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::TABLE)
            {
                if !reader.next()? {
                    break;
                }
                let table_name = if reader.code() == 2 {
                    reader.value().as_str().to_ascii_uppercase()
                } else {
                    String::new()
                };
                match table_name.as_str() {
                    DxfObjectCode::LAYER_TABLE => Self::read_layers_table(reader, doc)?,
                    DxfObjectCode::LINETYPE_TABLE => Self::read_linetypes_table(reader, doc)?,
                    DxfObjectCode::TEXT_STYLE_TABLE => Self::read_styles_table(reader, doc)?,
                    DxfObjectCode::DIMENSION_STYLE_TABLE => Self::read_dimstyles_table(reader, doc)?,
                    DxfObjectCode::APPLICATION_ID_TABLE => Self::read_appids_table(reader, doc)?,
                    DxfObjectCode::UCS_TABLE => Self::read_ucs_table(reader, doc)?,
                    DxfObjectCode::VIEW_TABLE => Self::read_views_table(reader, doc)?,
                    DxfObjectCode::VPORT_TABLE => Self::read_vports_table(reader, doc)?,
                    DxfObjectCode::BLOCK_RECORD_TABLE => Self::read_block_records_table(reader, doc)?,
                    _ => Self::skip_table(reader)?,
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn skip_table(reader: &mut dyn ICodeValueReader) -> Result<()> {
        while reader.next()? {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_TABLE)
            {
                return Ok(());
            }
        }
        Ok(())
    }

    fn read_appids_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str();
                if s.eq_ignore_ascii_case(DxfObjectCode::END_TABLE) {
                    return Ok(());
                }
                if s.eq_ignore_ascii_case(DxfObjectCode::APP_ID) {
                    let mut name = String::new();
                    let mut handle = None;
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(mut app) = ApplicationRegistry::new(&name) {
                            app.table.object.handle = handle;
                            doc.application_registries.insert(app);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_layers_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::LAYER {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut color = AciColor::DEFAULT;
                    let mut is_visible = true;
                    let mut is_frozen = false;
                    let mut is_locked = false;
                    let mut plot = true;
                    let mut linetype = Linetype::CONTINUOUS_NAME.to_string();
                    let mut lineweight = Lineweight::Default;
                    let mut transparency = Transparency::from_cad_index(0);
                    let mut xdata = indexmap::IndexMap::new();

                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            6 => linetype = reader.value().as_str().to_string(),
                            62 => {
                                let idx = reader.value().as_i16();
                                is_visible = idx >= 0;
                                color = AciColor::from_cad_index(idx.abs());
                            }
                            420 => color = AciColor::from_true_color(reader.value().as_i32()),
                            70 => {
                                let flags = LayerFlags::from_bits_truncate(reader.value().as_i16());
                                is_frozen = flags.contains(LayerFlags::FROZEN);
                                is_locked = flags.contains(LayerFlags::LOCKED);
                            }
                            290 => plot = reader.value().as_bool(),
                            370 => {
                                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                    lineweight = lw;
                                }
                            }
                            440 => {
                                transparency =
                                    Transparency::from_alpha_value(reader.value().as_i32());
                            }
                            1001 => {
                                let xd = Self::read_xdata(reader)?;
                                if xd.application_registry.eq_ignore_ascii_case("AcCmTransparency") {
                                    for rec in &xd.x_data_record {
                                        if rec.code == crate::x_data_code::XDataCode::Int32 {
                                            if let crate::x_data_record::XDataValue::Int32(alpha) = rec.value {
                                                transparency = Transparency::from_alpha_value(alpha);
                                            }
                                        }
                                    }
                                } else {
                                    xdata.insert(xd.application_registry.to_uppercase(), xd);
                                }
                                if reader.code() == 0 {
                                    break;
                                }
                                continue;
                            }
                            _ => {}
                        }
                    }

                    if !name.is_empty() {
                        let mut layer = if name.eq_ignore_ascii_case(Layer::DEFAULT_NAME) {
                            Layer::default_layer()
                        } else {
                            Layer::new(&name).unwrap_or_else(|_| {
                                let mut l = Layer::default_layer();
                                l.table.name = name.clone();
                                l.table.is_reserved = false;
                                l
                            })
                        };
                        layer.table.object.handle = handle;
                        layer.table.object.x_data = xdata;
                        layer.color = color;
                        layer.is_visible = is_visible;
                        layer.is_frozen = is_frozen;
                        layer.is_locked = is_locked;
                        layer.plot = plot;
                        layer.linetype = linetype;
                        layer.lineweight = lineweight;
                        layer.transparency = transparency;
                        doc.layers.insert(layer);
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_linetypes_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::LINETYPE {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut description = String::new();
                    let mut segments = Vec::new();
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            3 => description = reader.value().as_str().to_string(),
                            49 => segments.push(LinetypeSegment::Simple {
                                length: reader.value().as_f64(),
                            }),
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(table) = TableObjectData::new(&name, DxfObjectCode::LINETYPE, false) {
                            let mut lt = Linetype {
                                table,
                                description,
                                segments,
                            };
                            lt.table.is_reserved = name.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME)
                                || name.eq_ignore_ascii_case(Linetype::BY_BLOCK_NAME)
                                || name.eq_ignore_ascii_case(Linetype::CONTINUOUS_NAME);
                            lt.table.object.handle = handle;
                            doc.linetypes.insert(lt);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_styles_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::TEXT_STYLE {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut flags = TextStyleFlags::NONE;
                    let mut height = 0.0;
                    let mut width_factor = 1.0;
                    let mut oblique_angle = 0.0;
                    let mut gen_flags = 0i16;
                    let mut font_file = TextStyle::DEFAULT_FONT.to_string();
                    let mut big_font = String::new();

                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            70 => flags = TextStyleFlags::from_bits_truncate(reader.value().as_i16()),
                            40 => height = reader.value().as_f64(),
                            41 => width_factor = reader.value().as_f64(),
                            50 => oblique_angle = reader.value().as_f64(),
                            71 => gen_flags = reader.value().as_i16(),
                            3 => font_file = reader.value().as_str().to_string(),
                            4 => big_font = reader.value().as_str().to_string(),
                            _ => {}
                        }
                    }

                    if flags.contains(TextStyleFlags::SHAPE) {
                        if let Ok(mut ss) = ShapeStyle::new(&name, &font_file) {
                            ss.table.object.handle = handle;
                            ss.size = height;
                            ss.width_factor = width_factor;
                            ss.oblique_angle = oblique_angle;
                            doc.shape_styles.insert(ss);
                        }
                    } else if !name.is_empty() {
                        if let Ok(table) = TableObjectData::new(&name, DxfObjectCode::TEXT_STYLE, false) {
                            let mut ts = TextStyle {
                                table,
                                font_file,
                                big_font,
                                font_family_name: String::new(),
                                font_style: FontStyle::REGULAR,
                                height,
                                is_backward: (gen_flags & 2) != 0,
                                is_upside_down: (gen_flags & 4) != 0,
                                is_vertical: flags.contains(TextStyleFlags::VERTICAL),
                                oblique_angle,
                                width_factor,
                                flags,
                                text_generation_flags: gen_flags,
                                ..TextStyle::default_style()
                            };
                            ts.table.is_reserved = name.eq_ignore_ascii_case(TextStyle::DEFAULT_NAME);
                            ts.table.object.handle = handle;
                            doc.text_styles.insert(ts);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_dimstyles_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::DIM_STYLE {
                    let mut ds = DimensionStyle::default_style();
                    ds.table.is_reserved = false;
                    let mut name = String::new();
                    reader.set_code5_is_string(true);
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            105 => ds.table.object.handle = Some(reader.value().as_str().to_string()),
                            40 => ds.dim_scale_overall = reader.value().as_f64(),
                            41 => ds.arrow_size = reader.value().as_f64(),
                            42 => ds.ext_line_offset = reader.value().as_f64(),
                            43 => ds.dim_baseline_spacing = reader.value().as_f64(),
                            44 => ds.ext_line_extend = reader.value().as_f64(),
                            45 => ds.dim_roundoff = reader.value().as_f64(),
                            46 => ds.dim_line_extend = reader.value().as_f64(),
                            140 => ds.text_height = reader.value().as_f64(),
                            141 => ds.center_mark_size = reader.value().as_f64(),
                            144 => ds.dim_scale_linear = reader.value().as_f64(),
                            147 => ds.text_offset = reader.value().as_f64(),
                            176 => ds.dim_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            177 => ds.ext_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            178 => ds.text_color = AciColor::from_cad_index(reader.value().as_i16()),
                            271 => ds.length_precision = reader.value().as_i16(),
                            179 => ds.angular_precision = reader.value().as_i16(),
                            _ => {}
                        }
                    }
                    reader.set_code5_is_string(false);
                    if !name.is_empty() {
                        ds.table.name = name.clone();
                        ds.table.is_reserved = name.eq_ignore_ascii_case(DimensionStyle::DEFAULT_NAME);
                        doc.dimension_styles.insert(ds);
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_ucs_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::UCS {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut origin = Vector3::ZERO;
                    let mut x_axis = Vector3::UNIT_X;
                    let mut y_axis = Vector3::UNIT_Y;
                    let mut elevation = 0.0;
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            10 => origin.x = reader.value().as_f64(),
                            20 => origin.y = reader.value().as_f64(),
                            30 => origin.z = reader.value().as_f64(),
                            11 => x_axis.x = reader.value().as_f64(),
                            21 => x_axis.y = reader.value().as_f64(),
                            31 => x_axis.z = reader.value().as_f64(),
                            12 => y_axis.x = reader.value().as_f64(),
                            22 => y_axis.y = reader.value().as_f64(),
                            32 => y_axis.z = reader.value().as_f64(),
                            146 => elevation = reader.value().as_f64(),
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(mut ucs) = UCS::from_origin_axes(&name, origin, x_axis, y_axis) {
                            ucs.table.object.handle = handle;
                            ucs.elevation = elevation;
                            doc.ucss.insert(ucs);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_views_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::VIEW {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut target = Vector3::ZERO;
                    let mut camera = Vector3::UNIT_Z;
                    let mut height = 1.0;
                    let mut width = 1.0;
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            40 => height = reader.value().as_f64(),
                            41 => width = reader.value().as_f64(),
                            11 => camera.x = reader.value().as_f64(),
                            21 => camera.y = reader.value().as_f64(),
                            31 => camera.z = reader.value().as_f64(),
                            12 => target.x = reader.value().as_f64(),
                            22 => target.y = reader.value().as_f64(),
                            32 => target.z = reader.value().as_f64(),
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(mut view) = View::new(&name) {
                            view.table.object.handle = handle;
                            view.target = target;
                            view.camera = camera;
                            view.height = height;
                            view.width = width;
                            doc.views.insert(view);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_vports_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::VPORT {
                    let mut vp = VPort::active();
                    vp.table.is_reserved = false;
                    let mut name = String::new();
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => vp.table.object.handle = Some(reader.value().as_str().to_string()),
                            12 => vp.view_center.x = reader.value().as_f64(),
                            22 => vp.view_center.y = reader.value().as_f64(),
                            13 => vp.snap_base_point.x = reader.value().as_f64(),
                            23 => vp.snap_base_point.y = reader.value().as_f64(),
                            14 => vp.snap_spacing.x = reader.value().as_f64(),
                            24 => vp.snap_spacing.y = reader.value().as_f64(),
                            15 => vp.grid_spacing.x = reader.value().as_f64(),
                            25 => vp.grid_spacing.y = reader.value().as_f64(),
                            16 => vp.direction.x = reader.value().as_f64(),
                            26 => vp.direction.y = reader.value().as_f64(),
                            36 => vp.direction.z = reader.value().as_f64(),
                            17 => vp.target.x = reader.value().as_f64(),
                            27 => vp.target.y = reader.value().as_f64(),
                            37 => vp.target.z = reader.value().as_f64(),
                            40 => vp.view_height = reader.value().as_f64(),
                            41 => vp.view_aspect_ratio = reader.value().as_f64(),
                            75 => vp.snap_mode = reader.value().as_i16() != 0,
                            76 => vp.show_grid = reader.value().as_i16() != 0,
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        vp.table.name = name.clone();
                        vp.table.is_reserved = name.eq_ignore_ascii_case(VPort::DEFAULT_NAME);
                        doc.vports.insert(vp);
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_block_records_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::BLOCK_RECORD {
                    let mut name = String::new();
                    let mut handle = None;
                    let mut units: Option<DrawingUnits> = None;
                    let mut allow_exploding = true;
                    let mut scale_uniformly = false;
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => handle = Some(reader.value().as_str().to_string()),
                            70 => units = DrawingUnits::from_i16(reader.value().as_i16()),
                            280 => allow_exploding = reader.value().as_i16() != 0,
                            281 => scale_uniformly = reader.value().as_i16() != 0,
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Some(existing) = doc.blocks.get_mut(&name) {
                            existing.record.object.handle = handle;
                            if let Some(u) = units {
                                existing.record.units = u;
                            }
                            existing.record.allow_exploding = allow_exploding;
                            existing.record.scale_uniformly = scale_uniformly;
                        } else {
                            let reserved = name.eq_ignore_ascii_case(Block::MODEL_SPACE_NAME)
                                || name.eq_ignore_ascii_case(Block::PAPER_SPACE_NAME);
                            let mut blk = Block::new_unchecked(&name, reserved);
                            blk.record.object.handle = handle;
                            if let Some(u) = units {
                                blk.record.units = u;
                            }
                            blk.record.allow_exploding = allow_exploding;
                            blk.record.scale_uniformly = scale_uniformly;
                            doc.blocks.insert(blk);
                        }
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_blocks(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        while !Self::at_section_end(reader) {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::BEGIN_BLOCK)
            {
                let mut name = String::new();
                let mut handle = None;
                let mut layer = Layer::DEFAULT_NAME.to_string();
                let mut origin = Vector3::ZERO;
                let mut flags = BlockTypeFlags::NONE;
                let mut description = String::new();
                let mut xref_file = String::new();

                while reader.next()? {
                    if reader.code() == 0 {
                        break;
                    }
                    match reader.code() {
                        2 => name = reader.value().as_str().to_string(),
                        5 => handle = Some(reader.value().as_str().to_string()),
                        8 => layer = reader.value().as_str().to_string(),
                        10 => origin.x = reader.value().as_f64(),
                        20 => origin.y = reader.value().as_f64(),
                        30 => origin.z = reader.value().as_f64(),
                        70 => flags = BlockTypeFlags::from_bits_truncate(reader.value().as_i16()),
                        1 => xref_file = reader.value().as_str().to_string(),
                        4 => description = reader.value().as_str().to_string(),
                        _ => {}
                    }
                }

                let reserved = name.eq_ignore_ascii_case(Block::MODEL_SPACE_NAME)
                    || name.eq_ignore_ascii_case(Block::PAPER_SPACE_NAME);
                let mut block = Block::new_unchecked(&name, reserved);
                block.table.object.handle = handle;
                block.layer = layer;
                block.origin = origin;
                block.flags = flags;
                block.description = description;
                block.xref_file = xref_file;

                // Read entities inside the block until ENDBLK
                while !(reader.is_eof()
                    || (reader.code() == 0
                        && (reader
                            .value()
                            .as_str()
                            .eq_ignore_ascii_case(DxfObjectCode::END_BLOCK)
                            || reader
                                .value()
                                .as_str()
                                .eq_ignore_ascii_case(DxfObjectCode::END_SECTION))))
                {
                    if reader.code() == 0 {
                        let code_str = reader.value().as_str().to_ascii_uppercase();
                        if code_str == DxfObjectCode::ATTRIBUTE_DEFINITION {
                            let attdef = Self::read_attdef(reader)?;
                            block.add_attribute_definition(attdef);
                            continue;
                        }
                        if let Some(ent) = Self::read_entity(reader)? {
                            block.entities.push(ent);
                            continue;
                        }
                    }
                    if !reader.next()? {
                        break;
                    }
                }

                // Consume ENDBLK properties
                if reader.code() == 0
                    && reader
                        .value()
                        .as_str()
                        .eq_ignore_ascii_case(DxfObjectCode::END_BLOCK)
                {
                    while reader.next()? {
                        if reader.code() == 0 {
                            break;
                        }
                        if reader.code() == 5 {
                            block.end.object.handle = Some(reader.value().as_str().to_string());
                        }
                    }
                }

                if !name.is_empty() {
                    if let Some(existing) = doc.blocks.get(&name) {
                        block.record = existing.record.clone();
                    }
                    doc.blocks.insert(block);
                }
                continue;
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_entities(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        let mut handle_to_block: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for blk in doc.blocks.iter() {
            if let Some(ref h) = blk.record.object.handle {
                handle_to_block.insert(h.to_ascii_uppercase(), blk.table.name.clone());
            }
        }
        while !Self::at_section_end(reader) {
            if reader.code() == 0 {
                if let Some(ent) = Self::read_entity(reader)? {
                    let owner_block = ent
                        .common()
                        .object
                        .owner_handle
                        .as_deref()
                        .and_then(|h| handle_to_block.get(&h.to_ascii_uppercase()))
                        .cloned();
                    let target_paper_block = if let Some(ref bname) = owner_block {
                        if bname.to_ascii_uppercase().starts_with("*PAPER_SPACE") {
                            Some(bname.clone())
                        } else if bname.eq_ignore_ascii_case(Block::MODEL_SPACE_NAME) {
                            None
                        } else if ent.common().is_paper_space {
                            Some(Block::PAPER_SPACE_NAME.to_string())
                        } else {
                            None
                        }
                    } else if ent.common().is_paper_space {
                        Some(Block::PAPER_SPACE_NAME.to_string())
                    } else {
                        None
                    };
                    if let Some(pb_name) = target_paper_block {
                        if let Some(blk) = doc.blocks.get_mut(&pb_name) {
                            blk.entities.push(ent);
                        } else {
                            let mut blk = Block::new_unchecked(
                                &pb_name,
                                pb_name.eq_ignore_ascii_case(Block::PAPER_SPACE_NAME),
                            );
                            blk.entities.push(ent);
                            doc.blocks.insert(blk);
                        }
                    } else {
                        doc.entities.add(ent);
                    }
                    continue;
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_objects(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        if !reader.next()? {
            return Ok(());
        }
        let mut dict_names_by_handle: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        while !Self::at_section_end(reader) {
            if reader.code() == 0 {
                let obj_type = reader.value().as_str().to_ascii_uppercase();
                match obj_type.as_str() {
                    DxfObjectCode::DICTIONARY => {
                        let mut pending_key: Option<String> = None;
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                3 => pending_key = Some(reader.value().as_str().to_string()),
                                350 | 360 => {
                                    if let Some(key) = pending_key.take() {
                                        dict_names_by_handle
                                            .insert(reader.value().as_str().to_string(), key);
                                    }
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    DxfObjectCode::GROUP => {
                        let mut handle = None;
                        let mut desc = String::new();
                        let mut is_unnamed = false;
                        let mut is_selectable = true;
                        let mut handles = Vec::new();
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                300 => desc = reader.value().as_str().to_string(),
                                70 => is_unnamed = reader.value().as_i16() != 0,
                                71 => is_selectable = reader.value().as_i16() != 0,
                                340 => handles.push(reader.value().as_str().to_string()),
                                _ => {}
                            }
                        }
                        let gname = handle
                            .as_ref()
                            .and_then(|h| dict_names_by_handle.get(h).cloned())
                            .or_else(|| handle.clone())
                            .unwrap_or_else(|| "*A1".to_string());
                        if let Ok(table) = TableObjectData::new(&gname, DxfObjectCode::GROUP, false) {
                            let mut grp = Group {
                                table,
                                description: desc,
                                is_selectable,
                                is_unnamed,
                                entity_handles: handles,
                            };
                            grp.table.object.handle = handle;
                            doc.groups.insert(grp);
                        }
                        continue;
                    }
                    DxfObjectCode::MLINE_STYLE => {
                        let mut name = String::new();
                        let mut handle = None;
                        let mut desc = String::new();
                        let mut flags = MLineStyleFlags::NONE;
                        let mut fill_color = AciColor::BY_LAYER;
                        let mut start_angle = 90.0;
                        let mut end_angle = 90.0;
                        let mut elements = Vec::new();
                        let mut cur_elem: Option<MLineStyleElement> = None;
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                2 => name = reader.value().as_str().to_string(),
                                5 => handle = Some(reader.value().as_str().to_string()),
                                3 => desc = reader.value().as_str().to_string(),
                                70 => flags = MLineStyleFlags::from_bits_truncate(reader.value().as_i16()),
                                62 => {
                                    let c = AciColor::from_cad_index(reader.value().as_i16());
                                    if let Some(el) = &mut cur_elem {
                                        el.color = c;
                                    } else {
                                        fill_color = c;
                                    }
                                }
                                51 => start_angle = reader.value().as_f64(),
                                52 => end_angle = reader.value().as_f64(),
                                49 => {
                                    if let Some(el) = cur_elem.take() {
                                        elements.push(el);
                                    }
                                    cur_elem = Some(MLineStyleElement::new(reader.value().as_f64()));
                                }
                                6 => {
                                    if let Some(el) = &mut cur_elem {
                                        el.linetype = reader.value().as_str().to_string();
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(el) = cur_elem {
                            elements.push(el);
                        }
                        if !name.is_empty() {
                            if let Ok(table) = TableObjectData::new(&name, DxfObjectCode::MLINE_STYLE, false) {
                                let mut ms = MLineStyle {
                                    table,
                                    flags,
                                    description: desc,
                                    fill_color,
                                    start_angle,
                                    end_angle,
                                    elements,
                                };
                                ms.table.is_reserved = name.eq_ignore_ascii_case(MLineStyle::DEFAULT_NAME);
                                ms.table.object.handle = handle;
                                doc.mline_styles.insert(ms);
                            }
                        }
                        continue;
                    }
                    DxfObjectCode::RASTER_VARIABLES => {
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => doc.raster_variables.object.handle = Some(reader.value().as_str().to_string()),
                                70 => doc.raster_variables.display_frame = reader.value().as_i16() != 0,
                                71 => {
                                    doc.raster_variables.display_quality = if reader.value().as_i16() == 0 {
                                        ImageDisplayQuality::Draft
                                    } else {
                                        ImageDisplayQuality::High
                                    };
                                }
                                72 => {
                                    if let Some(u) = ImageUnits::from_i16(reader.value().as_i16()) {
                                        doc.raster_variables.units = u;
                                    }
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    "GEODATA" => {
                        let mut geo = DxfGeoData::default();
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => geo.object.handle = Some(reader.value().as_str().to_string()),
                                90 => geo.version = reader.value().as_i32(),
                                330 => geo.host_block_handle = Some(reader.value().as_str().to_string()),
                                70 => geo.design_coordinates_type = reader.value().as_i16(),
                                10 => geo.design_point.x = reader.value().as_f64(),
                                20 => geo.design_point.y = reader.value().as_f64(),
                                30 => geo.design_point.z = reader.value().as_f64(),
                                11 => geo.reference_point.x = reader.value().as_f64(),
                                21 => geo.reference_point.y = reader.value().as_f64(),
                                31 => geo.reference_point.z = reader.value().as_f64(),
                                40 => geo.horizontal_unit_scale = reader.value().as_f64(),
                                91 => geo.horizontal_units = reader.value().as_i32(),
                                41 => geo.vertical_unit_scale = reader.value().as_f64(),
                                92 => geo.vertical_units = reader.value().as_i32(),
                                210 => geo.up_direction.x = reader.value().as_f64(),
                                220 => geo.up_direction.y = reader.value().as_f64(),
                                230 => geo.up_direction.z = reader.value().as_f64(),
                                12 => geo.north_direction.x = reader.value().as_f64(),
                                22 => geo.north_direction.y = reader.value().as_f64(),
                                95 => geo.scale_estimation_method = reader.value().as_i32(),
                                141 => geo.user_scale_factor = reader.value().as_f64(),
                                301 | 303 => geo.coordinate_system_definition.push_str(reader.value().as_str()),
                                302 => geo.geo_rss_tag = reader.value().as_str().to_string(),
                                305 => geo.observation_from_tag = reader.value().as_str().to_string(),
                                306 => geo.observation_to_tag = reader.value().as_str().to_string(),
                                307 => geo.observation_coverage_tag = reader.value().as_str().to_string(),
                                _ => {}
                            }
                        }
                        doc.geo_data = Some(geo);
                        continue;
                    }
                    "SUN" => {
                        let mut sun = DxfSun::default();
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => sun.object.handle = Some(reader.value().as_str().to_string()),
                                90 => sun.version = reader.value().as_i32(),
                                290 => sun.status = reader.value().as_bool(),
                                63 => sun.color = AciColor::from_cad_index(reader.value().as_i16()),
                                40 => sun.intensity = reader.value().as_f64(),
                                291 => sun.shadows = reader.value().as_bool(),
                                91 => sun.julian_day = reader.value().as_i32(),
                                92 => sun.time_milliseconds = reader.value().as_i32(),
                                292 => sun.daylight_savings = reader.value().as_bool(),
                                70 => sun.shadow_type = reader.value().as_i16() as i32,
                                71 => sun.shadow_map_size = reader.value().as_i16(),
                                280 => sun.shadow_softness = reader.value().as_i16(),
                                _ => {}
                            }
                        }
                        doc.sun = Some(sun);
                        continue;
                    }
                    "SUNSTUDY" => {
                        let mut ss = DxfStoredSunStudy::default();
                        let mut pending_jd: Option<i32> = None;
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => ss.object.handle = Some(reader.value().as_str().to_string()),
                                90 => ss.version = reader.value().as_i32(),
                                1 => ss.name = reader.value().as_str().to_string(),
                                2 => ss.description = reader.value().as_str().to_string(),
                                70 => ss.output_type = reader.value().as_i16(),
                                3 => ss.sheet_set_name = reader.value().as_str().to_string(),
                                290 => ss.use_subset = reader.value().as_bool(),
                                4 => ss.sheet_subset_name = reader.value().as_str().to_string(),
                                291 => ss.select_dates_from_calendar = reader.value().as_bool(),
                                91 => {
                                    if let Some(day) = pending_jd.take() {
                                        ss.julian_dates.push((day, reader.value().as_i32()));
                                    } else {
                                        pending_jd = Some(reader.value().as_i32());
                                    }
                                }
                                93 => ss.start_time_seconds = reader.value().as_i32(),
                                94 => ss.end_time_seconds = reader.value().as_i32(),
                                95 => ss.interval_seconds = reader.value().as_i32(),
                                293 => ss.lock_view_viewport = reader.value().as_bool(),
                                74 => ss.shade_plot_type = reader.value().as_i16(),
                                75 => ss.viewports_per_page = reader.value().as_i16() as i32,
                                40 => ss.spacing_between_viewports = reader.value().as_f64(),
                                _ => {}
                            }
                        }
                        doc.sun_studies.push(ss);
                        continue;
                    }
                    "MLEADERSTYLE" => {
                        let mut style = DxfMLeaderStyle::default_style();
                        style.table.is_reserved = false;
                        let mut name = String::new();
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => style.table.object.handle = Some(reader.value().as_str().to_string()),
                                300 => name = reader.value().as_str().to_string(),
                                170 => {
                                    if let Some(ct) = MLeaderContentType::from_i16(reader.value().as_i16()) {
                                        style.content_type = ct;
                                    }
                                }
                                173 => style.leader_line_type = reader.value().as_i16(),
                                290 => style.enable_landing = reader.value().as_bool(),
                                42 => style.landing_gap = reader.value().as_f64(),
                                291 => style.enable_dogleg = reader.value().as_bool(),
                                43 => style.dogleg_length = reader.value().as_f64(),
                                44 => style.arrow_size = reader.value().as_f64(),
                                45 => style.text_height = reader.value().as_f64(),
                                142 => style.scale = reader.value().as_f64(),
                                _ => {}
                            }
                        }
                        if !name.is_empty() {
                            style.table.name = name.clone();
                            style.table.is_reserved = name.eq_ignore_ascii_case(DxfMLeaderStyle::DEFAULT_NAME);
                            doc.mleader_styles.insert(style);
                        }
                        continue;
                    }
                    "TABLESTYLE" => {
                        let mut style = DxfTableStyle::default_style();
                        style.table.is_reserved = false;
                        let mut name = String::new();
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => style.table.object.handle = Some(reader.value().as_str().to_string()),
                                3 => name = reader.value().as_str().to_string(),
                                70 => style.flow_direction = reader.value().as_i16(),
                                40 => style.horizontal_cell_margin = reader.value().as_f64(),
                                41 => style.vertical_cell_margin = reader.value().as_f64(),
                                280 => style.suppress_title = reader.value().as_i16() != 0,
                                281 => style.suppress_header = reader.value().as_i16() != 0,
                                _ => {}
                            }
                        }
                        if !name.is_empty() {
                            style.table.name = name.clone();
                            style.table.is_reserved = name.eq_ignore_ascii_case(DxfTableStyle::DEFAULT_NAME);
                            doc.table_styles.insert(style);
                        }
                        continue;
                    }
                    "WIPEOUTVARIABLES" => {
                        let mut vars = DxfWipeoutVariables::default();
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => vars.object.handle = Some(reader.value().as_str().to_string()),
                                70 => vars.display_frame = reader.value().as_i16(),
                                _ => {}
                            }
                        }
                        let _ = doc.object_database.set_wipeout_variables(vars.clone());
                        doc.wipeout_variables = Some(vars);
                        continue;
                    }
                    "PLOTSETTINGS" => {
                        let mut ps = DxfPlotSettingsObject::default();
                        let mut handle: Option<String> = None;
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                1 => {
                                    let s = reader.value().as_str().to_string();
                                    ps.page_setup_name = s.clone();
                                    ps.settings.page_setup_name = s;
                                }
                                2 => ps.settings.plotter_name = reader.value().as_str().to_string(),
                                4 => ps.settings.paper_size_name = reader.value().as_str().to_string(),
                                7 => ps.settings.current_style_sheet = reader.value().as_str().to_string(),
                                _ => {}
                            }
                        }
                        ps.object.handle = handle.clone();
                        let setup_name = if ps.page_setup_name.is_empty() {
                            handle.clone().unwrap_or_else(|| "PlotSettings".to_string())
                        } else {
                            ps.page_setup_name.clone()
                        };
                        let _ = doc.object_database.add_plot_settings(setup_name, ps);
                        continue;
                    }
                    "SORTENTSTABLE" => {
                        let mut tbl = DxfSortentsTable::default();
                        let mut handle: Option<String> = None;
                        let mut pending_entity: Option<String> = None;
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 if handle.is_none() => {
                                    handle = Some(reader.value().as_str().to_string());
                                }
                                5 => {
                                    if let Some(eh) = pending_entity.take() {
                                        tbl.entries.push(DxfSortOrderEntry {
                                            entity_handle: eh,
                                            sort_handle: reader.value().as_str().to_string(),
                                        });
                                    }
                                }
                                330 => tbl.block_record_handle = Some(reader.value().as_str().to_string()),
                                331 => pending_entity = Some(reader.value().as_str().to_string()),
                                _ => {}
                            }
                        }
                        tbl.object.handle = handle.clone();
                        let root = doc.object_database.root_handle().to_string();
                        let _ = doc.object_database.register(
                            DxfDatabaseObjectPayload::SortentsTable(tbl),
                            Some(&root),
                            handle.as_deref(),
                        );
                        continue;
                    }
                    "IDBUFFER" => {
                        let mut buf = DxfIdBuffer::default();
                        let mut handle: Option<String> = None;
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                330 => {
                                    if !buf.object_handles.is_empty() || buf.object.owner_handle.is_some() {
                                        buf.object_handles.push(reader.value().as_str().to_string());
                                    } else {
                                        buf.object.owner_handle = Some(reader.value().as_str().to_string());
                                    }
                                }
                                _ => {}
                            }
                        }
                        buf.object.handle = handle.clone();
                        let root = doc.object_database.root_handle().to_string();
                        let _ = doc.object_database.register(
                            DxfDatabaseObjectPayload::IdBuffer(buf),
                            Some(&root),
                            handle.as_deref(),
                        );
                        continue;
                    }
                    "FIELD" => {
                        let mut field = DxfStoredField::new("", "");
                        let mut handle: Option<String> = None;
                        while reader.next()? {
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                1 => field.evaluator_id = reader.value().as_str().to_string(),
                                2 => field.field_code.push_str(reader.value().as_str()),
                                3 => field.field_code.push_str(reader.value().as_str()),
                                4 => field.format_string = reader.value().as_str().to_string(),
                                301 => field.evaluated_text = reader.value().as_str().to_string(),
                                331 => field.object_ids.push(reader.value().as_str().to_string()),
                                _ => {}
                            }
                        }
                        field.object.handle = handle.clone();
                        let root = doc.object_database.root_handle().to_string();
                        let _ = doc.object_database.register(
                            DxfDatabaseObjectPayload::Field(field),
                            Some(&root),
                            handle.as_deref(),
                        );
                        continue;
                    }
                    DxfObjectCode::LAYOUT => {
                        let mut handle: Option<String> = None;
                        let mut name = String::new();
                        let mut tab_order: i16 = 0;
                        let mut block_record_handle: Option<String> = None;
                        let mut viewport_handle: Option<String> = None;
                        let mut min_limit = Vector2::new(-20.0, -7.5);
                        let mut max_limit = Vector2::new(277.0, 202.5);
                        let mut min_extents = Vector3::ZERO;
                        let mut max_extents = Vector3::ZERO;
                        let mut base_point = Vector3::ZERO;
                        let mut elevation = 0.0;
                        let mut origin = Vector3::ZERO;
                        let mut x_axis = Vector3::UNIT_X;
                        let mut y_axis = Vector3::UNIT_Y;
                        let mut in_layout_subclass = false;
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                100 => {
                                    in_layout_subclass = reader
                                        .value()
                                        .as_str()
                                        .eq_ignore_ascii_case("AcDbLayout");
                                }
                                1 if in_layout_subclass => {
                                    name = reader.value().as_str().to_string();
                                }
                                71 if in_layout_subclass => tab_order = reader.value().as_i16(),
                                10 if in_layout_subclass => min_limit.x = reader.value().as_f64(),
                                20 if in_layout_subclass => min_limit.y = reader.value().as_f64(),
                                11 if in_layout_subclass => max_limit.x = reader.value().as_f64(),
                                21 if in_layout_subclass => max_limit.y = reader.value().as_f64(),
                                12 if in_layout_subclass => base_point.x = reader.value().as_f64(),
                                22 if in_layout_subclass => base_point.y = reader.value().as_f64(),
                                32 if in_layout_subclass => base_point.z = reader.value().as_f64(),
                                14 if in_layout_subclass => min_extents.x = reader.value().as_f64(),
                                24 if in_layout_subclass => min_extents.y = reader.value().as_f64(),
                                34 if in_layout_subclass => min_extents.z = reader.value().as_f64(),
                                15 if in_layout_subclass => max_extents.x = reader.value().as_f64(),
                                25 if in_layout_subclass => max_extents.y = reader.value().as_f64(),
                                35 if in_layout_subclass => max_extents.z = reader.value().as_f64(),
                                146 if in_layout_subclass => elevation = reader.value().as_f64(),
                                13 if in_layout_subclass => origin.x = reader.value().as_f64(),
                                23 if in_layout_subclass => origin.y = reader.value().as_f64(),
                                33 if in_layout_subclass => origin.z = reader.value().as_f64(),
                                16 if in_layout_subclass => x_axis.x = reader.value().as_f64(),
                                26 if in_layout_subclass => x_axis.y = reader.value().as_f64(),
                                36 if in_layout_subclass => x_axis.z = reader.value().as_f64(),
                                17 if in_layout_subclass => y_axis.x = reader.value().as_f64(),
                                27 if in_layout_subclass => y_axis.y = reader.value().as_f64(),
                                37 if in_layout_subclass => y_axis.z = reader.value().as_f64(),
                                330 if in_layout_subclass => {
                                    block_record_handle = Some(reader.value().as_str().to_string());
                                }
                                331 if in_layout_subclass => {
                                    viewport_handle = Some(reader.value().as_str().to_string());
                                }
                                _ => {}
                            }
                        }
                        if !name.is_empty() {
                            let is_model = name.eq_ignore_ascii_case(Layout::MODEL_SPACE_NAME);
                            let mut layout = if is_model {
                                Layout::model_space()
                            } else {
                                Layout::new(&name).unwrap_or_else(|_| {
                                    let mut l = Layout::model_space();
                                    l.table.name = name.clone();
                                    l.table.is_reserved = false;
                                    l.is_paper_space = true;
                                    l
                                })
                            };
                            layout.table.object.handle = handle;
                            layout.tab_order = tab_order;
                            layout.min_limit = min_limit;
                            layout.max_limit = max_limit;
                            layout.min_extents = min_extents;
                            layout.max_extents = max_extents;
                            layout.base_point = base_point;
                            layout.elevation = elevation;
                            layout.origin = origin;
                            layout.x_axis = x_axis;
                            layout.y_axis = y_axis;
                            layout.viewport_handle = viewport_handle;
                            if let Some(ref brh) = block_record_handle {
                                if let Some(blk) = doc.blocks.iter().find(|b| {
                                    b.record
                                        .object
                                        .handle
                                        .as_deref()
                                        .is_some_and(|h| h.eq_ignore_ascii_case(brh))
                                }) {
                                    layout.associated_block_name = blk.table.name.clone();
                                }
                            }
                            doc.layouts.insert(layout);
                        }
                        continue;
                    }
                    "XRECORD" => {
                        let mut xr = XRecord::new();
                        let mut handle: Option<String> = None;
                        let mut in_payload = false;
                        while reader.next()? {
                            if reader.code() == 0 {
                                reader.set_code5_is_string(false);
                                break;
                            }
                            let code = reader.code();
                            if !in_payload {
                                match code {
                                    5 => handle = Some(reader.value().as_str().to_string()),
                                    280 => xr.cloning_flags = reader.value().as_i16(),
                                    100 if reader.value().as_str().eq_ignore_ascii_case("AcDbXrecord") => {
                                        in_payload = true;
                                        reader.set_code5_is_string(true);
                                    }
                                    _ => {}
                                }
                            } else if code == 280 && xr.entries.is_empty() {
                                xr.cloning_flags = reader.value().as_i16();
                            } else {
                                let text_val = match reader.value() {
                                    crate::io::CodeValue::String(s) => s.clone(),
                                    crate::io::CodeValue::Double(d) => format!("{d}"),
                                    crate::io::CodeValue::Int16(v) => v.to_string(),
                                    crate::io::CodeValue::Int32(v) => v.to_string(),
                                    crate::io::CodeValue::Int64(v) => v.to_string(),
                                    crate::io::CodeValue::Bool(b) => if *b { "1" } else { "0" }.to_string(),
                                    crate::io::CodeValue::Byte(b) => b.to_string(),
                                    crate::io::CodeValue::Bytes(bytes) => crate::io::encode_hex(bytes),
                                    crate::io::CodeValue::None => String::new(),
                                };
                                xr.entries.push(DxfTag::new(code, text_val));
                            }
                        }
                        reader.set_code5_is_string(false);
                        xr.object.handle = handle.clone();
                        let root = doc.object_database.root_handle().to_string();
                        let _ = doc.object_database.register(
                            DxfDatabaseObjectPayload::XRecord(xr),
                            Some(&root),
                            handle.as_deref(),
                        );
                        continue;
                    }
                    _ => {
                        // Opaque/application-specific OBJECTS payloads (e.g. ACAMGFILTERDAT)
                        // may store arbitrary non-hex strings in group code 5.
                        reader.set_code5_is_string(true);
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                        }
                        reader.set_code5_is_string(false);
                        continue;
                    }
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(())
    }

    fn read_thumbnail(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        while reader.next()? {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_SECTION)
            {
                return Ok(());
            }
            if reader.code() == 310 {
                let bytes = reader.value().as_bytes();
                if !bytes.is_empty() {
                    doc.thumbnail_image.extend_from_slice(bytes);
                } else if let Some(decoded) = decode_hex(reader.value().as_str()) {
                    doc.thumbnail_image.extend_from_slice(&decoded);
                }
            }
        }
        Ok(())
    }

    fn apply_common_code(reader: &mut dyn ICodeValueReader, common: &mut EntityCommon) -> Result<bool> {
        match reader.code() {
            5 => common.object.handle = Some(reader.value().as_str().to_string()),
            330 => common.object.owner_handle = Some(reader.value().as_str().to_string()),
            102 => {
                // Skip application control groups like {ACAD_REACTORS ... } or {ACAD_XDICTIONARY ... }
                // so nested 330 reactor pointers never overwrite common.object.owner_handle.
                let tag = reader.value().as_str();
                if tag.starts_with('{') {
                    let mut depth = 1usize;
                    while depth > 0 && reader.next()? {
                        if reader.code() == 0 {
                            return Ok(true);
                        }
                        if reader.code() == 102 {
                            let s = reader.value().as_str();
                            if s.starts_with('{') {
                                depth += 1;
                            } else if s == "}" {
                                depth -= 1;
                            }
                        }
                    }
                }
            }
            8 => common.layer = reader.value().as_str().to_string(),
            6 => common.linetype = reader.value().as_str().to_string(),
            48 => {
                let s = reader.value().as_f64();
                if s > 0.0 {
                    common.linetype_scale = s;
                }
            }
            60 => common.is_visible = reader.value().as_i16() == 0,
            67 => common.is_paper_space = reader.value().as_i16() != 0,
            62 => {
                if !common.color.use_true_color {
                    common.color = AciColor::from_cad_index(reader.value().as_i16());
                }
            }
            420 => common.color = AciColor::from_true_color(reader.value().as_i32()),
            370 => {
                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                    common.lineweight = lw;
                }
            }
            440 => common.transparency = Transparency::from_alpha_value(reader.value().as_i32()),
            210 => common.normal.x = reader.value().as_f64(),
            220 => common.normal.y = reader.value().as_f64(),
            230 => common.normal.z = reader.value().as_f64(),
            1001 => {
                let xd = Self::read_xdata(reader)?;
                common.object.add_xdata(xd);
                return Ok(true);
            }
            _ => return Ok(false),
        }
        Ok(false)
    }

    fn read_xdata(reader: &mut dyn ICodeValueReader) -> Result<XData> {
        let app_reg = reader.value().as_str().to_string();
        let mut xdata = XData::new(app_reg);
        while reader.next()? {
            let code = reader.code();
            if !(1000..=1071).contains(&code) || code == 1001 {
                break;
            }
            if let Some(xcode) = XDataCode::from_i16(code) {
                let val = match xcode {
                    XDataCode::BinaryData => XDataValue::Binary(reader.value().as_bytes().to_vec()),
                    XDataCode::Int16 => XDataValue::Int16(reader.value().as_i16()),
                    XDataCode::Int32 => XDataValue::Int32(reader.value().as_i32()),
                    XDataCode::Real
                    | XDataCode::Distance
                    | XDataCode::ScaleFactor
                    | XDataCode::RealX
                    | XDataCode::RealY
                    | XDataCode::RealZ
                    | XDataCode::WorldSpacePositionX
                    | XDataCode::WorldSpacePositionY
                    | XDataCode::WorldSpacePositionZ
                    | XDataCode::WorldSpaceDisplacementX
                    | XDataCode::WorldSpaceDisplacementY
                    | XDataCode::WorldSpaceDisplacementZ
                    | XDataCode::WorldDirectionX
                    | XDataCode::WorldDirectionY
                    | XDataCode::WorldDirectionZ => XDataValue::Real(reader.value().as_f64()),
                    _ => XDataValue::String(reader.value().to_string_value()),
                };
                xdata.x_data_record.push(XDataRecord::new(xcode, val));
            }
        }
        Ok(xdata)
    }

    fn read_entity(reader: &mut dyn ICodeValueReader) -> Result<Option<EntityObject>> {
        let entity_code = reader.value().as_str().to_ascii_uppercase();
        let entity = match entity_code.as_str() {
            DxfObjectCode::POINT => Self::read_point(reader)?.into(),
            DxfObjectCode::LINE => Self::read_line(reader)?.into(),
            DxfObjectCode::RAY => Self::read_ray(reader)?.into(),
            DxfObjectCode::XLINE => Self::read_xline(reader)?.into(),
            DxfObjectCode::CIRCLE => Self::read_circle(reader)?.into(),
            DxfObjectCode::ARC => Self::read_arc(reader)?.into(),
            DxfObjectCode::ELLIPSE => Self::read_ellipse(reader)?.into(),
            DxfObjectCode::SOLID => Self::read_solid(reader)?.into(),
            DxfObjectCode::TRACE => Self::read_trace(reader)?.into(),
            DxfObjectCode::FACE_3D => Self::read_face3d(reader)?.into(),
            DxfObjectCode::TEXT => Self::read_text(reader)?.into(),
            DxfObjectCode::MTEXT => Self::read_mtext(reader)?.into(),
            DxfObjectCode::LW_POLYLINE => Self::read_lwpolyline(reader)?.into(),
            DxfObjectCode::POLYLINE => return Self::read_polyline(reader),
            DxfObjectCode::SPLINE => Self::read_spline(reader)?.into(),
            DxfObjectCode::HATCH => Self::read_hatch(reader)?.into(),
            DxfObjectCode::INSERT => Self::read_insert(reader)?.into(),
            DxfObjectCode::DIMENSION => Self::read_dimension(reader, false)?.into(),
            DxfObjectCode::ARC_DIMENSION => Self::read_dimension(reader, true)?.into(),
            DxfObjectCode::LEADER => Self::read_leader(reader)?.into(),
            DxfObjectCode::MLINE => Self::read_mline(reader)?.into(),
            DxfObjectCode::MESH => Self::read_mesh(reader)?.into(),
            DxfObjectCode::VIEWPORT => Self::read_viewport(reader)?.into(),
            DxfObjectCode::TOLERANCE => Self::read_tolerance(reader)?.into(),
            DxfObjectCode::SHAPE => Self::read_shape(reader)?.into(),
            DxfObjectCode::IMAGE => Self::read_image(reader)?.into(),
            DxfObjectCode::WIPEOUT => Self::read_wipeout(reader)?.into(),
            DxfObjectCode::UNDERLAY_PDF
            | DxfObjectCode::UNDERLAY_DWF
            | DxfObjectCode::UNDERLAY_DGN => Self::read_underlay(reader, &entity_code)?.into(),
            DxfObjectCode::SOLID_3D | DxfObjectCode::BODY | DxfObjectCode::REGION => {
                Self::read_acis_entity(reader, &entity_code)?
            }
            DxfObjectCode::ACAD_TABLE => Self::read_stored_table(reader)?.into(),
            DxfObjectCode::MULTILEADER => Self::read_multileader(reader)?.into(),
            DxfObjectCode::LIGHT => Self::read_light(reader)?.into(),
            DxfObjectCode::OLE2_FRAME => Self::read_ole2_frame(reader)?.into(),
            DxfObjectCode::OLE_FRAME => Self::read_ole_frame(reader)?.into(),
            DxfObjectCode::BEGIN_SECTION => Self::read_section_entity(reader)?.into(),
            DxfObjectCode::HELIX => Self::read_helix(reader)?.into(),
            DxfObjectCode::END_SEQUENCE | DxfObjectCode::VERTEX | DxfObjectCode::ATTRIBUTE => {
                while reader.next()? {
                    if reader.code() == 0 {
                        break;
                    }
                }
                return Ok(None);
            }
            _ => Self::read_opaque(reader, &entity_code)?.into(),
        };
        Ok(Some(entity))
    }

    fn read_point(reader: &mut dyn ICodeValueReader) -> Result<Point> {
        let mut p = Point::new(Vector3::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut p.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => p.position.x = reader.value().as_f64(),
                20 => p.position.y = reader.value().as_f64(),
                30 => p.position.z = reader.value().as_f64(),
                39 => p.thickness = reader.value().as_f64(),
                50 => p.rotation = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(p)
    }

    fn read_line(reader: &mut dyn ICodeValueReader) -> Result<Line> {
        let mut l = Line::new(Vector3::ZERO, Vector3::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => l.start_point.x = reader.value().as_f64(),
                20 => l.start_point.y = reader.value().as_f64(),
                30 => l.start_point.z = reader.value().as_f64(),
                11 => l.end_point.x = reader.value().as_f64(),
                21 => l.end_point.y = reader.value().as_f64(),
                31 => l.end_point.z = reader.value().as_f64(),
                39 => l.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(l)
    }

    fn read_ray(reader: &mut dyn ICodeValueReader) -> Result<Ray> {
        let mut r = Ray::new(Vector3::ZERO, Vector3::UNIT_X);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut r.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => r.origin.x = reader.value().as_f64(),
                20 => r.origin.y = reader.value().as_f64(),
                30 => r.origin.z = reader.value().as_f64(),
                11 => r.direction.x = reader.value().as_f64(),
                21 => r.direction.y = reader.value().as_f64(),
                31 => r.direction.z = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(r)
    }

    fn read_xline(reader: &mut dyn ICodeValueReader) -> Result<XLine> {
        let mut x = XLine::new(Vector3::ZERO, Vector3::UNIT_X);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut x.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => x.origin.x = reader.value().as_f64(),
                20 => x.origin.y = reader.value().as_f64(),
                30 => x.origin.z = reader.value().as_f64(),
                11 => x.direction.x = reader.value().as_f64(),
                21 => x.direction.y = reader.value().as_f64(),
                31 => x.direction.z = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(x)
    }

    fn read_circle(reader: &mut dyn ICodeValueReader) -> Result<Circle> {
        let mut c = Circle::new(Vector3::ZERO, 1.0);
        let mut ocs_center = Vector3::ZERO;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut c.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => ocs_center.x = reader.value().as_f64(),
                20 => ocs_center.y = reader.value().as_f64(),
                30 => ocs_center.z = reader.value().as_f64(),
                40 => c.radius = reader.value().as_f64().abs().max(f64::EPSILON),
                39 => c.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        c.center = MathHelper::transform_3d(
            ocs_center,
            c.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        Ok(c)
    }

    fn read_arc(reader: &mut dyn ICodeValueReader) -> Result<Arc> {
        let mut a = Arc::new(Vector3::ZERO, 1.0, 0.0, 180.0);
        let mut ocs_center = Vector3::ZERO;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut a.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => ocs_center.x = reader.value().as_f64(),
                20 => ocs_center.y = reader.value().as_f64(),
                30 => ocs_center.z = reader.value().as_f64(),
                40 => a.radius = reader.value().as_f64().abs().max(f64::EPSILON),
                50 => a.start_angle = MathHelper::normalize_angle(reader.value().as_f64()),
                51 => a.end_angle = MathHelper::normalize_angle(reader.value().as_f64()),
                39 => a.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        a.center = MathHelper::transform_3d(
            ocs_center,
            a.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        Ok(a)
    }

    fn read_ellipse(reader: &mut dyn ICodeValueReader) -> Result<Ellipse> {
        let mut e = Ellipse::new(Vector3::ZERO, 2.0, 1.0);
        let mut major_end = Vector3::UNIT_X;
        let mut ratio = 0.5;
        let mut start_param = 0.0;
        let mut end_param = MathHelper::TWO_PI;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut e.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => e.center.x = reader.value().as_f64(),
                20 => e.center.y = reader.value().as_f64(),
                30 => e.center.z = reader.value().as_f64(),
                11 => major_end.x = reader.value().as_f64(),
                21 => major_end.y = reader.value().as_f64(),
                31 => major_end.z = reader.value().as_f64(),
                40 => ratio = reader.value().as_f64(),
                41 => start_param = reader.value().as_f64(),
                42 => end_param = reader.value().as_f64(),
                _ => {}
            }
        }
        let half_major = major_end.modulus();
        e.major_axis = (half_major * 2.0).max(f64::EPSILON);
        e.minor_axis = (e.major_axis * ratio).abs().max(f64::EPSILON);
        let (maj_ocs, _) = MathHelper::transform_wcs_to_ocs(major_end, e.common.normal);
        e.rotation = MathHelper::normalize_angle(Vector2::angle(maj_ocs) * MathHelper::RAD_TO_DEG);
        let span = end_param - start_param;
        let phase_span = span.rem_euclid(MathHelper::TWO_PI);
        let is_full = MathHelper::is_equal(span.abs(), MathHelper::TWO_PI)
            || MathHelper::is_zero(phase_span)
            || MathHelper::is_equal(phase_span, MathHelper::TWO_PI);
        if !is_full {
            // DXF 41/42 are eccentric (parametric) angles in radians; convert to polar degrees.
            let a = 0.5 * e.major_axis;
            let b = 0.5 * e.minor_axis;
            let s_polar = (b * start_param.sin()).atan2(a * start_param.cos());
            let e_polar = (b * end_param.sin()).atan2(a * end_param.cos());
            e.start_angle = MathHelper::normalize_angle(s_polar * MathHelper::RAD_TO_DEG);
            e.end_angle = MathHelper::normalize_angle(e_polar * MathHelper::RAD_TO_DEG);
        }
        Ok(e)
    }

    fn read_helix(reader: &mut dyn ICodeValueReader) -> Result<Helix> {
        let mut h = Helix::new(Vector3::ZERO, Vector3::UNIT_X, 1.0, 1.0);
        while reader.next()? {
            if reader.code() == 0 {
                break;
            }
            if Self::apply_common_code(reader, &mut h.common)? {
                if reader.code() == 0 {
                    break;
                }
                continue;
            }
            match reader.code() {
                10 => h.axis_base_point.x = reader.value().as_f64(),
                20 => h.axis_base_point.y = reader.value().as_f64(),
                30 => h.axis_base_point.z = reader.value().as_f64(),
                11 => h.start_point.x = reader.value().as_f64(),
                21 => h.start_point.y = reader.value().as_f64(),
                31 => h.start_point.z = reader.value().as_f64(),
                12 => h.axis_vector.x = reader.value().as_f64(),
                22 => h.axis_vector.y = reader.value().as_f64(),
                32 => h.axis_vector.z = reader.value().as_f64(),
                40 => h.radius = reader.value().as_f64(),
                41 => h.turns = reader.value().as_f64(),
                42 => h.turn_height = reader.value().as_f64(),
                90 => h.major_release_number = reader.value().as_i32(),
                91 => h.maintenance_release_number = reader.value().as_i32(),
                280 => h.constrain = reader.value().as_i16(),
                290 => h.handedness = reader.value().as_bool(),
                _ => {}
            }
        }
        Ok(h)
    }

    fn read_solid(reader: &mut dyn ICodeValueReader) -> Result<Solid> {
        let mut s = Solid::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => s.first_vertex.x = reader.value().as_f64(),
                20 => s.first_vertex.y = reader.value().as_f64(),
                30 => s.elevation = reader.value().as_f64(),
                11 => s.second_vertex.x = reader.value().as_f64(),
                21 => s.second_vertex.y = reader.value().as_f64(),
                12 => s.third_vertex.x = reader.value().as_f64(),
                22 => s.third_vertex.y = reader.value().as_f64(),
                13 => s.fourth_vertex.x = reader.value().as_f64(),
                23 => s.fourth_vertex.y = reader.value().as_f64(),
                39 => s.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(s)
    }

    fn read_trace(reader: &mut dyn ICodeValueReader) -> Result<Trace> {
        let mut t = Trace::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => t.first_vertex.x = reader.value().as_f64(),
                20 => t.first_vertex.y = reader.value().as_f64(),
                30 => t.elevation = reader.value().as_f64(),
                11 => t.second_vertex.x = reader.value().as_f64(),
                21 => t.second_vertex.y = reader.value().as_f64(),
                12 => t.third_vertex.x = reader.value().as_f64(),
                22 => t.third_vertex.y = reader.value().as_f64(),
                13 => t.fourth_vertex.x = reader.value().as_f64(),
                23 => t.fourth_vertex.y = reader.value().as_f64(),
                39 => t.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(t)
    }

    fn read_face3d(reader: &mut dyn ICodeValueReader) -> Result<Face3D> {
        let mut f = Face3D::new(Vector3::ZERO, Vector3::ZERO, Vector3::ZERO, Vector3::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut f.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => f.first_vertex.x = reader.value().as_f64(),
                20 => f.first_vertex.y = reader.value().as_f64(),
                30 => f.first_vertex.z = reader.value().as_f64(),
                11 => f.second_vertex.x = reader.value().as_f64(),
                21 => f.second_vertex.y = reader.value().as_f64(),
                31 => f.second_vertex.z = reader.value().as_f64(),
                12 => f.third_vertex.x = reader.value().as_f64(),
                22 => f.third_vertex.y = reader.value().as_f64(),
                32 => f.third_vertex.z = reader.value().as_f64(),
                13 => f.fourth_vertex.x = reader.value().as_f64(),
                23 => f.fourth_vertex.y = reader.value().as_f64(),
                33 => f.fourth_vertex.z = reader.value().as_f64(),
                70 => f.edge_flags = Face3DEdgeFlags::from_bits_truncate(reader.value().as_i16()),
                _ => {}
            }
        }
        Ok(f)
    }

    fn read_text(reader: &mut dyn ICodeValueReader) -> Result<Text> {
        let mut t = Text::new("", Vector3::ZERO, 1.0);
        let mut first_pt = Vector3::ZERO;
        let mut second_pt = Vector3::ZERO;
        let mut has_second = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                1 => t.value = reader.value().as_str().to_string(),
                7 => t.style = reader.value().as_str().to_string(),
                10 => first_pt.x = reader.value().as_f64(),
                20 => first_pt.y = reader.value().as_f64(),
                30 => first_pt.z = reader.value().as_f64(),
                11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                21 => second_pt.y = reader.value().as_f64(),
                31 => second_pt.z = reader.value().as_f64(),
                39 => t.thickness = reader.value().as_f64(),
                40 => t.height = reader.value().as_f64().abs().max(f64::EPSILON),
                41 => {
                    let wf = reader.value().as_f64();
                    t.width_factor = if (0.01..=100.0).contains(&wf) { wf } else { 1.0 };
                }
                50 => t.rotation = reader.value().as_f64(),
                51 => t.oblique_angle = reader.value().as_f64(),
                71 => {
                    let g = reader.value().as_i16();
                    t.is_backward = (g & 2) != 0;
                    t.is_upside_down = (g & 4) != 0;
                }
                72 => h_align = reader.value().as_i16(),
                73 => v_align = reader.value().as_i16(),
                _ => {}
            }
        }
        t.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
        let ocs_pos = if has_second
            && !matches!(
                t.alignment,
                TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
            )
        {
            second_pt
        } else {
            first_pt
        };
        t.position = MathHelper::transform_3d(
            ocs_pos,
            t.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        Ok(t)
    }

    fn read_mtext(reader: &mut dyn ICodeValueReader) -> Result<MText> {
        let mut mt = MText::new("", Vector3::ZERO, 1.0);
        let mut text_buf = String::new();
        let mut direct_col_tags: Vec<IoDxfTag> = Vec::new();
        let mut embedded_tags: Vec<IoDxfTag> = Vec::new();
        let mut in_embedded = false;
        let mut bg_flags: i32 = 0;
        let mut bg_color = AciColor::DEFAULT;
        let mut bg_scale: f64 = 1.5;
        let mut bg_transparency = Transparency::default();
        let mut has_bg = false;
        let mut x_axis_dir = Vector3::ZERO;
        let mut use_x_axis_dir = false;
        let mut in_mtext_subclass = false;

        while reader.next()? {
            if reader.code() == 0 { break; }
            let code = reader.code();
            if !(in_embedded || (in_mtext_subclass && code == 48))
                && Self::apply_common_code(reader, &mut mt.common)?
            {
                if reader.code() == 0 {
                    break;
                }
                continue;
            }
            let code = reader.code();
            if in_embedded {
                if code == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    mt.common.object.add_xdata(xd);
                    if reader.code() == 0 { break; }
                    continue;
                }
                embedded_tags.push(IoDxfTag::new(code, reader.value().clone()));
                continue;
            }
            match code {
                100 if reader.value().as_str().eq_ignore_ascii_case("AcDbMText") => {
                    in_mtext_subclass = true;
                }
                3 | 1 => text_buf.push_str(reader.value().as_str()),
                7 => mt.style = reader.value().as_str().to_string(),
                10 => mt.position.x = reader.value().as_f64(),
                20 => mt.position.y = reader.value().as_f64(),
                30 => mt.position.z = reader.value().as_f64(),
                11 => { x_axis_dir.x = reader.value().as_f64(); use_x_axis_dir = true; }
                21 => { x_axis_dir.y = reader.value().as_f64(); use_x_axis_dir = true; }
                31 => { x_axis_dir.z = reader.value().as_f64(); use_x_axis_dir = true; }
                40 => mt.height = reader.value().as_f64().abs().max(f64::EPSILON),
                41 => mt.rectangle_width = reader.value().as_f64(),
                44 => mt.line_spacing_factor = reader.value().as_f64(),
                45 => {
                    bg_scale = reader.value().as_f64();
                    has_bg = true;
                }
                46 => {
                    mt.defined_height = reader.value().as_f64();
                    direct_col_tags.push(IoDxfTag::new(code, reader.value().clone()));
                }
                48 | 49 | 75 | 76 | 78 | 79 => {
                    direct_col_tags.push(IoDxfTag::new(code, reader.value().clone()));
                }
                50 => {
                    if direct_col_tags.iter().any(|t| t.code == 75) {
                        direct_col_tags.push(IoDxfTag::new(code, reader.value().clone()));
                    } else {
                        mt.rotation = reader.value().as_f64();
                        use_x_axis_dir = false;
                    }
                }
                63 => {
                    bg_color = AciColor::from_cad_index(reader.value().as_i16());
                    has_bg = true;
                }
                71 => {
                    if let Some(ap) = MTextAttachmentPoint::from_i16(reader.value().as_i16()) {
                        mt.attachment_point = ap;
                    }
                }
                72 => {
                    if let Some(dd) = MTextDrawingDirection::from_i16(reader.value().as_i16()) {
                        mt.drawing_direction = dd;
                    }
                }
                73 => {
                    if let Some(ls) = MTextLineSpacingStyle::from_i16(reader.value().as_i16()) {
                        mt.line_spacing_style = ls;
                    }
                }
                90 => {
                    bg_flags = reader.value().as_i32();
                    if bg_flags != 0 {
                        has_bg = true;
                    }
                }
                101 if reader.value().as_str() == "Embedded Object" => {
                    in_embedded = true;
                    embedded_tags.push(IoDxfTag::new(code, reader.value().clone()));
                }
                421 => {
                    bg_color = AciColor::from_true_color(reader.value().as_i32());
                    has_bg = true;
                }
                441 => {
                    bg_transparency = Transparency::from_alpha_value(reader.value().as_i32());
                    has_bg = true;
                }
                _ => {}
            }
        }
        if use_x_axis_dir && x_axis_dir.modulus() > f64::EPSILON {
            let (dir_ocs, _) = MathHelper::transform_wcs_to_ocs(x_axis_dir, mt.common.normal);
            if dir_ocs.modulus() > f64::EPSILON {
                mt.rotation =
                    MathHelper::normalize_angle(Vector2::angle(dir_ocs) * MathHelper::RAD_TO_DEG);
            }
        }
        mt.value = text_buf.replace("^I", "\t").replace("^J", "\\P");
        if has_bg {
            mt.background_fill = Some(MTextBackgroundFill {
                flags: MTextBackgroundFillFlags::from_bits_truncate(bg_flags),
                scale_factor: bg_scale,
                color: Some(bg_color),
                color_name: None,
                transparency: Some(bg_transparency),
            });
        }
        if !embedded_tags.is_empty() {
            if let Ok(cols) = DxfMTextColumns::parse_embedded_tags(&embedded_tags) {
                mt.defined_height = cols.defined_height;
                mt.columns = Some(cols);
            }
        } else if direct_col_tags.iter().any(|t| t.code != 46) {
            if let Ok((Some(cols), def_h)) = DxfMTextColumns::parse_direct_tags(&direct_col_tags) {
                if let Some(h) = def_h {
                    mt.defined_height = h;
                }
                mt.columns = Some(cols);
            }
        } else if let Some(acad) = mt.common.object.x_data.get("ACAD").cloned() {
            if let Ok((cols, def_h, retained)) =
                DxfMTextColumns::parse_legacy_xdata(&acad.x_data_record)
            {
                if let Some(h) = def_h {
                    mt.defined_height = h;
                }
                if let Some(c) = cols {
                    mt.columns = Some(c);
                }
                if retained.is_empty() {
                    mt.common.object.x_data.shift_remove("ACAD");
                } else if let Some(slot) = mt.common.object.x_data.get_mut("ACAD") {
                    slot.x_data_record = retained;
                }
            }
        }
        Ok(mt)
    }

    fn read_lwpolyline(reader: &mut dyn ICodeValueReader) -> Result<Polyline2D> {
        let mut pl = Polyline2D::new(Vec::new(), false);
        let mut constant_width = 0.0;
        let mut has_constant_width = false;
        let mut current: Option<(Polyline2DVertex, bool, bool)> = None;
        let mut explicit_widths: Vec<(bool, bool)> = Vec::new();
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut pl.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => {
                    if let Some((v, has_s, has_e)) = current.take() {
                        pl.vertexes.push(v);
                        explicit_widths.push((has_s, has_e));
                    }
                    let mut v = Polyline2DVertex::new(reader.value().as_f64(), 0.0);
                    v.start_width = constant_width;
                    v.end_width = constant_width;
                    current = Some((v, false, false));
                }
                20 => {
                    if let Some((v, _, _)) = &mut current {
                        v.position.y = reader.value().as_f64();
                    }
                }
                40 => {
                    if let Some((v, has_s, _)) = &mut current {
                        v.start_width = reader.value().as_f64();
                        *has_s = true;
                    }
                }
                41 => {
                    if let Some((v, _, has_e)) = &mut current {
                        v.end_width = reader.value().as_f64();
                        *has_e = true;
                    }
                }
                42 => {
                    if let Some((v, _, _)) = &mut current {
                        v.bulge = reader.value().as_f64();
                    }
                }
                43 => {
                    constant_width = reader.value().as_f64();
                    has_constant_width = true;
                }
                38 => pl.elevation = reader.value().as_f64(),
                39 => pl.thickness = reader.value().as_f64(),
                70 => {
                    let f = reader.value().as_i16();
                    pl.is_closed = (f & 1) != 0;
                    pl.linetype_generation = (f & 128) != 0;
                }
                _ => {}
            }
        }
        if let Some((v, has_s, has_e)) = current {
            pl.vertexes.push(v);
            explicit_widths.push((has_s, has_e));
        }
        if has_constant_width {
            for (v, (has_s, has_e)) in pl.vertexes.iter_mut().zip(explicit_widths) {
                if !has_s {
                    v.start_width = constant_width;
                }
                if !has_e {
                    v.end_width = constant_width;
                }
            }
        }
        Ok(pl)
    }

    fn read_polyline(reader: &mut dyn ICodeValueReader) -> Result<Option<EntityObject>> {
        let mut common = EntityCommon::new(EntityType::Polyline3D, DxfObjectCode::POLYLINE);
        let mut flags = PolylineTypeFlags::OPEN_POLYLINE;
        let mut smooth = PolylineSmoothType::NoSmooth;
        let mut m = 0i16;
        let mut n = 0i16;
        let mut density_m = 0i16;
        let mut density_n = 0i16;
        let mut elevation = 0.0;
        let mut thickness = 0.0;
        let mut default_sw = 0.0;
        let mut default_ew = 0.0;

        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                30 => elevation = reader.value().as_f64(),
                39 => thickness = reader.value().as_f64(),
                40 => default_sw = reader.value().as_f64(),
                41 => default_ew = reader.value().as_f64(),
                70 => flags = PolylineTypeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => m = reader.value().as_i16(),
                72 => n = reader.value().as_i16(),
                73 => density_m = reader.value().as_i16(),
                74 => density_n = reader.value().as_i16(),
                75 => {
                    if let Some(s) = PolylineSmoothType::from_i16(reader.value().as_i16()) {
                        smooth = s;
                    }
                }
                _ => {}
            }
        }

        let mut verts3d = Vec::new();
        let mut verts2d = Vec::new();
        let mut faces = Vec::new();
        let is_spline_fit = flags.contains(PolylineTypeFlags::SPLINE_FIT);

        while !reader.is_eof()
            && reader.code() == 0
            && reader
                .value()
                .as_str()
                .eq_ignore_ascii_case(DxfObjectCode::VERTEX)
        {
            let mut pos = Vector3::ZERO;
            let mut bulge = 0.0;
            let mut sw = default_sw;
            let mut ew = default_ew;
            let mut vflags = 0i16;
            let mut fidx = [0i16; 4];
            let mut face_layer: Option<String> = None;
            let mut face_color: Option<AciColor> = None;
            while reader.next()? {
                if reader.code() == 0 { break; }
                match reader.code() {
                    8 => face_layer = Some(reader.value().as_str().to_string()),
                    10 => pos.x = reader.value().as_f64(),
                    20 => pos.y = reader.value().as_f64(),
                    30 => pos.z = reader.value().as_f64(),
                    40 => sw = reader.value().as_f64(),
                    41 => ew = reader.value().as_f64(),
                    42 => bulge = reader.value().as_f64(),
                    62 => {
                        if !face_color.is_some_and(|c| c.use_true_color) {
                            face_color = Some(AciColor::from_cad_index(reader.value().as_i16()));
                        }
                    }
                    420 => face_color = Some(AciColor::from_true_color(reader.value().as_i32())),
                    70 => vflags = reader.value().as_i16(),
                    71 => fidx[0] = reader.value().as_i16(),
                    72 => fidx[1] = reader.value().as_i16(),
                    73 => fidx[2] = reader.value().as_i16(),
                    74 => fidx[3] = reader.value().as_i16(),
                    _ => {}
                }
            }
            if flags.contains(PolylineTypeFlags::POLYFACE_MESH) && (vflags & 128) != 0 && (vflags & 64) == 0 {
                let idx_vec: Vec<i16> = fidx.into_iter().filter(|&x| x != 0).collect();
                if !idx_vec.is_empty() {
                    let mut f = PolyfaceMeshFace::new(idx_vec);
                    f.face_layer = face_layer;
                    f.face_color = face_color;
                    faces.push(f);
                }
            } else {
                // Skip spline control-frame vertices (bit 16) when spline-fitted vertices are present
                // so control frame and fitted vertices don't interleave into zigzags.
                if is_spline_fit && (vflags & 16) != 0 {
                    continue;
                }
                verts3d.push(pos);
                verts2d.push(Polyline2DVertex {
                    position: pos.to_vector2(),
                    start_width: sw,
                    end_width: ew,
                    bulge,
                    identifier: 0,
                });
            }
        }

        // Consume SEQEND
        if reader.code() == 0
            && reader
                .value()
                .as_str()
                .eq_ignore_ascii_case(DxfObjectCode::END_SEQUENCE)
        {
            while reader.next()? {
                if reader.code() == 0 { break; }
            }
        }

        if flags.contains(PolylineTypeFlags::POLYFACE_MESH) {
            common.entity_type = EntityType::PolyfaceMesh;
            let mut pf = PolyfaceMesh::new(verts3d, faces);
            pf.common = common;
            Ok(Some(pf.into()))
        } else if flags.contains(PolylineTypeFlags::POLYGON_MESH_3D) {
            common.entity_type = EntityType::PolygonMesh;
            let mut pm = PolygonMesh::new(m, n, verts3d);
            pm.common = common;
            pm.is_closed_in_m = flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M);
            pm.is_closed_in_n = flags.contains(PolylineTypeFlags::CLOSED_POLYGON_MESH_IN_N);
            pm.smooth_type = smooth;
            pm.density_m = density_m;
            pm.density_n = density_n;
            Ok(Some(pm.into()))
        } else if flags.contains(PolylineTypeFlags::POLYLINE_3D) {
            let mut pl3 = Polyline3D::new(
                verts3d,
                flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M),
            );
            pl3.common = common;
            pl3.smooth_type = smooth;
            pl3.linetype_generation = flags.contains(PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN);
            Ok(Some(pl3.into()))
        } else {
            common.entity_type = EntityType::Polyline2D;
            common.object.code_name = DxfObjectCode::LW_POLYLINE.to_string();
            let mut pl2 = Polyline2D::new(
                verts2d,
                flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M),
            );
            pl2.common = common;
            pl2.elevation = elevation;
            pl2.thickness = thickness;
            pl2.linetype_generation = flags.contains(PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN);
            Ok(Some(pl2.into()))
        }
    }

    fn read_spline(reader: &mut dyn ICodeValueReader) -> Result<Spline> {
        let mut s = Spline::from_control_points(Vec::new(), 3, false);
        let mut cur_ctrl: Option<Vector3> = None;
        let mut cur_fit: Option<Vector3> = None;
        let mut start_t = Vector3::ZERO;
        let mut has_st = false;
        let mut end_t = Vector3::ZERO;
        let mut has_et = false;

        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                70 => s.flags = SplineTypeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => s.degree = reader.value().as_i16(),
                40 => s.knots.push(reader.value().as_f64()),
                41 => s.weights.push(reader.value().as_f64()),
                42 => s.knot_tolerance = reader.value().as_f64(),
                43 => s.control_point_tolerance = reader.value().as_f64(),
                44 => s.fit_tolerance = reader.value().as_f64(),
                10 => {
                    if let Some(p) = cur_ctrl.take() { s.control_points.push(p); }
                    cur_ctrl = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                20 => { if let Some(p) = &mut cur_ctrl { p.y = reader.value().as_f64(); } }
                30 => { if let Some(p) = &mut cur_ctrl { p.z = reader.value().as_f64(); } }
                11 => {
                    if let Some(p) = cur_fit.take() { s.fit_points.push(p); }
                    cur_fit = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                21 => { if let Some(p) = &mut cur_fit { p.y = reader.value().as_f64(); } }
                31 => { if let Some(p) = &mut cur_fit { p.z = reader.value().as_f64(); } }
                12 => { start_t.x = reader.value().as_f64(); has_st = true; }
                22 => start_t.y = reader.value().as_f64(),
                32 => start_t.z = reader.value().as_f64(),
                13 => { end_t.x = reader.value().as_f64(); has_et = true; }
                23 => end_t.y = reader.value().as_f64(),
                33 => end_t.z = reader.value().as_f64(),
                _ => {}
            }
        }
        if let Some(p) = cur_ctrl { s.control_points.push(p); }
        if let Some(p) = cur_fit { s.fit_points.push(p); }
        if s.weights.len() != s.control_points.len() && !s.control_points.is_empty() {
            s.weights = vec![1.0; s.control_points.len()];
        }
        if has_st { s.start_tangent = Some(start_t); }
        if has_et { s.end_tangent = Some(end_t); }
        if s.flags.contains(SplineTypeFlags::FIT_POINT_CREATION_METHOD)
            || (s.control_points.is_empty() && !s.fit_points.is_empty())
        {
            s.creation_method = SplineCreationMethod::FitPoints;
        }
        if s.flags.contains(SplineTypeFlags::FIT_SQRT_CHORD) {
            s.knot_parameterization = SplineKnotParameterization::FitSqrtChord;
        } else if s.flags.contains(SplineTypeFlags::FIT_UNIFORM) {
            s.knot_parameterization = SplineKnotParameterization::FitUniform;
        } else if s.flags.contains(SplineTypeFlags::FIT_CUSTOM) {
            s.knot_parameterization = SplineKnotParameterization::FitCustom;
        } else {
            s.knot_parameterization = SplineKnotParameterization::FitChord;
        }
        Ok(s)
    }

    fn read_hatch(reader: &mut dyn ICodeValueReader) -> Result<Hatch> {
        let mut h = Hatch::new(HatchPattern::solid(), Vec::new());
        let mut num_paths = 0i32;
        let mut raw_pattern_lines: Vec<HatchPatternLineDefinition> = Vec::new();
        let mut is_gradient = false;
        let mut grad_angle = 0.0;
        let mut grad_shift = 0.0;
        let mut grad_single_color = false;
        let mut grad_tint = 0.0;
        let mut grad_name = String::new();
        let mut grad_colors: Vec<AciColor> = Vec::new();
        let mut advance = true;
        loop {
            if advance && !reader.next()? {
                break;
            }
            advance = true;
            if reader.code() == 0 {
                break;
            }
            if Self::apply_common_code(reader, &mut h.common)? {
                if reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            match reader.code() {
                2 => h.pattern.name = reader.value().as_str().to_string(),
                30 => h.elevation = reader.value().as_f64(),
                47 => h.pixel_size = reader.value().as_f64(),
                70 => {
                    h.pattern.fill = if reader.value().as_i16() == 1 {
                        HatchFillType::SolidFill
                    } else {
                        HatchFillType::PatternFill
                    };
                }
                71 => h.associative = reader.value().as_i16() != 0,
                91 => {
                    num_paths = reader.value().as_i32();
                    if num_paths > 0 {
                        if !reader.next()? {
                            break;
                        }
                        for _ in 0..num_paths {
                            if reader.code() == 0 {
                                break;
                            }
                            if let Some(path) = Self::read_hatch_boundary_path(reader)? {
                                h.boundary_paths.push(path);
                            }
                            if reader.code() == 0 {
                                break;
                            }
                        }
                        // read_hatch_boundary_path leaves reader positioned at the tag
                        // immediately following the last boundary path.
                        advance = false;
                    }
                }
                75 => {
                    h.pattern.style = match reader.value().as_i16() {
                        1 => HatchStyle::Outer,
                        2 => HatchStyle::Ignore,
                        _ => HatchStyle::Normal,
                    };
                }
                76 => {
                    h.pattern.hatch_type = match reader.value().as_i16() {
                        0 => HatchType::UserDefined,
                        2 => HatchType::Custom,
                        _ => HatchType::Predefined,
                    };
                }
                52 => h.pattern.angle = reader.value().as_f64(),
                41 => h.pattern.scale = reader.value().as_f64(),
                77 => h.pattern.is_double = reader.value().as_i16() != 0,
                78 => {
                    let num_defs = reader.value().as_i16().max(0) as usize;
                    raw_pattern_lines.clear();
                    if num_defs > 0 {
                        if !reader.next()? {
                            break;
                        }
                        for _ in 0..num_defs {
                            if reader.code() == 0 {
                                break;
                            }
                            let mut def = HatchPatternLineDefinition {
                                angle: 0.0,
                                origin: Vector2::ZERO,
                                delta: Vector2::ZERO,
                                dash_pattern: Vec::new(),
                            };
                            let mut seen_angle = false;
                            let mut expected_dashes = 0usize;
                            loop {
                                match reader.code() {
                                    53 => {
                                        if seen_angle {
                                            break;
                                        }
                                        seen_angle = true;
                                        def.angle = reader.value().as_f64();
                                    }
                                    43 => def.origin.x = reader.value().as_f64(),
                                    44 => def.origin.y = reader.value().as_f64(),
                                    45 => def.delta.x = reader.value().as_f64(),
                                    46 => def.delta.y = reader.value().as_f64(),
                                    79 => expected_dashes = reader.value().as_i16().max(0) as usize,
                                    49 => {
                                        def.dash_pattern.push(reader.value().as_f64());
                                        if def.dash_pattern.len() >= expected_dashes && expected_dashes > 0 {
                                            if !reader.next()? {
                                                break;
                                            }
                                            break;
                                        }
                                    }
                                    _ => break,
                                }
                                if !reader.next()? {
                                    break;
                                }
                            }
                            raw_pattern_lines.push(def);
                        }
                        advance = false;
                    }
                }
                98 => {
                    let num_seeds = reader.value().as_i32().max(0) as usize;
                    h.seed_points.clear();
                    for _ in 0..num_seeds {
                        let mut sx = 0.0;
                        let mut sy = 0.0;
                        if reader.next()? && reader.code() == 10 {
                            sx = reader.value().as_f64();
                        }
                        if reader.next()? && reader.code() == 20 {
                            sy = reader.value().as_f64();
                        }
                        h.seed_points.push(Vector2::new(sx, sy));
                    }
                }
                450 => is_gradient = reader.value().as_i32() != 0,
                460 => grad_angle = reader.value().as_f64() * MathHelper::RAD_TO_DEG,
                461 => grad_shift = reader.value().as_f64(),
                452 => grad_single_color = reader.value().as_i32() != 0,
                462 => grad_tint = reader.value().as_f64(),
                470 => grad_name = reader.value().as_str().to_string(),
                63 => grad_colors.push(AciColor::from_cad_index(reader.value().as_i16())),
                421 => {
                    let tc = AciColor::from_true_color(reader.value().as_i32());
                    if let Some(last) = grad_colors.last_mut() {
                        *last = tc;
                    } else {
                        grad_colors.push(tc);
                    }
                }
                _ => {}
            }
        }
        // Convert DXF global pattern definitions into PAT-local definitions (matching C# ToPatternLine).
        if !raw_pattern_lines.is_empty() {
            let scale = if h.pattern.scale.abs() > 1e-12 {
                h.pattern.scale
            } else {
                1.0
            };
            let (sin_origin, cos_origin) = (h.pattern.angle * MathHelper::DEG_TO_RAD).sin_cos();
            h.pattern.line_definitions = raw_pattern_lines
                .into_iter()
                .map(|raw| {
                    let local_origin = Vector2::new(
                        cos_origin * raw.origin.x / scale + sin_origin * raw.origin.y / scale,
                        -sin_origin * raw.origin.x / scale + cos_origin * raw.origin.y / scale,
                    );
                    let (sin_delta, cos_delta) = (raw.angle * MathHelper::DEG_TO_RAD).sin_cos();
                    let local_delta = Vector2::new(
                        cos_delta * raw.delta.x / scale + sin_delta * raw.delta.y / scale,
                        -sin_delta * raw.delta.x / scale + cos_delta * raw.delta.y / scale,
                    );
                    HatchPatternLineDefinition {
                        angle: raw.angle - h.pattern.angle,
                        origin: local_origin,
                        delta: local_delta,
                        dash_pattern: raw.dash_pattern.into_iter().map(|d| d / scale).collect(),
                    }
                })
                .collect();
        }
        if is_gradient {
            let gtype = match grad_name.to_ascii_uppercase().as_str() {
                "CYLINDER" => HatchGradientPatternType::Cylinder,
                "INVCYLINDER" => HatchGradientPatternType::InvCylinder,
                "SPHERICAL" => HatchGradientPatternType::Spherical,
                "INVSPHERICAL" => HatchGradientPatternType::InvSpherical,
                "HEMISPHERICAL" => HatchGradientPatternType::Hemispherical,
                "INVHEMISPHERICAL" => HatchGradientPatternType::InvHemispherical,
                "CURVED" => HatchGradientPatternType::Curved,
                "INVCURVED" => HatchGradientPatternType::InvCurved,
                _ => HatchGradientPatternType::Linear,
            };
            let c1 = grad_colors.first().copied().unwrap_or(AciColor::BLUE);
            let c2 = grad_colors.get(1).copied().unwrap_or(AciColor::YELLOW);
            h.gradient = Some(HatchGradientPattern {
                gradient_type: gtype,
                color1: c1,
                color2: c2,
                single_color: grad_single_color,
                tint: grad_tint,
                angle: grad_angle,
                centered: grad_shift.abs() < 0.5,
            });
        }
        let _ = num_paths;
        Ok(h)
    }

    /// Reads one hatch boundary path starting with `reader` positioned on group `92`,
    /// and leaves `reader` positioned on the first tag AFTER the boundary path.
    fn read_hatch_boundary_path(reader: &mut dyn ICodeValueReader) -> Result<Option<HatchBoundaryPath>> {
        if reader.code() != 92 {
            return Ok(None);
        }
        let flags = HatchBoundaryPathTypeFlags::from_bits_truncate(reader.value().as_i32());
        let mut edges = Vec::new();

        if flags.contains(HatchBoundaryPathTypeFlags::POLYLINE) {
            let mut has_bulge = false;
            let mut is_closed = false;
            let mut num_verts = 0i32;
            let mut verts = Vec::new();
            while reader.next()? {
                match reader.code() {
                    72 => has_bulge = reader.value().as_i16() != 0,
                    73 => is_closed = reader.value().as_i16() != 0,
                    93 => {
                        num_verts = reader.value().as_i32();
                        break;
                    }
                    0 => return Ok(None),
                    _ => {}
                }
            }
            // Advance to first vertex (code 10) or next tag if num_verts == 0.
            let mut has_tag = reader.next()?;
            for _ in 0..num_verts {
                if !has_tag || reader.code() == 0 {
                    break;
                }
                let mut x = 0.0;
                let mut y = 0.0;
                let mut bulge = 0.0;
                if reader.code() == 10 {
                    x = reader.value().as_f64();
                    has_tag = reader.next()?;
                }
                if has_tag && reader.code() == 20 {
                    y = reader.value().as_f64();
                    has_tag = reader.next()?;
                }
                // Optional bulge code 42: only consume if present!
                if has_bulge && has_tag && reader.code() == 42 {
                    bulge = reader.value().as_f64();
                    has_tag = reader.next()?;
                }
                verts.push((Vector2::new(x, y), bulge));
            }
            edges.push(HatchBoundaryPathEdge::Polyline { vertexes: verts, is_closed });
        } else {
            let mut num_edges = 0i32;
            if reader.next()? && reader.code() == 93 {
                num_edges = reader.value().as_i32();
            }
            let mut has_tag = reader.next()?;
            for _ in 0..num_edges {
                if !has_tag || reader.code() == 0 {
                    break;
                }
                let edge_type = if reader.code() == 72 {
                    let t = reader.value().as_i16();
                    has_tag = reader.next()?;
                    t
                } else {
                    0
                };
                match edge_type {
                    1 => {
                        // Line
                        let (mut sx, mut sy, mut ex, mut ey) = (0.0, 0.0, 0.0, 0.0);
                        while has_tag {
                            match reader.code() {
                                10 => sx = reader.value().as_f64(),
                                20 => sy = reader.value().as_f64(),
                                11 => ex = reader.value().as_f64(),
                                21 => ey = reader.value().as_f64(),
                                _ => break,
                            }
                            has_tag = reader.next()?;
                        }
                        edges.push(HatchBoundaryPathEdge::Line {
                            start: Vector2::new(sx, sy),
                            end: Vector2::new(ex, ey),
                        });
                    }
                    2 => {
                        // Arc
                        let (mut cx, mut cy, mut r, mut sa, mut ea, mut ccw) = (0.0, 0.0, 1.0, 0.0, 360.0, true);
                        while has_tag {
                            match reader.code() {
                                10 => cx = reader.value().as_f64(),
                                20 => cy = reader.value().as_f64(),
                                40 => r = reader.value().as_f64(),
                                50 => sa = reader.value().as_f64(),
                                51 => ea = reader.value().as_f64(),
                                73 => ccw = reader.value().as_i16() != 0,
                                _ => break,
                            }
                            has_tag = reader.next()?;
                        }
                        edges.push(HatchBoundaryPathEdge::Arc {
                            center: Vector2::new(cx, cy),
                            radius: r,
                            start_angle: sa,
                            end_angle: ea,
                            is_counter_clockwise: ccw,
                        });
                    }
                    3 => {
                        // Ellipse
                        let (mut cx, mut cy, mut mx, mut my, mut ratio, mut sa, mut ea, mut ccw) =
                            (0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 360.0, true);
                        while has_tag {
                            match reader.code() {
                                10 => cx = reader.value().as_f64(),
                                20 => cy = reader.value().as_f64(),
                                11 => mx = reader.value().as_f64(),
                                21 => my = reader.value().as_f64(),
                                40 => ratio = reader.value().as_f64(),
                                50 => sa = reader.value().as_f64(),
                                51 => ea = reader.value().as_f64(),
                                73 => ccw = reader.value().as_i16() != 0,
                                _ => break,
                            }
                            has_tag = reader.next()?;
                        }
                        edges.push(HatchBoundaryPathEdge::Ellipse {
                            center: Vector2::new(cx, cy),
                            end_major_axis: Vector2::new(mx, my),
                            minor_ratio: ratio,
                            start_angle: sa,
                            end_angle: ea,
                            is_counter_clockwise: ccw,
                        });
                    }
                    4 => {
                        // Spline — carefully avoid consuming the boundary path's own group 97
                        // (number of source boundary object handles) after the last spline edge!
                        let mut degree = 3i32;
                        let mut is_rational = false;
                        let mut is_periodic = false;
                        let mut knots = Vec::new();
                        let mut control_points: Vec<(Vector2, f64)> = Vec::new();
                        let mut fit_points: Vec<Vector2> = Vec::new();
                        let mut pending_cp_x: Option<f64> = None;
                        let mut pending_fit_x: Option<f64> = None;
                        let mut expected_ctrl: Option<usize> = None;
                        let mut seen_fit_count = false;
                        while has_tag {
                            match reader.code() {
                                94 => degree = reader.value().as_i32(),
                                73 => is_rational = reader.value().as_i16() != 0,
                                74 => is_periodic = reader.value().as_i16() != 0,
                                95 => {}
                                96 => expected_ctrl = Some(reader.value().as_i32().max(0) as usize),
                                97 => {
                                    // If we have already seen spline fit-point count OR we haven't finished
                                    // control points yet, stop so the boundary path reader handles path-level 97.
                                    if seen_fit_count {
                                        break;
                                    }
                                    let fit_n = reader.value().as_i32().max(0) as usize;
                                    // Peek the next tag: if fit_n > 0 and next tag is 330 (source handle),
                                    // then THIS 97 was actually the path-level source count (pre-R2010 DXF)!
                                    // Otherwise if fit_n == 0 and next tag is NOT 97/72/11/12/13 (e.g. 92/75),
                                    // it was also path-level 97=0 (already consumed with 0 source handles).
                                    if !reader.next()? {
                                        has_tag = false;
                                        break;
                                    }
                                    if fit_n > 0 && reader.code() == 330 {
                                        // Consume the fit_n source handles that belonged to path-level 97!
                                        for _ in 0..fit_n {
                                            if !reader.next()? {
                                                has_tag = false;
                                                break;
                                            }
                                        }
                                        break;
                                    }
                                    seen_fit_count = true;
                                    if matches!(reader.code(), 11 | 21 | 12 | 22 | 13 | 23) {
                                        continue;
                                    } else {
                                        // Next tag is path-level 97, next edge 72, next path 92, or hatch 75:
                                        // leave reader positioned on it without advancing!
                                        break;
                                    }
                                }
                                40 => knots.push(reader.value().as_f64()),
                                10 => pending_cp_x = Some(reader.value().as_f64()),
                                20 => {
                                    let x = pending_cp_x.take().unwrap_or(0.0);
                                    control_points.push((Vector2::new(x, reader.value().as_f64()), 1.0));
                                }
                                42 => {
                                    if let Some(last) = control_points.last_mut() {
                                        last.1 = reader.value().as_f64();
                                    }
                                }
                                11 => pending_fit_x = Some(reader.value().as_f64()),
                                21 => {
                                    let x = pending_fit_x.take().unwrap_or(0.0);
                                    fit_points.push(Vector2::new(x, reader.value().as_f64()));
                                }
                                12 | 22 | 13 | 23 => {}
                                _ => break,
                            }
                            let _ = expected_ctrl;
                            has_tag = reader.next()?;
                        }
                        edges.push(HatchBoundaryPathEdge::Spline {
                            degree,
                            is_rational,
                            is_periodic,
                            knots,
                            control_points,
                            fit_points,
                        });
                    }
                    _ => {
                        // Skip unknown edge tags until next edge (72), source handles (97), next path (92), or end
                        while has_tag
                            && !matches!(reader.code(), 0 | 72 | 75 | 92 | 97)
                        {
                            has_tag = reader.next()?;
                        }
                    }
                }
            }
        }

        // Skip source boundary object handles (code 97 + N * 330) and leave reader on the next tag.
        if reader.code() == 97 {
            let count = reader.value().as_i32().max(0);
            for _ in 0..count {
                let _ = reader.next()?;
            }
            let _ = reader.next()?;
        }

        Ok(Some(HatchBoundaryPath {
            path_type_flags: flags,
            edges,
        }))
    }

    fn read_insert(reader: &mut dyn ICodeValueReader) -> Result<Insert> {
        let mut ins = Insert::new("");
        let mut has_attribs = false;
        let mut ocs_pos = Vector3::ZERO;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut ins.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                2 => ins.block_name = reader.value().as_str().to_string(),
                10 => ocs_pos.x = reader.value().as_f64(),
                20 => ocs_pos.y = reader.value().as_f64(),
                30 => ocs_pos.z = reader.value().as_f64(),
                41 => ins.scale.x = reader.value().as_f64(),
                42 => ins.scale.y = reader.value().as_f64(),
                43 => ins.scale.z = reader.value().as_f64(),
                50 => ins.rotation = reader.value().as_f64(),
                66 => has_attribs = reader.value().as_i16() != 0,
                70 => ins.column_count = reader.value().as_i16().max(1),
                71 => ins.row_count = reader.value().as_i16().max(1),
                44 => ins.column_spacing = reader.value().as_f64(),
                45 => ins.row_spacing = reader.value().as_f64(),
                _ => {}
            }
        }
        ins.position = MathHelper::transform_3d(
            ocs_pos,
            ins.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        if has_attribs {
            while !reader.is_eof()
                && reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::ATTRIBUTE)
            {
                let mut att = Attribute::new("", "");
                let mut first_pt = Vector3::ZERO;
                let mut second_pt = Vector3::ZERO;
                let mut has_second = false;
                let mut h_align = 0i16;
                let mut v_align = 0i16;
                while reader.next()? {
                    if reader.code() == 0 { break; }
                    match reader.code() {
                        5 => att.object.handle = Some(reader.value().as_str().to_string()),
                        1 => att.value = reader.value().as_str().to_string(),
                        2 => att.tag = reader.value().as_str().to_string(),
                        6 => att.linetype = reader.value().as_str().to_string(),
                        7 => att.style = reader.value().as_str().to_string(),
                        8 => att.layer = reader.value().as_str().to_string(),
                        10 => first_pt.x = reader.value().as_f64(),
                        20 => first_pt.y = reader.value().as_f64(),
                        30 => first_pt.z = reader.value().as_f64(),
                        11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                        21 => second_pt.y = reader.value().as_f64(),
                        31 => second_pt.z = reader.value().as_f64(),
                        40 => att.height = reader.value().as_f64().abs().max(f64::EPSILON),
                        41 => att.width_factor = reader.value().as_f64(),
                        48 => att.linetype_scale_value = reader.value().as_f64(),
                        50 => att.rotation = reader.value().as_f64(),
                        51 => att.oblique_angle = reader.value().as_f64(),
                        60 => {
                            if reader.value().as_i16() != 0 {
                                att.flags |= AttributeFlags::HIDDEN;
                            }
                        }
                        62 => att.color = AciColor::from_cad_index(reader.value().as_i16()),
                        420 => att.color = AciColor::from_true_color(reader.value().as_i32()),
                        70 => att.flags |= AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                        71 => {
                            let g = reader.value().as_i16();
                            att.is_backward = (g & 2) != 0;
                            att.is_upside_down = (g & 4) != 0;
                        }
                        72 => h_align = reader.value().as_i16(),
                        74 => v_align = reader.value().as_i16(),
                        210 => att.normal.x = reader.value().as_f64(),
                        220 => att.normal.y = reader.value().as_f64(),
                        230 => att.normal.z = reader.value().as_f64(),
                        370 => {
                            if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                att.lineweight = lw;
                            }
                        }
                        440 => att.transparency = Transparency::from_alpha_value(reader.value().as_i32()),
                        _ => {}
                    }
                }
                att.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
                let att_ocs = if has_second && att.alignment != TextAlignment::BaselineLeft {
                    second_pt
                } else {
                    first_pt
                };
                att.position = MathHelper::transform_3d(
                    att_ocs,
                    att.normal,
                    crate::coordinate_system::CoordinateSystem::Object,
                    crate::coordinate_system::CoordinateSystem::World,
                );
                ins.attributes.push(att);
            }
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_SEQUENCE)
            {
                while reader.next()? {
                    if reader.code() == 0 { break; }
                }
            }
        }
        Ok(ins)
    }

    fn read_attdef(reader: &mut dyn ICodeValueReader) -> Result<AttributeDefinition> {
        let mut ad = AttributeDefinition::new("");
        let mut first_pt = Vector3::ZERO;
        let mut second_pt = Vector3::ZERO;
        let mut has_second = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        while reader.next()? {
            if reader.code() == 0 { break; }
            match reader.code() {
                5 => ad.object.handle = Some(reader.value().as_str().to_string()),
                1 => ad.value = reader.value().as_str().to_string(),
                2 => ad.tag = reader.value().as_str().to_string(),
                3 => ad.prompt = reader.value().as_str().to_string(),
                6 => ad.linetype = reader.value().as_str().to_string(),
                7 => ad.style = reader.value().as_str().to_string(),
                8 => ad.layer = reader.value().as_str().to_string(),
                10 => first_pt.x = reader.value().as_f64(),
                20 => first_pt.y = reader.value().as_f64(),
                30 => first_pt.z = reader.value().as_f64(),
                11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                21 => second_pt.y = reader.value().as_f64(),
                31 => second_pt.z = reader.value().as_f64(),
                40 => ad.height = reader.value().as_f64().abs().max(f64::EPSILON),
                41 => ad.width_factor = reader.value().as_f64(),
                48 => ad.linetype_scale_value = reader.value().as_f64(),
                50 => ad.rotation = reader.value().as_f64(),
                51 => ad.oblique_angle = reader.value().as_f64(),
                60 => {
                    if reader.value().as_i16() != 0 {
                        ad.flags |= AttributeFlags::HIDDEN;
                    }
                }
                62 => ad.color = AciColor::from_cad_index(reader.value().as_i16()),
                420 => ad.color = AciColor::from_true_color(reader.value().as_i32()),
                70 => ad.flags |= AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => {
                    let g = reader.value().as_i16();
                    ad.is_backward = (g & 2) != 0;
                    ad.is_upside_down = (g & 4) != 0;
                }
                72 => h_align = reader.value().as_i16(),
                74 => v_align = reader.value().as_i16(),
                210 => ad.normal.x = reader.value().as_f64(),
                220 => ad.normal.y = reader.value().as_f64(),
                230 => ad.normal.z = reader.value().as_f64(),
                370 => {
                    if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                        ad.lineweight = lw;
                    }
                }
                440 => ad.transparency = Transparency::from_alpha_value(reader.value().as_i32()),
                _ => {}
            }
        }
        ad.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
        let ad_ocs = if has_second && ad.alignment != TextAlignment::BaselineLeft {
            second_pt
        } else {
            first_pt
        };
        ad.position = MathHelper::transform_3d(
            ad_ocs,
            ad.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        Ok(ad)
    }

    fn read_dimension(reader: &mut dyn ICodeValueReader, is_arc_dim: bool) -> Result<Dimension> {
        let mut d = Dimension::linear(Vector2::ZERO, Vector2::ZERO, 0.0, 0.0);
        if is_arc_dim {
            d.dimension_type = DimensionType::ArcLength;
        }
        let mut has_pt16 = false;
        let mut pt16 = Vector3::ZERO;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut d.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                1 => {
                    let s = reader.value().as_str();
                    if !s.is_empty() { d.user_text = Some(s.to_string()); }
                }
                2 => d.block_name = reader.value().as_str().to_string(),
                3 => d.style = reader.value().as_str().to_string(),
                10 => d.definition_point.x = reader.value().as_f64(),
                20 => d.definition_point.y = reader.value().as_f64(),
                30 => d.definition_point.z = reader.value().as_f64(),
                11 => d.text_reference_point.x = reader.value().as_f64(),
                21 => d.text_reference_point.y = reader.value().as_f64(),
                31 => d.elevation = reader.value().as_f64(),
                13 => d.first_reference_point.x = reader.value().as_f64(),
                23 => d.first_reference_point.y = reader.value().as_f64(),
                33 => d.first_reference_point.z = reader.value().as_f64(),
                14 => d.second_reference_point.x = reader.value().as_f64(),
                24 => d.second_reference_point.y = reader.value().as_f64(),
                34 => d.second_reference_point.z = reader.value().as_f64(),
                15 => d.arc_definition_point.x = reader.value().as_f64(),
                25 => d.arc_definition_point.y = reader.value().as_f64(),
                35 => d.arc_definition_point.z = reader.value().as_f64(),
                16 => { pt16.x = reader.value().as_f64(); has_pt16 = true; }
                26 => { pt16.y = reader.value().as_f64(); has_pt16 = true; }
                36 => { pt16.z = reader.value().as_f64(); has_pt16 = true; }
                40 => d.leader_length = reader.value().as_f64(),
                41 => d.line_spacing_factor = reader.value().as_f64(),
                42 => d.measurement = reader.value().as_f64(),
                50 => d.rotation = reader.value().as_f64(),
                52 => d.oblique_angle = reader.value().as_f64(),
                53 => d.text_rotation = reader.value().as_f64(),
                70 => {
                    let raw70 = reader.value().as_i16();
                    if !is_arc_dim {
                        if let Some(dt) = DimensionType::from_i16(raw70) {
                            d.dimension_type = dt;
                        }
                    }
                    d.ordinate_axis = if (raw70 & 64) != 0 {
                        OrdinateDimensionAxis::X
                    } else {
                        OrdinateDimensionAxis::Y
                    };
                    d.text_position_manually_set_flag = (raw70 & 128) != 0;
                }
                71 => {
                    if let Some(ap) = MTextAttachmentPoint::from_i16(reader.value().as_i16()) {
                        d.attachment_point = ap;
                    }
                }
                72 => {
                    if let Some(ls) = MTextLineSpacingStyle::from_i16(reader.value().as_i16()) {
                        d.line_spacing_style = ls;
                    }
                }
                _ => {}
            }
        }
        if has_pt16 && matches!(d.dimension_type, DimensionType::Angular) {
            d.arc_definition_point = MathHelper::transform_3d(
                pt16,
                d.common.normal,
                crate::coordinate_system::CoordinateSystem::Object,
                crate::coordinate_system::CoordinateSystem::World,
            );
        }
        if matches!(d.dimension_type, DimensionType::Radius | DimensionType::Diameter)
            && d.first_reference_point == Vector3::ZERO
            && d.arc_definition_point != Vector3::ZERO
        {
            d.first_reference_point = d.arc_definition_point;
        }
        Ok(d)
    }

    fn read_leader(reader: &mut dyn ICodeValueReader) -> Result<Leader> {
        let mut l = Leader::new(Vec::new());
        let mut raw_verts: Vec<Vector3> = Vec::new();
        let mut cur: Option<Vector3> = None;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                3 => l.style = reader.value().as_str().to_string(),
                71 => l.show_arrowhead = reader.value().as_i16() != 0,
                72 => {
                    l.path_type = if reader.value().as_i16() == 1 {
                        LeaderPathType::Spline
                    } else {
                        LeaderPathType::StraightLineSegments
                    };
                }
                75 => l.has_hookline = reader.value().as_i16() != 0,
                10 => {
                    if let Some(v) = cur.take() { raw_verts.push(v); }
                    cur = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                20 => { if let Some(v) = &mut cur { v.y = reader.value().as_f64(); } }
                30 => { if let Some(v) = &mut cur { v.z = reader.value().as_f64(); } }
                340 => l.annotation_handle = Some(reader.value().as_str().to_string()),
                _ => {}
            }
        }
        if let Some(v) = cur { raw_verts.push(v); }
        for (i, v) in raw_verts.into_iter().enumerate() {
            let (ocs, elev) = MathHelper::transform_wcs_to_ocs(v, l.common.normal);
            if i == 0 {
                l.elevation = elev;
            }
            l.vertexes.push(ocs);
        }
        Ok(l)
    }

    fn read_mline(reader: &mut dyn ICodeValueReader) -> Result<MLine> {
        let mut ml = MLine::new(Vec::new());
        let mut cur: Option<MLineVertex> = None;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut ml.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                2 => ml.style = reader.value().as_str().to_string(),
                40 => ml.scale = reader.value().as_f64(),
                70 => {
                    if let Some(j) = MLineJustification::from_i16(reader.value().as_i16()) {
                        ml.justification = j;
                    }
                }
                71 => ml.flags = MLineFlags::from_bits_truncate(reader.value().as_i16()),
                11 => {
                    if let Some(v) = cur.take() { ml.vertexes.push(v); }
                    cur = Some(MLineVertex::new(Vector2::new(reader.value().as_f64(), 0.0)));
                }
                21 => { if let Some(v) = &mut cur { v.position.y = reader.value().as_f64(); } }
                31 => ml.elevation = reader.value().as_f64(),
                12 => { if let Some(v) = &mut cur { v.direction.x = reader.value().as_f64(); } }
                22 => { if let Some(v) = &mut cur { v.direction.y = reader.value().as_f64(); } }
                13 => { if let Some(v) = &mut cur { v.miter.x = reader.value().as_f64(); } }
                23 => { if let Some(v) = &mut cur { v.miter.y = reader.value().as_f64(); } }
                _ => {}
            }
        }
        if let Some(v) = cur { ml.vertexes.push(v); }
        Ok(ml)
    }

    fn read_mesh(reader: &mut dyn ICodeValueReader) -> Result<Mesh> {
        let mut m = Mesh::new(Vec::new(), Vec::new());
        let mut cur_v: Option<Vector3> = None;
        let mut reading_faces = false;
        let mut face_remaining = 0usize;
        let mut cur_face = Vec::new();
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut m.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                72 => m.subdivision_level = reader.value().as_i16().max(0) as u8,
                10 => {
                    if let Some(v) = cur_v.take() { m.vertexes.push(v); }
                    cur_v = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                20 => { if let Some(v) = &mut cur_v { v.y = reader.value().as_f64(); } }
                30 => { if let Some(v) = &mut cur_v { v.z = reader.value().as_f64(); } }
                93 => { reading_faces = true; }
                90 if reading_faces => {
                    let val = reader.value().as_i32();
                    if face_remaining == 0 {
                        face_remaining = val.max(0) as usize;
                        cur_face = Vec::with_capacity(face_remaining);
                    } else {
                        cur_face.push(val);
                        face_remaining -= 1;
                        if face_remaining == 0 {
                            m.faces.push(std::mem::take(&mut cur_face));
                        }
                    }
                }
                94 => { reading_faces = false; }
                _ => {}
            }
        }
        if let Some(v) = cur_v { m.vertexes.push(v); }
        Ok(m)
    }

    fn read_viewport(reader: &mut dyn ICodeValueReader) -> Result<Viewport> {
        let mut vp = Viewport::new();
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut vp.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => vp.center.x = reader.value().as_f64(),
                20 => vp.center.y = reader.value().as_f64(),
                30 => vp.center.z = reader.value().as_f64(),
                40 => vp.width = reader.value().as_f64(),
                41 => vp.height = reader.value().as_f64(),
                43 => vp.front_clip_plane = reader.value().as_f64(),
                44 => vp.back_clip_plane = reader.value().as_f64(),
                50 => vp.snap_angle = reader.value().as_f64(),
                68 => vp.stacking = reader.value().as_i16(),
                69 => vp.id = reader.value().as_i16(),
                12 => vp.view_center.x = reader.value().as_f64(),
                22 => vp.view_center.y = reader.value().as_f64(),
                16 => vp.view_direction.x = reader.value().as_f64(),
                26 => vp.view_direction.y = reader.value().as_f64(),
                36 => vp.view_direction.z = reader.value().as_f64(),
                17 => vp.view_target.x = reader.value().as_f64(),
                27 => vp.view_target.y = reader.value().as_f64(),
                37 => vp.view_target.z = reader.value().as_f64(),
                42 => vp.lens_length = reader.value().as_f64(),
                45 => vp.view_height = reader.value().as_f64(),
                51 => vp.twist_angle = reader.value().as_f64(),
                90 => vp.status = ViewportStatusFlags::from_bits_truncate(reader.value().as_i32()),
                110 => vp.ucs_origin.x = reader.value().as_f64(),
                120 => vp.ucs_origin.y = reader.value().as_f64(),
                130 => vp.ucs_origin.z = reader.value().as_f64(),
                146 => vp.elevation = reader.value().as_f64(),
                331 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        vp.frozen_layers.push(h);
                    }
                }
                340 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.clipping_boundary = Some(h);
                    }
                }
                _ => {}
            }
        }
        Ok(vp)
    }

    fn read_tolerance(reader: &mut dyn ICodeValueReader) -> Result<Tolerance> {
        let mut t = Tolerance::new("", Vector3::ZERO);
        let mut x_dir = Vector3::ZERO;
        let mut has_dir = false;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                1 => t.raw_string = reader.value().as_str().to_string(),
                3 => t.style = reader.value().as_str().to_string(),
                10 => t.position.x = reader.value().as_f64(),
                20 => t.position.y = reader.value().as_f64(),
                30 => t.position.z = reader.value().as_f64(),
                11 => { x_dir.x = reader.value().as_f64(); has_dir = true; }
                21 => { x_dir.y = reader.value().as_f64(); has_dir = true; }
                31 => { x_dir.z = reader.value().as_f64(); has_dir = true; }
                _ => {}
            }
        }
        if has_dir && x_dir.modulus() > f64::EPSILON {
            let (dir_ocs, _) = MathHelper::transform_wcs_to_ocs(x_dir, t.common.normal);
            if dir_ocs.modulus() > f64::EPSILON {
                t.rotation =
                    MathHelper::normalize_angle(Vector2::angle(dir_ocs) * MathHelper::RAD_TO_DEG);
            }
        }
        Ok(t)
    }

    fn read_shape(reader: &mut dyn ICodeValueReader) -> Result<Shape> {
        let mut s = Shape::new("", "", Vector3::ZERO, 1.0);
        let mut ocs_pos = Vector3::ZERO;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                2 => s.name = reader.value().as_str().to_string(),
                10 => ocs_pos.x = reader.value().as_f64(),
                20 => ocs_pos.y = reader.value().as_f64(),
                30 => ocs_pos.z = reader.value().as_f64(),
                39 => s.thickness = reader.value().as_f64(),
                40 => s.size = reader.value().as_f64(),
                41 => s.width_factor = reader.value().as_f64(),
                50 => s.rotation = reader.value().as_f64(),
                51 => s.oblique_angle = reader.value().as_f64(),
                _ => {}
            }
        }
        s.position = MathHelper::transform_3d(
            ocs_pos,
            s.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        Ok(s)
    }

    fn read_image(reader: &mut dyn ICodeValueReader) -> Result<Image> {
        let mut img = Image::new("", Vector3::ZERO, 1.0, 1.0);
        let mut u = Vector3::UNIT_X;
        let mut v = Vector3::UNIT_Y;
        let mut img_w = 1.0;
        let mut img_h = 1.0;
        let mut btype = ClippingBoundaryType::Rectangular;
        let mut clip_verts = Vec::new();
        let mut cur_clip: Option<Vector2> = None;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut img.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => img.position.x = reader.value().as_f64(),
                20 => img.position.y = reader.value().as_f64(),
                30 => img.position.z = reader.value().as_f64(),
                11 => u.x = reader.value().as_f64(),
                21 => u.y = reader.value().as_f64(),
                31 => u.z = reader.value().as_f64(),
                12 => v.x = reader.value().as_f64(),
                22 => v.y = reader.value().as_f64(),
                32 => v.z = reader.value().as_f64(),
                13 => img_w = reader.value().as_f64().abs().max(1e-9),
                23 => img_h = reader.value().as_f64().abs().max(1e-9),
                340 => img.definition_handle = Some(reader.value().as_str().to_string()),
                70 => img.display_options = ImageDisplayFlags::from_bits_truncate(reader.value().as_i16()),
                71 => {
                    btype = if reader.value().as_i16() == 2 {
                        ClippingBoundaryType::Polygonal
                    } else {
                        ClippingBoundaryType::Rectangular
                    };
                }
                14 => {
                    if let Some(p) = cur_clip.take() { clip_verts.push(p); }
                    cur_clip = Some(Vector2::new(reader.value().as_f64(), 0.0));
                }
                24 => { if let Some(p) = &mut cur_clip { p.y = reader.value().as_f64(); } }
                280 => img.clipping = reader.value().as_i16() != 0,
                281 => img.brightness = reader.value().as_i16(),
                282 => img.contrast = reader.value().as_i16(),
                283 => img.fade = reader.value().as_i16(),
                _ => {}
            }
        }
        if let Some(p) = cur_clip { clip_verts.push(p); }
        let u_len = u.modulus();
        let v_len = v.modulus();
        if u_len > 1e-12 {
            img.width = u_len * img_w;
        }
        if v_len > 1e-12 {
            img.height = v_len * img_h;
        }
        if let Some(n) = Vector3::normalize_finite_direction(Vector3::cross_product(u, v)) {
            img.common.normal = n;
            let (u_ocs, _) = MathHelper::transform_wcs_to_ocs(u, n);
            if u_ocs.modulus() > 1e-12 {
                img.rotation =
                    MathHelper::normalize_angle(Vector2::angle(u_ocs) * MathHelper::RAD_TO_DEG);
            }
        }
        if !clip_verts.is_empty() {
            let converted: Vec<Vector2> = clip_verts
                .into_iter()
                .map(|p| Vector2::new(p.x + 0.5, img_h - 0.5 - p.y))
                .collect();
            img.clipping_boundary = Some(ClippingBoundary {
                boundary_type: btype,
                vertexes: converted,
            });
        }
        Ok(img)
    }

    fn read_wipeout(reader: &mut dyn ICodeValueReader) -> Result<Wipeout> {
        let mut w = Wipeout::new(ClippingBoundary::rectangular(Vector2::ZERO, Vector2::new(1.0, 1.0)));
        let mut position = Vector3::ZERO;
        let mut u = Vector3::UNIT_X;
        let mut v = Vector3::UNIT_Y;
        let mut image_height = 1.0;
        let mut has_uv = false;
        let mut verts = Vec::new();
        let mut cur: Option<Vector2> = None;
        let mut btype = ClippingBoundaryType::Rectangular;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut w.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                10 => position.x = reader.value().as_f64(),
                20 => position.y = reader.value().as_f64(),
                30 => position.z = reader.value().as_f64(),
                11 => { u.x = reader.value().as_f64(); has_uv = true; }
                21 => { u.y = reader.value().as_f64(); has_uv = true; }
                31 => { u.z = reader.value().as_f64(); has_uv = true; }
                12 => { v.x = reader.value().as_f64(); has_uv = true; }
                22 => { v.y = reader.value().as_f64(); has_uv = true; }
                32 => { v.z = reader.value().as_f64(); has_uv = true; }
                23 => image_height = reader.value().as_f64(),
                71 => {
                    btype = if reader.value().as_i16() == 2 {
                        ClippingBoundaryType::Polygonal
                    } else {
                        ClippingBoundaryType::Rectangular
                    };
                }
                14 => {
                    if let Some(p) = cur.take() { verts.push(p); }
                    cur = Some(Vector2::new(reader.value().as_f64(), 0.0));
                }
                24 => { if let Some(p) = &mut cur { p.y = reader.value().as_f64(); } }
                _ => {}
            }
        }
        if let Some(p) = cur { verts.push(p); }
        if btype == ClippingBoundaryType::Polygonal
            && verts.len() > 1
            && (verts[0].x - verts[verts.len() - 1].x).abs() <= 1e-12
            && (verts[0].y - verts[verts.len() - 1].y).abs() <= 1e-12
        {
            verts.pop();
        }
        if !verts.is_empty() {
            if has_uv && image_height.is_finite() && image_height > 0.0 {
                let pixel_verts: Vec<Vector2> = verts
                    .into_iter()
                    .map(|p| Vector2::new(p.x + 0.5, image_height - 0.5 - p.y))
                    .collect();
                let cb = if btype == ClippingBoundaryType::Rectangular && pixel_verts.len() >= 2 {
                    ClippingBoundary::rectangular(pixel_verts[0], pixel_verts[1])
                } else {
                    ClippingBoundary {
                        boundary_type: btype,
                        vertexes: pixel_verts,
                    }
                };
                w.clipping_boundary = cb;
                w.transform_by(
                    crate::matrix3::Matrix3::new(
                        u.x, v.x, 0.0,
                        u.y, v.y, 0.0,
                        u.z, v.z, 0.0,
                    ),
                    position,
                );
            } else {
                w.clipping_boundary = ClippingBoundary {
                    boundary_type: btype,
                    vertexes: verts,
                };
            }
        }
        Ok(w)
    }

    fn read_underlay(reader: &mut dyn ICodeValueReader, code: &str) -> Result<Underlay> {
        let utype = match code {
            DxfObjectCode::UNDERLAY_DGN => UnderlayType::DGN,
            DxfObjectCode::UNDERLAY_DWF => UnderlayType::DWF,
            _ => UnderlayType::PDF,
        };
        let mut u = Underlay::new(utype, "");
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut u.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                340 => u.definition_handle = Some(reader.value().as_str().to_string()),
                10 => u.position.x = reader.value().as_f64(),
                20 => u.position.y = reader.value().as_f64(),
                30 => u.position.z = reader.value().as_f64(),
                41 => u.scale.x = reader.value().as_f64(),
                42 => u.scale.y = reader.value().as_f64(),
                50 => u.rotation = reader.value().as_f64(),
                280 => u.display_options = UnderlayDisplayFlags::from_bits_truncate(reader.value().as_i16()),
                281 => u.contrast = reader.value().as_i16(),
                282 => u.fade = reader.value().as_i16(),
                _ => {}
            }
        }
        Ok(u)
    }

    fn read_acis_entity(reader: &mut dyn ICodeValueReader, code: &str) -> Result<EntityObject> {
        let mut common = EntityCommon::new(
            match code {
                DxfObjectCode::BODY => EntityType::Body,
                DxfObjectCode::REGION => EntityType::Region,
                _ => EntityType::Solid3D,
            },
            match code {
                DxfObjectCode::BODY => DxfObjectCode::BODY,
                DxfObjectCode::REGION => DxfObjectCode::REGION,
                _ => DxfObjectCode::SOLID_3D,
            },
        );
        let mut acis = AcisEntityData::new();
        let mut chunks = Vec::new();
        let mut history_handle = None;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                70 => acis.modeler_format_version = reader.value().as_i16(),
                1 | 3 => {
                    if let Ok(chunk) = AcisSatChunk::new(reader.code(), reader.value().as_str()) {
                        chunks.push(chunk);
                    }
                }
                350 => history_handle = Some(reader.value().as_str().to_string()),
                _ => {}
            }
        }
        if !chunks.is_empty() {
            let _ = acis.set_encoded_sat_chunks(chunks);
        }
        Ok(match code {
            DxfObjectCode::BODY => Body { common, acis }.into(),
            DxfObjectCode::REGION => Region { common, acis }.into(),
            _ => Solid3D {
                common,
                acis,
                history_handle,
            }
            .into(),
        })
    }

    fn read_stored_table(reader: &mut dyn ICodeValueReader) -> Result<StoredTable> {
        let mut t = StoredTable::new(0, 0);
        let mut cell_texts = Vec::new();
        let mut row_heights = Vec::new();
        let mut col_widths = Vec::new();
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                2 => t.block_name = reader.value().as_str().to_string(),
                10 => t.insertion_point.x = reader.value().as_f64(),
                20 => t.insertion_point.y = reader.value().as_f64(),
                30 => t.insertion_point.z = reader.value().as_f64(),
                11 => t.horizontal_direction.x = reader.value().as_f64(),
                21 => t.horizontal_direction.y = reader.value().as_f64(),
                31 => t.horizontal_direction.z = reader.value().as_f64(),
                91 => t.row_count = reader.value().as_i32().max(0) as usize,
                92 => t.column_count = reader.value().as_i32().max(0) as usize,
                141 => row_heights.push(reader.value().as_f64()),
                142 => col_widths.push(reader.value().as_f64()),
                1 => cell_texts.push(reader.value().as_str().to_string()),
                _ => {}
            }
        }
        if !row_heights.is_empty() { t.row_heights = row_heights; }
        if !col_widths.is_empty() { t.column_widths = col_widths; }
        let total = t.row_count * t.column_count;
        t.cells.clear();
        for idx in 0..total {
            let r = idx / t.column_count.max(1);
            let c = idx % t.column_count.max(1);
            let txt = cell_texts.get(idx).cloned().unwrap_or_default();
            t.cells.push(StoredTableCell::text(r, c, txt));
        }
        Ok(t)
    }

    fn read_multileader(reader: &mut dyn ICodeValueReader) -> Result<MultiLeader> {
        let mut ml = MultiLeader::with_mtext("", Vector3::ZERO, Vec::new());
        ml.leaders.clear();
        let mut in_leader = false;
        let mut in_leader_line = false;
        let mut cur_node: Option<MLeaderLeaderNode> = None;
        let mut cur_line: Option<MLeaderLeaderLine> = None;
        let mut cur_pt: Option<Vector3> = None;

        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut ml.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                302 => {
                    if reader.value().as_str().eq_ignore_ascii_case("LEADER{") {
                        in_leader = true;
                        cur_node = Some(MLeaderLeaderNode::default());
                    }
                }
                303 => {
                    if in_leader {
                        if let Some(n) = cur_node.take() { ml.leaders.push(n); }
                        in_leader = false;
                    }
                }
                304 => {
                    if reader.value().as_str().eq_ignore_ascii_case("LEADER_LINE{") {
                        in_leader_line = true;
                        cur_line = Some(MLeaderLeaderLine { points: Vec::new(), index: 0 });
                    } else if !in_leader_line {
                        ml.text = reader.value().as_str().to_string();
                    }
                }
                305 => {
                    if in_leader_line {
                        if let Some(pt) = cur_pt.take() {
                            if let Some(l) = &mut cur_line { l.points.push(pt); }
                        }
                        if let Some(l) = cur_line.take() {
                            if let Some(n) = &mut cur_node { n.leader_lines.push(l); }
                        }
                        in_leader_line = false;
                    }
                }
                340 => ml.style_handle = Some(reader.value().as_str().to_string()),
                172 => {
                    if let Some(ct) = MLeaderContentType::from_i16(reader.value().as_i16()) {
                        ml.content_type = ct;
                    }
                }
                40 => {
                    if in_leader {
                        if let Some(n) = &mut cur_node { n.dogleg_length = reader.value().as_f64(); }
                    } else {
                        ml.content_scale = reader.value().as_f64();
                    }
                }
                41 => ml.text_height = reader.value().as_f64(),
                42 => {
                    if !in_leader { ml.arrowhead_size = reader.value().as_f64(); }
                }
                10 => {
                    if in_leader_line {
                        if let Some(pt) = cur_pt.take() {
                            if let Some(l) = &mut cur_line { l.points.push(pt); }
                        }
                        cur_pt = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.x = reader.value().as_f64(); }
                    } else {
                        ml.content_base_point.x = reader.value().as_f64();
                    }
                }
                20 => {
                    if in_leader_line {
                        if let Some(pt) = &mut cur_pt { pt.y = reader.value().as_f64(); }
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.y = reader.value().as_f64(); }
                    } else {
                        ml.content_base_point.y = reader.value().as_f64();
                    }
                }
                30 => {
                    if in_leader_line {
                        if let Some(pt) = &mut cur_pt { pt.z = reader.value().as_f64(); }
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.z = reader.value().as_f64(); }
                    } else {
                        ml.content_base_point.z = reader.value().as_f64();
                    }
                }
                12 => ml.text_location.x = reader.value().as_f64(),
                22 => ml.text_location.y = reader.value().as_f64(),
                32 => ml.text_location.z = reader.value().as_f64(),
                _ => {}
            }
        }
        Ok(ml)
    }

    fn read_light(reader: &mut dyn ICodeValueReader) -> Result<Light> {
        let mut l = Light::new("", LightType::Point, Vector3::ZERO);
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                1 => l.name = reader.value().as_str().to_string(),
                70 => {
                    if let Some(lt) = LightType::from_i16(reader.value().as_i16()) {
                        l.light_type = lt;
                    }
                }
                290 => l.status = reader.value().as_bool(),
                291 => l.plot_glyph = reader.value().as_bool(),
                40 => l.intensity = reader.value().as_f64(),
                10 => l.position.x = reader.value().as_f64(),
                20 => l.position.y = reader.value().as_f64(),
                30 => l.position.z = reader.value().as_f64(),
                11 => l.target.x = reader.value().as_f64(),
                21 => l.target.y = reader.value().as_f64(),
                31 => l.target.z = reader.value().as_f64(),
                72 => l.attenuation_type = reader.value().as_i16(),
                292 => l.use_attenuation_limits = reader.value().as_bool(),
                41 => l.attenuation_start_limit = reader.value().as_f64(),
                42 => l.attenuation_end_limit = reader.value().as_f64(),
                50 => l.hotspot_angle = reader.value().as_f64(),
                51 => l.falloff_angle = reader.value().as_f64(),
                293 => l.cast_shadows = reader.value().as_bool(),
                _ => {}
            }
        }
        Ok(l)
    }

    fn read_ole2_frame(reader: &mut dyn ICodeValueReader) -> Result<Ole2Frame> {
        let mut f = Ole2Frame::new(Vector3::ZERO, Vector3::ZERO, Vec::new());
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut f.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                70 => f.ole_version = reader.value().as_i16(),
                3 => f.ole_client_type = reader.value().as_str().to_string(),
                10 => f.upper_left_corner.x = reader.value().as_f64(),
                20 => f.upper_left_corner.y = reader.value().as_f64(),
                30 => f.upper_left_corner.z = reader.value().as_f64(),
                11 => f.lower_right_corner.x = reader.value().as_f64(),
                21 => f.lower_right_corner.y = reader.value().as_f64(),
                31 => f.lower_right_corner.z = reader.value().as_f64(),
                71 => f.ole_object_type = reader.value().as_i16(),
                72 => f.tile_mode = reader.value().as_i16(),
                310 => {
                    let b = reader.value().as_bytes();
                    if !b.is_empty() {
                        f.binary_data.extend_from_slice(b);
                    } else if let Some(dec) = decode_hex(reader.value().as_str()) {
                        f.binary_data.extend_from_slice(&dec);
                    }
                }
                _ => {}
            }
        }
        Ok(f)
    }

    fn read_ole_frame(reader: &mut dyn ICodeValueReader) -> Result<OleFrame> {
        let mut f = OleFrame::new(Vec::new());
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut f.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                70 => f.ole_version = reader.value().as_i16(),
                310 => {
                    let b = reader.value().as_bytes();
                    if !b.is_empty() {
                        f.binary_data.extend_from_slice(b);
                    } else if let Some(dec) = decode_hex(reader.value().as_str()) {
                        f.binary_data.extend_from_slice(&dec);
                    }
                }
                _ => {}
            }
        }
        Ok(f)
    }

    fn read_section_entity(reader: &mut dyn ICodeValueReader) -> Result<Section> {
        let mut s = Section::new("", Vec::new());
        let mut cur_v: Option<Vector3> = None;
        while reader.next()? {
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.code() == 0 { break; } continue; }
            match reader.code() {
                90 => s.state = reader.value().as_i32(),
                91 => s.flags = reader.value().as_i32(),
                1 => s.name = reader.value().as_str().to_string(),
                10 => s.vertical_direction.x = reader.value().as_f64(),
                20 => s.vertical_direction.y = reader.value().as_f64(),
                30 => s.vertical_direction.z = reader.value().as_f64(),
                40 => s.top_height = reader.value().as_f64(),
                41 => s.bottom_height = reader.value().as_f64(),
                70 => s.indicator_transparency = reader.value().as_i16(),
                63 => s.indicator_color = AciColor::from_cad_index(reader.value().as_i16()),
                11 => {
                    if let Some(v) = cur_v.take() { s.vertices.push(v); }
                    cur_v = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                21 => { if let Some(v) = &mut cur_v { v.y = reader.value().as_f64(); } }
                31 => { if let Some(v) = &mut cur_v { v.z = reader.value().as_f64(); } }
                _ => {}
            }
        }
        if let Some(v) = cur_v { s.vertices.push(v); }
        Ok(s)
    }

    fn read_opaque(reader: &mut dyn ICodeValueReader, entity_name: &str) -> Result<DxfOpaqueEntity> {
        let mut tags = Vec::new();
        let mut common = EntityCommon::new(EntityType::Opaque, "");
        common.object.code_name = entity_name.to_string();
        while reader.next()? {
            if reader.code() == 0 { break; }
            let c = reader.code();
            let v = reader.value().to_string_value();
            if c == 5 { common.object.handle = Some(v.clone()); }
            if c == 8 { common.layer = v.clone(); }
            tags.push(DxfTag::new(c, v));
        }
        let mut o = DxfOpaqueEntity::new(entity_name, tags);
        o.common = common;
        Ok(o)
    }
}
