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
        let (ver, is_bin, _, _) = Self::probe_stream(stream)?;
        Ok((ver, is_bin))
    }

    pub(crate) fn probe_stream<R: Read + Seek>(
        mut stream: R,
    ) -> Result<(DxfVersion, bool, bool, Option<String>)> {
        let start_pos = stream.stream_position()?;
        let mut sentinel = [0u8; 22];
        let is_binary = match stream.read_exact(&mut sentinel) {
            Ok(()) => &sentinel == BINARY_DXF_SENTINEL,
            Err(_) => false,
        };
        stream.seek(SeekFrom::Start(start_pos))?;

        let legacy_group_codes = if is_binary {
            BinaryCodeValueReader::<BufReader<&mut R>>::detect_legacy_group_codes(&mut stream)?
        } else {
            false
        };

        let probe_res = {
            let buf = BufReader::new(&mut stream);
            if is_binary {
                match BinaryCodeValueReader::new(buf, WINDOWS_1252, legacy_group_codes) {
                    Ok(mut reader) => {
                        reader.set_skip_comments(true);
                        reader.set_lenient(true);
                        Self::scan_header_probe(&mut reader)
                    }
                    Err(_) => Ok((DxfVersion::Unknown, None)),
                }
            } else {
                let mut reader = TextCodeValueReader::new(buf, WINDOWS_1252);
                reader.set_skip_comments(true);
                reader.set_lenient(true);
                Self::scan_header_probe(&mut reader)
            }
        };

        stream.seek(SeekFrom::Start(start_pos))?;
        match probe_res {
            Ok((version, cp)) => Ok((version, is_binary, legacy_group_codes, cp)),
            Err(_) => Ok((DxfVersion::Unknown, is_binary, legacy_group_codes, None)),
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
        let (version, is_binary, legacy_group_codes, code_page) = Self::probe_stream(&mut stream)?;
        if version == DxfVersion::AutoCad12 {
            return crate::io::DxfR12Codec::read(stream);
        }
        let use_utf8 = version.uses_utf8();
        let encoding: &'static Encoding = if use_utf8 {
            UTF_8
        } else if let Some(ref cp) = code_page {
            crate::io::resolve_dxf_encoding(cp)
        } else {
            WINDOWS_1252
        };
        let effective_cp = if use_utf8 { None } else { code_page };

        let buf = BufReader::with_capacity(64 * 1024, stream);
        if is_binary {
            let mut reader = BinaryCodeValueReader::new(buf, encoding, legacy_group_codes)?;
            reader.set_code_page(effective_cp);
            reader.set_lenient(true);
            reader.set_decode_escapes(true);
            Self::read_document(&mut reader)
        } else {
            let mut reader = TextCodeValueReader::new(buf, encoding);
            reader.set_code_page(effective_cp);
            reader.set_lenient(true);
            reader.set_decode_escapes(true);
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
                            DxfObjectCode::ACDS_DATA_SECTION => {
                                Self::read_acds_data(reader, &mut doc)?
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

        Self::resolve_loaded_references(&mut doc);
        Self::enforce_monotonic_num_handles(&mut doc);

        Ok(doc)
    }

    fn enforce_monotonic_num_handles(doc: &mut DxfDocument) {
        fn observe(max_h: &mut u64, h: Option<&str>) {
            if let Some(s) = h {
                if let Ok(v) = u64::from_str_radix(s.trim(), 16) {
                    if v > *max_h {
                        *max_h = v;
                    }
                }
            }
        }
        fn observe_obj(max_h: &mut u64, obj: &crate::dxf_object::DxfObject) {
            observe(max_h, obj.handle.as_deref());
            observe(max_h, obj.extension_dictionary_handle.as_deref());
            for r in &obj.persistent_reactors {
                observe(max_h, Some(r));
            }
        }
        fn observe_entity(max_h: &mut u64, e: &EntityObject) {
            observe_obj(max_h, &e.common().object);
            match e {
                EntityObject::Insert(ins) => {
                    for a in &ins.attributes {
                        observe_obj(max_h, &a.object);
                    }
                    observe(max_h, ins.attribute_sequence_end_handle.as_deref());
                }
                EntityObject::Polyline2D(pl) => {
                    observe(max_h, pl.end_sequence_handle.as_deref());
                }
                EntityObject::Polyline3D(pl) => {
                    observe(max_h, pl.end_sequence_handle.as_deref());
                }
                EntityObject::PolyfaceMesh(pf) => {
                    observe(max_h, pf.end_sequence_handle.as_deref());
                }
                EntityObject::PolygonMesh(pm) => {
                    observe(max_h, pm.end_sequence_handle.as_deref());
                }
                EntityObject::Image(img) => {
                    observe(max_h, img.reactor_handle.as_deref());
                }
                EntityObject::Opaque(op) => {
                    for tag in &op.raw_tags {
                        if tag.code == 5 {
                            observe(max_h, Some(&tag.value));
                        }
                    }
                }
                _ => {}
            }
        }

        let mut max_h: u64 = 0;
        observe(&mut max_h, Some(&doc.drawing_variables.handle_seed));
        observe_obj(&mut max_h, &doc.layer_table_object);
        macro_rules! scan_table {
            ($table:expr) => {
                for item in $table.iter() {
                    observe_obj(&mut max_h, &item.table_data().object);
                }
            };
        }
        scan_table!(doc.application_registries);
        scan_table!(doc.vports);
        scan_table!(doc.linetypes);
        scan_table!(doc.layers);
        scan_table!(doc.text_styles);
        scan_table!(doc.shape_styles);
        scan_table!(doc.views);
        scan_table!(doc.ucss);
        scan_table!(doc.dimension_styles);
        scan_table!(doc.mline_styles);
        scan_table!(doc.mleader_styles);
        scan_table!(doc.table_styles);
        scan_table!(doc.groups);
        scan_table!(doc.layouts);
        scan_table!(doc.layer_states);
        scan_table!(doc.image_definitions);
        scan_table!(doc.underlay_dgn_definitions);
        scan_table!(doc.underlay_dwf_definitions);
        scan_table!(doc.underlay_pdf_definitions);
        for blk in doc.blocks.iter() {
            observe_obj(&mut max_h, &blk.record.object);
            observe_obj(&mut max_h, &blk.table.object);
            observe_obj(&mut max_h, &blk.end.object);
            for ad in blk.attribute_definitions.values() {
                observe_obj(&mut max_h, &ad.object);
            }
            for e in &blk.entities {
                observe_entity(&mut max_h, e);
            }
        }
        for e in doc.entities.all() {
            observe_entity(&mut max_h, e);
        }
        observe_obj(&mut max_h, &doc.raster_variables.object);
        if let Some(ref wv) = doc.wipeout_variables {
            observe_obj(&mut max_h, &wv.object);
        }
        if let Some(ref geo) = doc.geo_data {
            observe_obj(&mut max_h, &geo.object);
        }
        if let Some(ref sun) = doc.sun {
            observe_obj(&mut max_h, &sun.object);
        }
        for ss in &doc.sun_studies {
            observe_obj(&mut max_h, &ss.object);
        }
        observe(&mut max_h, Some(doc.object_database.root_handle()));
        for entry in &doc.object_database.root().entries {
            observe(&mut max_h, Some(&entry.target_handle));
        }
        for rec in doc.object_database.items() {
            observe(&mut max_h, Some(&rec.handle));
            observe(&mut max_h, rec.extension_dictionary.as_deref());
            observe_obj(&mut max_h, rec.payload.dxf_object());
            match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    for entry in &d.entries {
                        observe(&mut max_h, Some(&entry.target_handle));
                    }
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(d) => {
                    observe(&mut max_h, d.default_entry_handle.as_deref());
                    for entry in &d.dictionary.entries {
                        observe(&mut max_h, Some(&entry.target_handle));
                    }
                }
                _ => {}
            }
        }
        let next_free = max_h.saturating_add(1);
        if next_free > doc.num_handles {
            doc.num_handles = next_free;
        }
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

    fn read_acds_data(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        while reader.next()? {
            if reader.code() == 0
                && reader
                    .value()
                    .as_str()
                    .eq_ignore_ascii_case(DxfObjectCode::END_SECTION)
            {
                return Ok(());
            }
            doc.acds_data_tags
                .push(IoDxfTag::new(reader.code(), reader.value().clone()));
        }
        Ok(())
    }

    fn decode_ac_cm_entity_color(raw: i32) -> AciColor {
        let u = raw as u32;
        let method = (u >> 24) as u8;
        match method {
            0xC0 => AciColor::BY_LAYER,
            0xC1 => AciColor::BY_BLOCK,
            0xC2 => AciColor::from_true_color((u & 0x00FF_FFFF) as i32),
            0xC3 => AciColor::from_cad_index((u & 0xFF) as i16),
            _ => AciColor::from_cad_index((raw & 0xFF) as i16),
        }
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
                if reader.code() == 0 || reader.code() == 9 {
                    continue;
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
                            Some(crate::io::dxf_group_code::DxfTagValueType::Int64) => {
                                HeaderVariableValue::Int64(reader.value().as_i64())
                            }
                            Some(crate::io::dxf_group_code::DxfTagValueType::Boolean) => {
                                HeaderVariableValue::Bool(reader.value().as_bool())
                            }
                            _ => match reader.value() {
                                crate::io::CodeValue::Double(d) => HeaderVariableValue::Float(*d),
                                crate::io::CodeValue::Int16(n) => HeaderVariableValue::Int16(*n),
                                crate::io::CodeValue::Int32(n) => HeaderVariableValue::Int32(*n),
                                crate::io::CodeValue::Int64(n) => HeaderVariableValue::Int64(*n),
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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::APP_ID);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(mut app) = ApplicationRegistry::new(&name) {
                            app.table.object = obj;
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
        // Capture LAYER TABLE header metadata (5, 330, 102 {ACAD_XDICTIONARY}, XData)
        // before the first 0 LAYER / 0 ENDTAB record.
        while !reader.is_eof() && reader.code() != 0 {
            match reader.code() {
                5 => {
                    doc.layer_table_object.handle = Some(reader.value().as_str().to_string());
                }
                330 => {
                    doc.layer_table_object.owner_handle =
                        Some(reader.value().as_str().to_string());
                }
                102 => {
                    if Self::read_application_group(reader, &mut doc.layer_table_object, None)? {
                        break;
                    }
                }
                1001 => {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        doc.layer_table_object.add_xdata(xd);
                    }
                    if reader.code() == 0 {
                        break;
                    }
                    continue;
                }
                _ => {}
            }
            if !reader.next()? {
                return Ok(());
            }
        }
        while !reader.is_eof() {
            if reader.code() == 0 {
                let s = reader.value().as_str().to_ascii_uppercase();
                if s == DxfObjectCode::END_TABLE {
                    return Ok(());
                }
                if s == DxfObjectCode::LAYER {
                    let mut name = String::new();
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::LAYER);
                    let mut color = AciColor::DEFAULT;
                    let mut color_name = String::new();
                    let mut is_visible = true;
                    let mut is_frozen = false;
                    let mut is_frozen_in_new_viewports = false;
                    let mut is_locked = false;
                    let mut plot = true;
                    let mut linetype = Linetype::CONTINUOUS_NAME.to_string();
                    let mut lineweight = Lineweight::Default;
                    let mut transparency = Transparency::from_cad_index(0);
                    let mut description = String::new();
                    let mut plot_style_handle = None;
                    let mut material_handle = None;

                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            6 => linetype = reader.value().as_str().to_string(),
                            62 => {
                                let idx = reader.value().as_i16();
                                is_visible = idx >= 0;
                                if !color.use_true_color {
                                    color = AciColor::from_cad_index(idx.abs());
                                }
                            }
                            420 => color = AciColor::from_true_color(reader.value().as_i32()),
                            430 => color_name = reader.value().as_str().to_string(),
                            70 => {
                                let flags = LayerFlags::from_bits_truncate(reader.value().as_i16());
                                is_frozen = flags.contains(LayerFlags::FROZEN);
                                is_frozen_in_new_viewports =
                                    flags.contains(LayerFlags::FROZEN_IN_NEW_VIEWPORTS);
                                is_locked = flags.contains(LayerFlags::LOCKED);
                            }
                            290 => plot = reader.value().as_bool(),
                            347 => material_handle = Some(reader.value().as_str().to_string()),
                            370 => {
                                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                    lineweight = lw;
                                }
                            }
                            390 => plot_style_handle = Some(reader.value().as_str().to_string()),
                            440 => {
                                transparency =
                                    Transparency::from_dxf_alpha_value(reader.value().as_i32());
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    if xd.application_registry.eq_ignore_ascii_case("AcCmTransparency") {
                                        for rec in &xd.x_data_record {
                                            if rec.code == crate::x_data_code::XDataCode::Int32 {
                                                if let crate::x_data_record::XDataValue::Int32(alpha) = rec.value {
                                                    transparency =
                                                        Transparency::from_dxf_alpha_value(alpha);
                                                }
                                            }
                                        }
                                    } else if xd
                                        .application_registry
                                        .eq_ignore_ascii_case("AcAecLayerStandard")
                                    {
                                        let strings: Vec<&str> = xd
                                            .x_data_record
                                            .iter()
                                            .filter_map(|r| match &r.value {
                                                XDataValue::String(s) if r.code == XDataCode::String => {
                                                    Some(s.as_str())
                                                }
                                                _ => None,
                                            })
                                            .collect();
                                        if strings.len() >= 2 {
                                            description = strings[1].to_string();
                                        } else if let Some(&s) = strings.first() {
                                            description = s.to_string();
                                        }
                                    } else {
                                        obj.add_xdata(xd);
                                    }
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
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
                        layer.table.object = obj;
                        layer.color = color;
                        layer.color_name = color_name;
                        layer.is_visible = is_visible;
                        layer.is_frozen = is_frozen;
                        layer.is_frozen_in_new_viewports = is_frozen_in_new_viewports;
                        layer.is_locked = is_locked;
                        layer.plot = plot;
                        layer.linetype = linetype;
                        layer.lineweight = lineweight;
                        layer.transparency = transparency;
                        layer.description = description;
                        layer.plot_style_handle = plot_style_handle;
                        layer.material_handle = material_handle;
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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::LINETYPE);
                    let mut description = String::new();
                    let mut segments: Vec<LinetypeSegment> = Vec::new();

                    struct PendingSeg {
                        length: f64,
                        element_type: i16,
                        shape_number: i16,
                        style_handle: String,
                        scale: f64,
                        rotation: f64,
                        offset: Vector2,
                        text: String,
                    }
                    let flush_seg = |pending: Option<PendingSeg>, out: &mut Vec<LinetypeSegment>| {
                        if let Some(p) = pending {
                            let rot_type = if (p.element_type & 8) != 0 {
                                LinetypeSegmentRotationType::Upright
                            } else if (p.element_type & 1) != 0 {
                                LinetypeSegmentRotationType::Absolute
                            } else {
                                LinetypeSegmentRotationType::Relative
                            };
                            if (p.element_type & 2) != 0 {
                                out.push(LinetypeSegment::Text {
                                    length: p.length,
                                    text: p.text,
                                    style: p.style_handle,
                                    offset: p.offset,
                                    rotation_type: rot_type,
                                    rotation: p.rotation,
                                    scale: p.scale,
                                });
                            } else if (p.element_type & 4) != 0 {
                                out.push(LinetypeSegment::Shape {
                                    length: p.length,
                                    name: p.text,
                                    shape_number: p.shape_number,
                                    style: p.style_handle,
                                    offset: p.offset,
                                    rotation_type: rot_type,
                                    rotation: p.rotation,
                                    scale: p.scale,
                                });
                            } else {
                                out.push(LinetypeSegment::Simple { length: p.length });
                            }
                        }
                    };

                    let mut cur: Option<PendingSeg> = None;
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            3 => description = reader.value().as_str().to_string(),
                            49 => {
                                flush_seg(cur.take(), &mut segments);
                                cur = Some(PendingSeg {
                                    length: reader.value().as_f64(),
                                    element_type: 0,
                                    shape_number: 0,
                                    style_handle: String::new(),
                                    scale: 1.0,
                                    rotation: 0.0,
                                    offset: Vector2::ZERO,
                                    text: String::new(),
                                });
                            }
                            74 => {
                                if let Some(seg) = &mut cur {
                                    seg.element_type = reader.value().as_i16();
                                }
                            }
                            75 => {
                                if let Some(seg) = &mut cur {
                                    seg.shape_number = reader.value().as_i16();
                                }
                            }
                            340 => {
                                if let Some(seg) = &mut cur {
                                    seg.style_handle = reader.value().as_str().to_string();
                                }
                            }
                            46 => {
                                if let Some(seg) = &mut cur {
                                    seg.scale = reader.value().as_f64();
                                }
                            }
                            50 => {
                                if let Some(seg) = &mut cur {
                                    seg.rotation = reader.value().as_f64();
                                }
                            }
                            44 => {
                                if let Some(seg) = &mut cur {
                                    seg.offset.x = reader.value().as_f64();
                                }
                            }
                            45 => {
                                if let Some(seg) = &mut cur {
                                    seg.offset.y = reader.value().as_f64();
                                }
                            }
                            9 => {
                                if let Some(seg) = &mut cur {
                                    seg.text = reader.value().as_str().to_string();
                                }
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    flush_seg(cur.take(), &mut segments);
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
                            lt.table.object = obj;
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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::TEXT_STYLE);
                    let mut flags = TextStyleFlags::NONE;
                    let mut height = 0.0;
                    let mut last_height = 0.2;
                    let mut width_factor = 1.0;
                    let mut oblique_angle = 0.0;
                    let mut gen_flags = 0i16;
                    let mut font_file = TextStyle::DEFAULT_FONT.to_string();
                    let mut big_font = String::new();
                    let mut font_family_name = String::new();
                    let mut font_style = FontStyle::REGULAR;

                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            70 => flags = TextStyleFlags::from_bits_truncate(reader.value().as_i16()),
                            40 => height = reader.value().as_f64(),
                            41 => width_factor = reader.value().as_f64(),
                            42 => last_height = reader.value().as_f64(),
                            50 => oblique_angle = reader.value().as_f64(),
                            71 => gen_flags = reader.value().as_i16(),
                            3 => font_file = reader.value().as_str().to_string(),
                            4 => big_font = reader.value().as_str().to_string(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let mut xd = Self::read_xdata(reader)?;
                                    if xd.application_registry.eq_ignore_ascii_case("ACAD") {
                                        let mut remaining =
                                            Vec::with_capacity(xd.x_data_record.len());
                                        let mut consumed_family = false;
                                        let mut consumed_bits = false;
                                        for rec in xd.x_data_record {
                                            match (&rec.code, &rec.value) {
                                                (XDataCode::String, XDataValue::String(s))
                                                    if !consumed_family =>
                                                {
                                                    if font_family_name.is_empty() && !s.is_empty()
                                                    {
                                                        font_family_name = s.clone();
                                                    }
                                                    consumed_family = true;
                                                }
                                                (XDataCode::Int32, XDataValue::Int32(v))
                                                    if !consumed_bits =>
                                                {
                                                    let mut fs = FontStyle::REGULAR;
                                                    if (*v & 0x0100_0000) != 0 {
                                                        fs |= FontStyle::ITALIC;
                                                    }
                                                    if (*v & 0x0200_0000) != 0 {
                                                        fs |= FontStyle::BOLD;
                                                    }
                                                    font_style = fs;
                                                    consumed_bits = true;
                                                }
                                                _ => remaining.push(rec),
                                            }
                                        }
                                        xd.x_data_record = remaining;
                                        if !xd.x_data_record.is_empty() {
                                            obj.add_xdata(xd);
                                        }
                                    } else {
                                        obj.add_xdata(xd);
                                    }
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }

                    if flags.contains(TextStyleFlags::SHAPE) {
                        let is_unnamed = name.trim().is_empty();
                        let style_key = if is_unnamed {
                            let stem = std::path::Path::new(&font_file)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .trim();
                            if !stem.is_empty() && !doc.shape_styles.contains(stem) {
                                stem.to_string()
                            } else if let Some(h) = obj.handle.as_deref() {
                                format!("__SHAPE_{h}")
                            } else if !stem.is_empty() {
                                format!("{stem}_{}", doc.shape_styles.len())
                            } else {
                                format!("__SHAPE_{}", doc.shape_styles.len())
                            }
                        } else {
                            name.clone()
                        };
                        if let Ok(mut ss) = ShapeStyle::new(&style_key, &font_file) {
                            ss.table.object = obj;
                            ss.size = height;
                            ss.last_height = last_height;
                            ss.width_factor = width_factor;
                            ss.oblique_angle = oblique_angle;
                            ss.flags = flags.bits();
                            ss.text_generation = gen_flags;
                            ss.is_unnamed = is_unnamed;
                            doc.shape_styles.insert(ss);
                        }
                    } else if !name.is_empty() {
                        if let Ok(table) = TableObjectData::new(&name, DxfObjectCode::TEXT_STYLE, false) {
                            let mut ts = TextStyle {
                                table,
                                font_file,
                                big_font,
                                font_family_name,
                                font_style,
                                height,
                                last_height,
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
                            ts.table.object = obj;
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

    fn apply_dimzin_bits(
        v: i16,
        suppress_zero_feet: &mut bool,
        suppress_zero_inches: &mut bool,
        suppress_leading: &mut bool,
        suppress_trailing: &mut bool,
    ) {
        match v & 3 {
            0 => {
                *suppress_zero_feet = true;
                *suppress_zero_inches = true;
            }
            1 => {
                *suppress_zero_feet = false;
                *suppress_zero_inches = false;
            }
            2 => {
                *suppress_zero_feet = false;
                *suppress_zero_inches = true;
            }
            _ => {
                *suppress_zero_feet = true;
                *suppress_zero_inches = false;
            }
        }
        *suppress_leading = (v & 4) != 0;
        *suppress_trailing = (v & 8) != 0;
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
                    let mut in_dimstyle_subclass = false;
                    let mut seen_table_flags = false;
                    let mut dimtfill: i16 = 0;
                    let mut saw_69 = false;
                    let mut dimtfill_color: Option<AciColor> = None;
                    let mut dimtol = false;
                    let mut dimlim = false;
                    let mut dimsah = false;
                    let mut dimblk_handle: Option<String> = None;
                    let mut dimblk1_handle: Option<String> = None;
                    let mut dimblk2_handle: Option<String> = None;
                    let mut basic_from_gap = false;

                    reader.set_code5_is_string(true);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            100 => {
                                if reader
                                    .value()
                                    .as_str()
                                    .eq_ignore_ascii_case(crate::SubclassMarker::DIMENSION_STYLE)
                                {
                                    in_dimstyle_subclass = true;
                                }
                            }
                            105 => ds.table.object.handle = Some(reader.value().as_str().to_string()),
                            330 => ds.table.object.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut ds.table.object, None)? {
                                    break;
                                }
                            }
                            3 => {
                                let raw = reader.value().as_str();
                                if let Some(idx) = raw.find("<>") {
                                    ds.dim_prefix = raw[..idx].to_string();
                                    ds.dim_suffix = raw[idx + 2..].to_string();
                                } else {
                                    ds.dim_prefix.clear();
                                    ds.dim_suffix = raw.to_string();
                                }
                            }
                            4 => {
                                let raw = reader.value().as_str();
                                if let Some(idx) = raw.find("[]") {
                                    ds.alternate_units.prefix = raw[..idx].to_string();
                                    ds.alternate_units.suffix = raw[idx + 2..].to_string();
                                } else {
                                    ds.alternate_units.prefix.clear();
                                    ds.alternate_units.suffix = raw.to_string();
                                }
                            }
                            5 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() && s != "." && dimblk_handle.is_none() {
                                    dimblk_handle = Some(s.to_string());
                                }
                            }
                            6 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() && s != "." && dimblk1_handle.is_none() {
                                    dimblk1_handle = Some(s.to_string());
                                }
                            }
                            7 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() && s != "." && dimblk2_handle.is_none() {
                                    dimblk2_handle = Some(s.to_string());
                                }
                            }
                            40 => ds.dim_scale_overall = reader.value().as_f64(),
                            41 => ds.arrow_size = reader.value().as_f64(),
                            42 => ds.ext_line_offset = reader.value().as_f64(),
                            43 => ds.dim_baseline_spacing = reader.value().as_f64(),
                            44 => ds.ext_line_extend = reader.value().as_f64(),
                            45 => ds.dim_roundoff = reader.value().as_f64(),
                            46 => ds.dim_line_extend = reader.value().as_f64(),
                            47 => ds.tolerances.upper_limit = reader.value().as_f64(),
                            48 => ds.tolerances.lower_limit = reader.value().as_f64(),
                            49 => ds.ext_line_fixed_length = reader.value().as_f64(),
                            50 => ds.jog_angle = reader.value().as_f64(),
                            69 => {
                                dimtfill = reader.value().as_i16();
                                saw_69 = true;
                                if dimtfill == 0 {
                                    ds.text_fill_color = None;
                                } else if dimtfill == 1 {
                                    ds.text_fill_color = Some(AciColor::BY_LAYER);
                                }
                            }
                            70 => {
                                let code70 = reader.value().as_i16();
                                if !in_dimstyle_subclass || (!seen_table_flags && !saw_69) {
                                    seen_table_flags = true;
                                } else if (0..=256).contains(&code70) {
                                    dimtfill_color = Some(AciColor::from_cad_index(code70));
                                }
                            }
                            71 => dimtol = reader.value().as_i16() != 0,
                            72 => dimlim = reader.value().as_i16() != 0,
                            73 => ds.text_inside_horizontal = reader.value().as_i16() != 0,
                            74 => ds.text_outside_horizontal = reader.value().as_i16() != 0,
                            75 => ds.ext_line1_off = reader.value().as_i16() != 0,
                            76 => ds.ext_line2_off = reader.value().as_i16() != 0,
                            77 => {
                                ds.text_vertical_placement = match reader.value().as_i16() {
                                    1 => DimensionStyleTextVerticalPlacement::Above,
                                    2 => DimensionStyleTextVerticalPlacement::Outside,
                                    3 => DimensionStyleTextVerticalPlacement::JIS,
                                    4 => DimensionStyleTextVerticalPlacement::Below,
                                    _ => DimensionStyleTextVerticalPlacement::Centered,
                                };
                            }
                            78 => Self::apply_dimzin_bits(
                                reader.value().as_i16(),
                                &mut ds.suppress_zero_feet,
                                &mut ds.suppress_zero_inches,
                                &mut ds.suppress_linear_leading_zeros,
                                &mut ds.suppress_linear_trailing_zeros,
                            ),
                            79 => {
                                let v = reader.value().as_i16();
                                ds.suppress_angular_leading_zeros = (v & 1) != 0;
                                ds.suppress_angular_trailing_zeros = (v & 2) != 0;
                            }
                            90 => ds.arc_length_symbol = reader.value().as_i32() as i16,
                            140 => ds.text_height = reader.value().as_f64(),
                            141 => ds.center_mark_size = reader.value().as_f64(),
                            142 => ds.tick_size_value = reader.value().as_f64(),
                            143 => ds.alternate_units.multiplier = reader.value().as_f64(),
                            144 => ds.dim_scale_linear = reader.value().as_f64(),
                            145 => ds.dim_tvp = reader.value().as_f64(),
                            146 => ds.text_fraction_height_scale = reader.value().as_f64(),
                            147 => {
                                let gap = reader.value().as_f64();
                                if gap < 0.0 {
                                    basic_from_gap = true;
                                    ds.text_offset = gap.abs();
                                } else {
                                    ds.text_offset = gap;
                                }
                            }
                            148 => ds.alternate_units.roundoff = reader.value().as_f64(),
                            170 => ds.alternate_units.enabled = reader.value().as_i16() != 0,
                            171 => ds.alternate_units.length_precision = reader.value().as_i16(),
                            172 => ds.fit_dim_line_force = reader.value().as_i16() != 0,
                            173 => dimsah = reader.value().as_i16() != 0,
                            174 => ds.fit_text_inside = reader.value().as_i16() != 0,
                            175 => ds.fit_dim_line_inside = reader.value().as_i16() != 0,
                            176 => ds.dim_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            177 => ds.ext_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            178 => ds.text_color = AciColor::from_cad_index(reader.value().as_i16()),
                            179 => ds.angular_precision = reader.value().as_i16(),
                            270 => ds.dim_unit_legacy = Some(reader.value().as_i16()),
                            271 => ds.length_precision = reader.value().as_i16(),
                            272 => ds.tolerances.precision = reader.value().as_i16(),
                            273 => {
                                let v = reader.value().as_i16();
                                match v {
                                    7 => {
                                        ds.alternate_units.length_units = LinearUnitType::Architectural;
                                        ds.alternate_units.stacked_units = true;
                                    }
                                    8 => {
                                        ds.alternate_units.length_units = LinearUnitType::Fractional;
                                        ds.alternate_units.stacked_units = true;
                                    }
                                    _ => {
                                        if let Some(u) = LinearUnitType::from_i16(v) {
                                            ds.alternate_units.length_units = u;
                                            ds.alternate_units.stacked_units = false;
                                        }
                                    }
                                }
                            }
                            274 => ds.tolerances.alternate_precision = reader.value().as_i16(),
                            275 => {
                                if let Some(u) = AngleUnitType::from_i16(reader.value().as_i16()) {
                                    ds.dim_angular_units = u;
                                }
                            }
                            276 => {
                                if let Some(f) = FractionFormatType::from_i16(reader.value().as_i16()) {
                                    ds.fractional_type = f;
                                }
                            }
                            277 => {
                                if let Some(u) = LinearUnitType::from_i16(reader.value().as_i16()) {
                                    ds.dim_length_units = u;
                                }
                            }
                            278 => {
                                let code_pt = reader.value().as_i16();
                                if code_pt == 0 {
                                    ds.decimal_separator = '.';
                                } else if code_pt > 0 {
                                    if let Some(ch) = char::from_u32(code_pt as u32) {
                                        ds.decimal_separator = ch;
                                    }
                                }
                            }
                            279 => {
                                ds.fit_text_move = match reader.value().as_i16() {
                                    1 => DimensionStyleFitTextMove::OverDimLineWithLeader,
                                    2 => DimensionStyleFitTextMove::OverDimLineWithoutLeader,
                                    _ => DimensionStyleFitTextMove::BesideDimLine,
                                };
                            }
                            280 => {
                                ds.text_horizontal_placement = match reader.value().as_i16() {
                                    1 => DimensionStyleTextHorizontalPlacement::AtExtLine1,
                                    2 => DimensionStyleTextHorizontalPlacement::AtExtLine2,
                                    3 => DimensionStyleTextHorizontalPlacement::OverExtLine1,
                                    4 => DimensionStyleTextHorizontalPlacement::OverExtLine2,
                                    _ => DimensionStyleTextHorizontalPlacement::Centered,
                                };
                            }
                            281 => ds.dim_line1_off = reader.value().as_i16() != 0,
                            282 => ds.dim_line2_off = reader.value().as_i16() != 0,
                            283 => {
                                ds.tolerances.vertical_placement = match reader.value().as_i16() {
                                    0 => DimensionStyleTolerancesVerticalPlacement::Bottom,
                                    2 => DimensionStyleTolerancesVerticalPlacement::Top,
                                    _ => DimensionStyleTolerancesVerticalPlacement::Middle,
                                };
                            }
                            284 => Self::apply_dimzin_bits(
                                reader.value().as_i16(),
                                &mut ds.tolerances.suppress_zero_feet,
                                &mut ds.tolerances.suppress_zero_inches,
                                &mut ds.tolerances.suppress_linear_leading_zeros,
                                &mut ds.tolerances.suppress_linear_trailing_zeros,
                            ),
                            285 => Self::apply_dimzin_bits(
                                reader.value().as_i16(),
                                &mut ds.alternate_units.suppress_zero_feet,
                                &mut ds.alternate_units.suppress_zero_inches,
                                &mut ds.alternate_units.suppress_linear_leading_zeros,
                                &mut ds.alternate_units.suppress_linear_trailing_zeros,
                            ),
                            286 => Self::apply_dimzin_bits(
                                reader.value().as_i16(),
                                &mut ds.tolerances.alternate_suppress_zero_feet,
                                &mut ds.tolerances.alternate_suppress_zero_inches,
                                &mut ds.tolerances.alternate_suppress_linear_leading_zeros,
                                &mut ds.tolerances.alternate_suppress_linear_trailing_zeros,
                            ),
                            287 => ds.dim_fit_legacy = Some(reader.value().as_i16()),
                            288 => ds.user_positioned_text_flag = reader.value().as_i16() != 0,
                            289 => {
                                ds.fit_options = match reader.value().as_i16() {
                                    0 => DimensionStyleFitOptions::TextAndArrows,
                                    1 => DimensionStyleFitOptions::ArrowsFirst,
                                    2 => DimensionStyleFitOptions::TextFirst,
                                    _ => DimensionStyleFitOptions::BestFit,
                                };
                            }
                            290 => ds.ext_line_fixed = reader.value().as_bool(),
                            294 => {
                                ds.text_direction = if reader.value().as_bool() {
                                    DimensionStyleTextDirection::RightToLeft
                                } else {
                                    DimensionStyleTextDirection::LeftToRight
                                };
                            }
                            340 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    ds.text_style = h;
                                }
                            }
                            341 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    ds.leader_arrow = Some(h);
                                } else {
                                    ds.leader_arrow = None;
                                }
                            }
                            342 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    dimblk_handle = Some(h);
                                } else {
                                    dimblk_handle = None;
                                }
                            }
                            343 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    dimblk1_handle = Some(h);
                                } else {
                                    dimblk1_handle = None;
                                }
                            }
                            344 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    dimblk2_handle = Some(h);
                                } else {
                                    dimblk2_handle = None;
                                }
                            }
                            345 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    ds.dim_line_linetype = h;
                                }
                            }
                            346 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    ds.ext_line1_linetype = h;
                                }
                            }
                            347 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    ds.ext_line2_linetype = h;
                                }
                            }
                            371 => {
                                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                    ds.dim_line_lineweight = lw;
                                }
                            }
                            372 => {
                                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                    ds.ext_line_lineweight = lw;
                                }
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    ds.table.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    reader.set_code5_is_string(false);

                    if dimtfill == 2 {
                        if let Some(c) = dimtfill_color {
                            ds.text_fill_color = Some(c);
                        }
                    }

                    if dimlim {
                        ds.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Limits;
                    } else if dimtol {
                        if (ds.tolerances.upper_limit - ds.tolerances.lower_limit).abs()
                            <= f64::EPSILON
                        {
                            ds.tolerances.display_method =
                                DimensionStyleTolerancesDisplayMethod::Symmetrical;
                        } else {
                            ds.tolerances.display_method =
                                DimensionStyleTolerancesDisplayMethod::Deviation;
                        }
                    } else if basic_from_gap {
                        ds.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Basic;
                    }

                    if dimsah {
                        ds.dim_arrow1 = dimblk1_handle;
                        ds.dim_arrow2 = dimblk2_handle;
                    } else if let Some(blk) = dimblk_handle {
                        ds.dim_arrow1 = Some(blk.clone());
                        ds.dim_arrow2 = Some(blk);
                    }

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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::UCS);
                    let mut origin = Vector3::ZERO;
                    let mut x_axis = Vector3::UNIT_X;
                    let mut y_axis = Vector3::UNIT_Y;
                    let mut elevation = 0.0;
                    let mut flags = 0i16;
                    let mut ortho_view_type: Option<UcsOrthographicType> = None;
                    let mut base_ucs: Option<String> = None;
                    let mut ortho_origins: std::collections::HashMap<UcsOrthographicType, Vector3> =
                        std::collections::HashMap::new();
                    let mut cur_ortho_type: Option<UcsOrthographicType> = None;
                    let mut cur_ortho_pt = Vector3::ZERO;

                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            70 => flags = reader.value().as_i16(),
                            10 => origin.x = reader.value().as_f64(),
                            20 => origin.y = reader.value().as_f64(),
                            30 => origin.z = reader.value().as_f64(),
                            11 => x_axis.x = reader.value().as_f64(),
                            21 => x_axis.y = reader.value().as_f64(),
                            31 => x_axis.z = reader.value().as_f64(),
                            12 => y_axis.x = reader.value().as_f64(),
                            22 => y_axis.y = reader.value().as_f64(),
                            32 => y_axis.z = reader.value().as_f64(),
                            79 => {
                                ortho_view_type =
                                    UcsOrthographicType::from_i16(reader.value().as_i16());
                            }
                            146 => elevation = reader.value().as_f64(),
                            346 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    base_ucs = Some(h);
                                }
                            }
                            71 => {
                                if let Some(prev) = cur_ortho_type.take() {
                                    ortho_origins.insert(prev, cur_ortho_pt);
                                }
                                cur_ortho_type =
                                    UcsOrthographicType::from_i16(reader.value().as_i16());
                                cur_ortho_pt = Vector3::ZERO;
                            }
                            13 => cur_ortho_pt.x = reader.value().as_f64(),
                            23 => cur_ortho_pt.y = reader.value().as_f64(),
                            33 => cur_ortho_pt.z = reader.value().as_f64(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Some(prev) = cur_ortho_type.take() {
                        ortho_origins.insert(prev, cur_ortho_pt);
                    }
                    if !name.is_empty() {
                        if let Ok(mut ucs) = UCS::from_origin_axes(&name, origin, x_axis, y_axis) {
                            ucs.table.object = obj;
                            ucs.elevation = elevation;
                            ucs.flags = flags;
                            ucs.orthographic_view_type = ortho_view_type;
                            ucs.base_ucs = base_ucs;
                            ucs.orthographic_origins = ortho_origins;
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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::VIEW);
                    let mut target = Vector3::ZERO;
                    let mut camera = Vector3::UNIT_Z;
                    let mut view_center_dcs = Vector2::ZERO;
                    let mut height = 1.0;
                    let mut width = 1.0;
                    let mut rotation = 0.0;
                    let mut front_clip = 0.0;
                    let mut back_clip = 0.0;
                    let mut lens_length = 50.0;
                    let mut flags = 0i16;
                    let mut view_mode_flags = 0i16;
                    let mut is_paper_space = false;
                    let mut is_camera_plottable = false;
                    let mut live_section = None;
                    let mut render_mode = 0i16;
                    let mut sun_handle = None;
                    let mut background_handle = None;
                    let mut shade_plot_handle = None;
                    let mut visual_style_handle = None;
                    let mut default_lighting_on = None;
                    let mut default_lighting_type = None;
                    let mut brightness = None;
                    let mut contrast = None;
                    let mut ambient_light_color: Option<AciColor> = None;
                    let mut ambient_light_color_name = None;
                    let mut ucs_name = None;
                    let mut has_ucs = false;
                    let mut view_ucs = ViewUcs::new();
                    let mut sun_ctx = SunOwnerContext::new(
                        crate::subclass_marker::SubclassMarker::TABLE_RECORD,
                        crate::subclass_marker::SubclassMarker::VIEW,
                    );

                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        let code = reader.code();
                        if code == 1001 {
                            while !reader.is_eof() && reader.code() == 1001 {
                                let xd = Self::read_xdata(reader)?;
                                obj.add_xdata(xd);
                            }
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        if code == 100 {
                            sun_ctx.observe_subclass(reader.value().as_str());
                            continue;
                        }
                        if code == 102 {
                            if sun_ctx.is_public() {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            } else {
                                sun_ctx.observe_control(reader.value().as_str());
                            }
                            continue;
                        }
                        if !sun_ctx.is_public() {
                            continue;
                        }
                        match code {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            63 => {
                                let idx = reader.value().as_i16();
                                if (0..=256).contains(&idx)
                                    && !ambient_light_color.as_ref().is_some_and(|c| c.use_true_color)
                                {
                                    ambient_light_color = Some(AciColor::from_cad_index(idx));
                                }
                            }
                            70 => {
                                flags = reader.value().as_i16();
                                is_paper_space = (flags & 1) != 0;
                            }
                            71 => view_mode_flags = reader.value().as_i16(),
                            72 => has_ucs = reader.value().as_i16() != 0,
                            73 => is_camera_plottable = reader.value().as_i16() != 0,
                            79 => {
                                view_ucs.orthographic_type = reader.value().as_i16();
                                has_ucs = true;
                            }
                            10 => view_center_dcs.x = reader.value().as_f64(),
                            20 => view_center_dcs.y = reader.value().as_f64(),
                            40 => height = reader.value().as_f64(),
                            41 => width = reader.value().as_f64(),
                            11 => camera.x = reader.value().as_f64(),
                            21 => camera.y = reader.value().as_f64(),
                            31 => camera.z = reader.value().as_f64(),
                            12 => target.x = reader.value().as_f64(),
                            22 => target.y = reader.value().as_f64(),
                            32 => target.z = reader.value().as_f64(),
                            42 => lens_length = reader.value().as_f64(),
                            43 => front_clip = reader.value().as_f64(),
                            44 => back_clip = reader.value().as_f64(),
                            50 => rotation = reader.value().as_f64(),
                            110 => { view_ucs.origin.x = reader.value().as_f64(); has_ucs = true; }
                            120 => { view_ucs.origin.y = reader.value().as_f64(); has_ucs = true; }
                            130 => { view_ucs.origin.z = reader.value().as_f64(); has_ucs = true; }
                            111 => { view_ucs.x_axis.x = reader.value().as_f64(); has_ucs = true; }
                            121 => { view_ucs.x_axis.y = reader.value().as_f64(); has_ucs = true; }
                            131 => { view_ucs.x_axis.z = reader.value().as_f64(); has_ucs = true; }
                            112 => { view_ucs.y_axis.x = reader.value().as_f64(); has_ucs = true; }
                            122 => { view_ucs.y_axis.y = reader.value().as_f64(); has_ucs = true; }
                            132 => { view_ucs.y_axis.z = reader.value().as_f64(); has_ucs = true; }
                            141 => brightness = Some(reader.value().as_f64()),
                            142 => contrast = Some(reader.value().as_f64()),
                            146 => { view_ucs.elevation = reader.value().as_f64(); has_ucs = true; }
                            281 => render_mode = reader.value().as_i16(),
                            282 => default_lighting_type = Some(reader.value().as_i16()),
                            292 => default_lighting_on = Some(reader.value().as_bool()),
                            332 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    background_handle = Some(h);
                                }
                            }
                            333 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    shade_plot_handle = Some(h);
                                }
                            }
                            334 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    live_section = Some(h);
                                }
                            }
                            345 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    ucs_name = Some(h.clone());
                                    view_ucs.named_ucs = Some(h);
                                }
                            }
                            346 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    if ucs_name.is_none() {
                                        ucs_name = Some(h.clone());
                                    }
                                    view_ucs.base_ucs = Some(h);
                                }
                            }
                            348 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    visual_style_handle = Some(h);
                                }
                            }
                            361 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    sun_handle = Some(h);
                                }
                            }
                            421 => {
                                ambient_light_color =
                                    Some(AciColor::from_true_color(reader.value().as_i32()));
                            }
                            431 => {
                                let s = reader.value().as_str().to_string();
                                if !s.is_empty() {
                                    ambient_light_color_name = Some(s);
                                }
                            }
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Ok(mut view) = View::new(&name) {
                            view.table.object = obj;
                            view.target = target;
                            view.camera = camera;
                            view.view_center_dcs = view_center_dcs;
                            view.height = height;
                            view.width = width;
                            view.rotation = rotation;
                            view.front_clipping_plane = front_clip;
                            view.back_clipping_plane = back_clip;
                            view.lens_length = lens_length;
                            view.flags = flags;
                            view.view_mode_flags = view_mode_flags;
                            view.is_paper_space = is_paper_space;
                            view.is_camera_plottable = is_camera_plottable;
                            view.live_section = live_section;
                            view.render_mode_value = render_mode;
                            view.sun_handle = sun_handle;
                            view.background_handle = background_handle;
                            view.shade_plot_handle = shade_plot_handle;
                            view.visual_style_handle = visual_style_handle;
                            view.default_lighting_on = default_lighting_on;
                            view.default_lighting_type = default_lighting_type;
                            view.brightness = brightness;
                            view.contrast = contrast;
                            view.ambient_light_color = ambient_light_color;
                            view.ambient_light_color_name = ambient_light_color_name;
                            view.ucs_name = ucs_name;
                            view.view_ucs = if has_ucs { Some(view_ucs) } else { None };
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
                    let mut sun_ctx = SunOwnerContext::new(
                        crate::subclass_marker::SubclassMarker::TABLE_RECORD,
                        crate::subclass_marker::SubclassMarker::VPORT,
                    );
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        let code = reader.code();
                        if code == 1001 {
                            while !reader.is_eof() && reader.code() == 1001 {
                                let xd = Self::read_xdata(reader)?;
                                vp.table.object.add_xdata(xd);
                            }
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        if code == 100 {
                            sun_ctx.observe_subclass(reader.value().as_str());
                            continue;
                        }
                        if code == 102 {
                            if sun_ctx.is_public() {
                                if Self::read_application_group(reader, &mut vp.table.object, None)?
                                {
                                    break;
                                }
                            } else {
                                sun_ctx.observe_control(reader.value().as_str());
                            }
                            continue;
                        }
                        if !sun_ctx.is_public() {
                            continue;
                        }
                        match code {
                            2 => name = reader.value().as_str().to_string(),
                            5 => vp.table.object.handle = Some(reader.value().as_str().to_string()),
                            330 => vp.table.object.owner_handle = Some(reader.value().as_str().to_string()),
                            60 => vp.grid_behavior = Some(reader.value().as_i16()),
                            61 => vp.major_grid_lines = Some(reader.value().as_i16()),
                            63 => {
                                let idx = reader.value().as_i16();
                                if (0..=256).contains(&idx)
                                    && !vp.ambient_light_color.as_ref().is_some_and(|c| c.use_true_color)
                                {
                                    vp.ambient_light_color = Some(AciColor::from_cad_index(idx));
                                }
                            }
                            70 => vp.flags = reader.value().as_i16(),
                            71 => vp.view_mode_flags = reader.value().as_i16(),
                            10 => vp.lower_left_corner.x = reader.value().as_f64(),
                            20 => vp.lower_left_corner.y = reader.value().as_f64(),
                            11 => vp.upper_right_corner.x = reader.value().as_f64(),
                            21 => vp.upper_right_corner.y = reader.value().as_f64(),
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
                            42 => vp.lens_length = reader.value().as_f64(),
                            43 => vp.front_clipping_plane = reader.value().as_f64(),
                            44 => vp.back_clipping_plane = reader.value().as_f64(),
                            50 => vp.snap_rotation_angle = reader.value().as_f64(),
                            51 => vp.view_twist_angle = reader.value().as_f64(),
                            65 => vp.ucs_per_viewport_flag = reader.value().as_i16() != 0,
                            72 => vp.circle_sides = reader.value().as_i16(),
                            73 => vp.fast_zoom = reader.value().as_i16() != 0,
                            74 => vp.ucs_icon = reader.value().as_i16(),
                            75 => vp.snap_mode = reader.value().as_i16() != 0,
                            76 => vp.show_grid = reader.value().as_i16() != 0,
                            77 => vp.snap_style_value = reader.value().as_i16(),
                            78 => vp.snap_isopair = reader.value().as_i16(),
                            79 => vp.ucs_orthographic_type_value = reader.value().as_i16(),
                            110 => vp.ucs_origin.x = reader.value().as_f64(),
                            120 => vp.ucs_origin.y = reader.value().as_f64(),
                            130 => vp.ucs_origin.z = reader.value().as_f64(),
                            111 => vp.ucs_x_axis.x = reader.value().as_f64(),
                            121 => vp.ucs_x_axis.y = reader.value().as_f64(),
                            131 => vp.ucs_x_axis.z = reader.value().as_f64(),
                            112 => vp.ucs_y_axis.x = reader.value().as_f64(),
                            122 => vp.ucs_y_axis.y = reader.value().as_f64(),
                            132 => vp.ucs_y_axis.z = reader.value().as_f64(),
                            141 => vp.brightness = Some(reader.value().as_f64()),
                            142 => vp.contrast = Some(reader.value().as_f64()),
                            146 => vp.ucs_elevation_value = reader.value().as_f64(),
                            281 => vp.render_mode_value = reader.value().as_i16(),
                            282 => vp.default_lighting_type = Some(reader.value().as_i16()),
                            292 => vp.default_lighting_on = Some(reader.value().as_bool()),
                            332 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.background_handle = Some(h);
                                }
                            }
                            333 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.shade_plot_handle = Some(h);
                                }
                            }
                            345 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.named_ucs_handle = Some(h);
                                }
                            }
                            346 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.base_ucs = Some(h);
                                }
                            }
                            348 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.visual_style_handle = Some(h);
                                }
                            }
                            361 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() && h != "0" {
                                    vp.sun_handle = Some(h);
                                }
                            }
                            421 => {
                                vp.ambient_light_color =
                                    Some(AciColor::from_true_color(reader.value().as_i32()));
                            }
                            431 => {
                                let s = reader.value().as_str().to_string();
                                if !s.is_empty() {
                                    vp.ambient_light_color_name = Some(s);
                                }
                            }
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
                    let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::BLOCK_RECORD);
                    let mut units: Option<DrawingUnits> = None;
                    let mut allow_exploding = true;
                    let mut scale_uniformly = false;
                    let mut layout_handle: Option<String> = None;
                    let mut preview_icon: Vec<u8> = Vec::new();
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            5 => obj.handle = Some(reader.value().as_str().to_string()),
                            330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                            102 => {
                                if Self::read_application_group(reader, &mut obj, None)? {
                                    break;
                                }
                            }
                            70 => units = DrawingUnits::from_i16(reader.value().as_i16()),
                            280 => allow_exploding = reader.value().as_i16() != 0,
                            281 => scale_uniformly = reader.value().as_i16() != 0,
                            310 => preview_icon.extend_from_slice(reader.value().as_bytes()),
                            340 => {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    layout_handle = Some(h);
                                }
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        if let Some(existing) = doc.blocks.get_mut(&name) {
                            existing.record.object = obj;
                            if let Some(u) = units {
                                existing.record.units = u;
                            }
                            existing.record.allow_exploding = allow_exploding;
                            existing.record.scale_uniformly = scale_uniformly;
                            existing.record.layout_handle = layout_handle;
                            existing.record.preview_icon = preview_icon;
                        } else {
                            let reserved = name.eq_ignore_ascii_case(Block::MODEL_SPACE_NAME)
                                || name.eq_ignore_ascii_case(Block::PAPER_SPACE_NAME);
                            let mut blk = Block::new_unchecked(&name, reserved);
                            blk.record.object = obj;
                            if let Some(u) = units {
                                blk.record.units = u;
                            }
                            blk.record.allow_exploding = allow_exploding;
                            blk.record.scale_uniformly = scale_uniformly;
                            blk.record.layout_handle = layout_handle;
                            blk.record.preview_icon = preview_icon;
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
                let mut blk_obj = crate::dxf_object::DxfObject::new(DxfObjectCode::BLOCK);
                let mut layer = Layer::DEFAULT_NAME.to_string();
                let mut origin = Vector3::ZERO;
                let mut flags = BlockTypeFlags::NONE;
                let mut description = String::new();
                let mut xref_file = String::new();

                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.code() == 0 {
                        break;
                    }
                    match reader.code() {
                        2 => name = reader.value().as_str().to_string(),
                        5 => blk_obj.handle = Some(reader.value().as_str().to_string()),
                        330 => blk_obj.owner_handle = Some(reader.value().as_str().to_string()),
                        102 => {
                            if Self::read_application_group(reader, &mut blk_obj, None)? {
                                break;
                            }
                        }
                        8 => layer = reader.value().as_str().to_string(),
                        10 => origin.x = reader.value().as_f64(),
                        20 => origin.y = reader.value().as_f64(),
                        30 => origin.z = reader.value().as_f64(),
                        70 => flags = BlockTypeFlags::from_bits_truncate(reader.value().as_i16()),
                        1 => xref_file = reader.value().as_str().to_string(),
                        4 => description = reader.value().as_str().to_string(),
                        1001 => {
                            while !reader.is_eof() && reader.code() == 1001 {
                                let xd = Self::read_xdata(reader)?;
                                blk_obj.add_xdata(xd);
                            }
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        _ => {}
                    }
                }

                let reserved = name.eq_ignore_ascii_case(Block::MODEL_SPACE_NAME)
                    || name.eq_ignore_ascii_case(Block::PAPER_SPACE_NAME);
                let mut block = Block::new_unchecked(&name, reserved);
                block.table.object = blk_obj;
                block.layer = layer;
                block.origin = origin;
                block.flags = flags;
                block.description = description;
                block.xref_file = xref_file;

                // Read entities inside the block until ENDBLK
                let default_text_style = if doc.drawing_variables.text_style.trim().is_empty() {
                    TextStyle::DEFAULT_NAME.to_string()
                } else {
                    doc.drawing_variables.text_style.clone()
                };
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
                            let attdef = Self::read_attdef(reader, &default_text_style)?;
                            block.add_attribute_definition(attdef);
                            continue;
                        }
                        if let Some(ent) = Self::read_entity(reader, &default_text_style)? {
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
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            5 => {
                                block.end.object.handle =
                                    Some(reader.value().as_str().to_string());
                            }
                            330 => {
                                block.end.object.owner_handle =
                                    Some(reader.value().as_str().to_string());
                            }
                            8 => {
                                block.end.layer = reader.value().as_str().to_string();
                            }
                            102 => {
                                if Self::read_application_group(
                                    reader,
                                    &mut block.end.object,
                                    None,
                                )? {
                                    break;
                                }
                            }
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    block.end.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                }

                if !name.is_empty() {
                    if let Some(existing) = doc.blocks.get(&name) {
                        block.record = existing.record.clone();
                        if !existing.entities.is_empty() {
                            // Preserve entities already routed here (e.g. *Paper_Space when ENTITIES preceded BLOCKS).
                            block.entities.extend(existing.entities.iter().cloned());
                        }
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
        let default_text_style = if doc.drawing_variables.text_style.trim().is_empty() {
            TextStyle::DEFAULT_NAME.to_string()
        } else {
            doc.drawing_variables.text_style.clone()
        };
        while !Self::at_section_end(reader) {
            if reader.code() == 0 {
                if let Some(ent) = Self::read_entity(reader, &default_text_style)? {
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

    fn apply_plot_settings_code(reader: &dyn ICodeValueReader, ps: &mut PlotSettings) {
        match reader.code() {
            1 => ps.page_setup_name = reader.value().as_str().to_string(),
            2 => ps.plotter_name = reader.value().as_str().to_string(),
            4 => ps.paper_size_name = reader.value().as_str().to_string(),
            6 => ps.plot_view_name = reader.value().as_str().to_string(),
            7 => ps.current_style_sheet = reader.value().as_str().to_string(),
            40 => ps.paper_margin.left = reader.value().as_f64(),
            41 => ps.paper_margin.bottom = reader.value().as_f64(),
            42 => ps.paper_margin.right = reader.value().as_f64(),
            43 => ps.paper_margin.top = reader.value().as_f64(),
            44 => ps.paper_size.x = reader.value().as_f64(),
            45 => ps.paper_size.y = reader.value().as_f64(),
            46 => ps.origin.x = reader.value().as_f64(),
            47 => ps.origin.y = reader.value().as_f64(),
            48 => ps.plot_window_min.x = reader.value().as_f64(),
            49 => ps.plot_window_min.y = reader.value().as_f64(),
            70 => ps.flags = reader.value().as_i16(),
            72 => {
                ps.paper_units = match reader.value().as_i16() {
                    0 => PlotPaperUnits::Inches,
                    2 => PlotPaperUnits::Pixels,
                    _ => PlotPaperUnits::Millimeters,
                };
            }
            73 => {
                ps.paper_rotation = match reader.value().as_i16() {
                    1 => PlotRotation::Degrees90,
                    2 => PlotRotation::Degrees180,
                    3 => PlotRotation::Degrees270,
                    _ => PlotRotation::NoRotation,
                };
            }
            74 => {
                ps.plot_type = match reader.value().as_i16() {
                    0 => PlotType::LastScreenDisplay,
                    1 => PlotType::DrawingExtents,
                    2 => PlotType::DrawingLimits,
                    3 => PlotType::View,
                    4 => PlotType::Window,
                    _ => PlotType::LayoutInformation,
                };
            }
            75 => ps.standard_scale_type_value = reader.value().as_i16(),
            76 => ps.shade_plot_mode = reader.value().as_i16(),
            77 => ps.shade_plot_resolution_mode = reader.value().as_i16(),
            78 => ps.shade_plot_dpi = reader.value().as_i16(),
            140 => ps.plot_window_max.x = reader.value().as_f64(),
            141 => ps.plot_window_max.y = reader.value().as_f64(),
            142 => ps.print_scale_numerator = reader.value().as_f64(),
            143 => ps.print_scale_denominator = reader.value().as_f64(),
            147 => ps.scale_factor = reader.value().as_f64(),
            148 => ps.paper_image_origin.x = reader.value().as_f64(),
            149 => ps.paper_image_origin.y = reader.value().as_f64(),
            333 => {
                let h = reader.value().as_str().trim().to_string();
                if !h.is_empty() {
                    ps.shade_plot_object = Some(h);
                }
            }
            _ => {}
        }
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
                    DxfObjectCode::DICTIONARY | "ACDBDICTIONARYWDFLT" => {
                        let is_wdflt = obj_type == "ACDBDICTIONARYWDFLT";
                        let mut dict = DxfDictionary::new();
                        dict.object.code_name = obj_type.clone();
                        let mut default_entry_handle: Option<String> = None;
                        let mut pending_key: Option<String> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => dict.object.handle = Some(reader.value().as_str().to_string()),
                                330 => dict.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut dict.object, None)? {
                                        break;
                                    }
                                }
                                280 => dict.is_hard_owner = reader.value().as_i16() != 0,
                                281 => {
                                    dict.cloning_flags = match reader.value().as_i16() {
                                        1 => DictionaryCloningFlags::KeepExisting,
                                        2 => DictionaryCloningFlags::UseClone,
                                        3 => DictionaryCloningFlags::XrefName,
                                        4 => DictionaryCloningFlags::Name,
                                        5 => DictionaryCloningFlags::UnmangleName,
                                        _ => DictionaryCloningFlags::NotApplicable,
                                    };
                                }
                                3 => pending_key = Some(reader.value().as_str().to_string()),
                                350 | 360 => {
                                    let hard = reader.code() == 360;
                                    let target = reader.value().as_str().to_string();
                                    if let Some(key) = pending_key.take() {
                                        dict_names_by_handle
                                            .insert(target.to_ascii_uppercase(), key.clone());
                                        dict.entries.push(DxfDictionaryEntry {
                                            name: key,
                                            target_handle: target,
                                            hard_owner: hard,
                                        });
                                    }
                                }
                                340 if is_wdflt => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        default_entry_handle = Some(h);
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        dict.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(h) = dict.object.handle.clone() {
                            let is_root = h.eq_ignore_ascii_case(doc.object_database.root_handle())
                                || dict
                                    .object
                                    .owner_handle
                                    .as_deref()
                                    .is_some_and(|o| o.trim() == "0" || o.trim().is_empty());
                            if is_root && !is_wdflt {
                                let root_xdict = dict.object.extension_dictionary_handle.clone();
                                let root_reactors = dict.object.persistent_reactors.clone();
                                dict.object.owner_handle = None;
                                doc.object_database.upsert_loaded(DxfDatabaseRecord {
                                    handle: h.clone(),
                                    owner_handle: None,
                                    extension_dictionary: root_xdict,
                                    persistent_reactors: root_reactors,
                                    payload: DxfDatabaseObjectPayload::Dictionary(dict),
                                });
                                doc.object_database.set_root_handle(&h, true);
                            } else {
                                let owner = dict.object.owner_handle.clone();
                                let xdict = dict.object.extension_dictionary_handle.clone();
                                let reactors = dict.object.persistent_reactors.clone();
                                let payload = if is_wdflt {
                                    DxfDatabaseObjectPayload::DictionaryWithDefault(
                                        DxfDictionaryWithDefault {
                                            dictionary: dict,
                                            default_entry_handle,
                                        },
                                    )
                                } else {
                                    DxfDatabaseObjectPayload::Dictionary(dict)
                                };
                                doc.object_database.upsert_loaded(DxfDatabaseRecord {
                                    handle: h,
                                    owner_handle: owner,
                                    extension_dictionary: xdict,
                                    persistent_reactors: reactors,
                                    payload,
                                });
                            }
                        }
                        continue;
                    }
                    "DICTIONARYVAR" => {
                        let mut dv = DxfDictionaryVariable::default();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => dv.object.handle = Some(reader.value().as_str().to_string()),
                                330 => dv.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut dv.object, None)? {
                                        break;
                                    }
                                }
                                280 => dv.schema_number = reader.value().as_i16(),
                                1 => dv.value = reader.value().as_str().to_string(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        dv.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let handle = dv.object.handle.clone().unwrap_or_default();
                        let owner = dv.object.owner_handle.clone();
                        let xdict = dv.object.extension_dictionary_handle.clone();
                        let reactors = dv.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::DictionaryVariable(dv),
                        });
                        continue;
                    }
                    "ACDBPLACEHOLDER" => {
                        let mut ph = DxfPlaceholder::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => ph.object.handle = Some(reader.value().as_str().to_string()),
                                330 => ph.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut ph.object, None)? {
                                        break;
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        ph.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let handle = ph.object.handle.clone().unwrap_or_default();
                        let owner = ph.object.owner_handle.clone();
                        let xdict = ph.object.extension_dictionary_handle.clone();
                        let reactors = ph.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::Placeholder(ph),
                        });
                        continue;
                    }
                    DxfObjectCode::IMAGE_DEF => {
                        let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::IMAGE_DEF);
                        let mut file = String::new();
                        let mut width: i32 = 1;
                        let mut height: i32 = 1;
                        let mut w_pixel: Option<f64> = None;
                        let mut h_pixel: Option<f64> = None;
                        let mut res_units = ImageResolutionUnits::NoUnits;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => obj.handle = Some(reader.value().as_str().to_string()),
                                330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut obj, None)? {
                                        break;
                                    }
                                }
                                1 => file = reader.value().as_str().to_string(),
                                10 => width = reader.value().as_f64().round().max(1.0) as i32,
                                20 => height = reader.value().as_f64().round().max(1.0) as i32,
                                11 => w_pixel = Some(reader.value().as_f64()),
                                21 => h_pixel = Some(reader.value().as_f64()),
                                281 => {
                                    if let Some(u) =
                                        ImageResolutionUnits::from_i16(reader.value().as_i16())
                                    {
                                        res_units = u;
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        obj.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let factor = match res_units {
                            ImageResolutionUnits::Centimeters => 10.0,
                            ImageResolutionUnits::Inches => 25.4,
                            ImageResolutionUnits::NoUnits => 1.0,
                        };
                        let h_res = w_pixel
                            .filter(|&v| v > 0.0 && v.is_finite())
                            .map_or(72.0, |v| factor / v);
                        let v_res = h_pixel
                            .filter(|&v| v > 0.0 && v.is_finite())
                            .map_or(72.0, |v| factor / v);
                        let def_name = obj
                            .handle
                            .as_deref()
                            .map(str::trim)
                            .filter(|h| !h.is_empty())
                            .map(|h| format!("__PENDING_DEF_{}", h.to_ascii_uppercase()))
                            .or_else(|| {
                                std::path::Path::new(&file)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .map(|s| s.to_string())
                            })
                            .unwrap_or_else(|| "ImageDef".to_string());
                        if let Ok(table) = TableObjectData::new(&def_name, DxfObjectCode::IMAGE_DEF, false) {
                            let mut def = ImageDefinition {
                                table,
                                file,
                                width,
                                height,
                                horizontal_resolution: h_res,
                                vertical_resolution: v_res,
                                resolution_units: res_units,
                            };
                            def.table.object = obj;
                            doc.image_definitions.insert(def);
                        }
                        continue;
                    }
                    DxfObjectCode::UNDERLAY_PDF_DEFINITION
                    | DxfObjectCode::UNDERLAY_DWF_DEFINITION
                    | DxfObjectCode::UNDERLAY_DGN_DEFINITION => {
                        let utype = match obj_type.as_str() {
                            DxfObjectCode::UNDERLAY_DWF_DEFINITION => UnderlayType::DWF,
                            DxfObjectCode::UNDERLAY_DGN_DEFINITION => UnderlayType::DGN,
                            _ => UnderlayType::PDF,
                        };
                        let mut obj = crate::dxf_object::DxfObject::new(obj_type.clone());
                        let mut file = String::new();
                        let mut item_name = String::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => obj.handle = Some(reader.value().as_str().to_string()),
                                330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut obj, None)? {
                                        break;
                                    }
                                }
                                1 => file = reader.value().as_str().to_string(),
                                2 => item_name = reader.value().as_str().to_string(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        obj.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let def_name = obj
                            .handle
                            .as_deref()
                            .map(str::trim)
                            .filter(|h| !h.is_empty())
                            .map(|h| format!("__PENDING_DEF_{}", h.to_ascii_uppercase()))
                            .or_else(|| {
                                std::path::Path::new(&file)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .map(|s| s.to_string())
                            })
                            .unwrap_or_else(|| "UnderlayDef".to_string());
                        let code_name: &'static str = match utype {
                            UnderlayType::PDF => "PDFDEFINITION",
                            UnderlayType::DWF => "DWFDEFINITION",
                            UnderlayType::DGN => "DGNDEFINITION",
                        };
                        if let Ok(table) = TableObjectData::new(&def_name, code_name, false) {
                            let mut def = UnderlayDefinition {
                                table,
                                underlay_type: utype,
                                file,
                                item_name,
                            };
                            def.table.object = obj;
                            match utype {
                                UnderlayType::PDF => {
                                    doc.underlay_pdf_definitions.insert(def);
                                }
                                UnderlayType::DWF => {
                                    doc.underlay_dwf_definitions.insert(def);
                                }
                                UnderlayType::DGN => {
                                    doc.underlay_dgn_definitions.insert(def);
                                }
                            }
                        }
                        continue;
                    }
                    "SPATIAL_FILTER" => {
                        let mut sf = DxfSpatialFilter::new();
                        let mut cur_pt: Option<Vector2> = None;
                        let mut has_front_clip = false;
                        let mut front_clip_read = false;
                        let mut has_back_clip = false;
                        let mut matrix_vals: Vec<f64> = Vec::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => sf.object.handle = Some(reader.value().as_str().to_string()),
                                330 => sf.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut sf.object, None)? {
                                        break;
                                    }
                                }
                                10 => {
                                    if let Some(p) = cur_pt.take() {
                                        sf.boundary_points.push(p);
                                    }
                                    cur_pt = Some(Vector2::new(reader.value().as_f64(), 0.0));
                                }
                                20 => {
                                    if let Some(p) = &mut cur_pt {
                                        p.y = reader.value().as_f64();
                                    }
                                }
                                210 => sf.extrusion_direction.x = reader.value().as_f64(),
                                220 => sf.extrusion_direction.y = reader.value().as_f64(),
                                230 => sf.extrusion_direction.z = reader.value().as_f64(),
                                11 => sf.origin.x = reader.value().as_f64(),
                                21 => sf.origin.y = reader.value().as_f64(),
                                31 => sf.origin.z = reader.value().as_f64(),
                                71 => sf.is_clipping_enabled = reader.value().as_i16() != 0,
                                290 => sf.is_inverted = reader.value().as_bool(),
                                72 => has_front_clip = reader.value().as_i16() != 0,
                                73 => has_back_clip = reader.value().as_i16() != 0,
                                40 => {
                                    let v = reader.value().as_f64();
                                    if has_front_clip && !front_clip_read {
                                        sf.front_clipping_plane = Some(v);
                                        front_clip_read = true;
                                    } else {
                                        matrix_vals.push(v);
                                    }
                                }
                                41 => {
                                    if has_back_clip {
                                        sf.back_clipping_plane = Some(reader.value().as_f64());
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        if xd
                                            .application_registry
                                            .eq_ignore_ascii_case("ACAD_XREC_ROUNDTRIP")
                                        {
                                            let recs = &xd.x_data_record;
                                            for (idx, rec) in recs.iter().enumerate() {
                                                if rec.code == XDataCode::Int16 {
                                                    if let XDataValue::Int16(1410) = rec.value {
                                                        if let Some(next_rec) = recs.get(idx + 1) {
                                                            if let XDataValue::Int16(v) = next_rec.value {
                                                                if v != 0 {
                                                                    sf.is_inverted = true;
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        sf.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(p) = cur_pt.take() {
                            sf.boundary_points.push(p);
                        }
                        if matrix_vals.len() >= 12 {
                            sf.inverse_block_transform.copy_from_slice(&matrix_vals[0..12]);
                        }
                        if matrix_vals.len() >= 24 {
                            sf.block_transform.copy_from_slice(&matrix_vals[12..24]);
                        }
                        let handle = sf.object.handle.clone().unwrap_or_default();
                        let owner = sf.object.owner_handle.clone();
                        let xdict = sf.object.extension_dictionary_handle.clone();
                        let reactors = sf.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::SpatialFilter(sf),
                        });
                        continue;
                    }
                    DxfObjectCode::GROUP => {
                        let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::GROUP);
                        let mut desc = String::new();
                        let mut is_unnamed = false;
                        let mut is_selectable = true;
                        let mut handles = Vec::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => obj.handle = Some(reader.value().as_str().to_string()),
                                330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut obj, None)? {
                                        break;
                                    }
                                }
                                300 => desc = reader.value().as_str().to_string(),
                                70 => is_unnamed = reader.value().as_i16() != 0,
                                71 => is_selectable = reader.value().as_i16() != 0,
                                340 => handles.push(reader.value().as_str().to_string()),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        obj.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let gname = obj
                            .handle
                            .as_deref()
                            .map(str::trim)
                            .filter(|h| !h.is_empty())
                            .map(|h| format!("__PENDING_DEF_{}", h.to_ascii_uppercase()))
                            .unwrap_or_else(|| "*A1".to_string());
                        if let Ok(table) = TableObjectData::new(&gname, DxfObjectCode::GROUP, false) {
                            let mut grp = Group {
                                table,
                                description: desc,
                                is_selectable,
                                is_unnamed,
                                entity_handles: handles,
                            };
                            grp.table.object = obj;
                            doc.groups.insert(grp);
                        }
                        continue;
                    }
                    DxfObjectCode::MLINE_STYLE => {
                        let mut name = String::new();
                        let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::MLINE_STYLE);
                        let mut desc = String::new();
                        let mut flags = MLineStyleFlags::NONE;
                        let mut fill_color = AciColor::BY_LAYER;
                        let mut start_angle = 90.0;
                        let mut end_angle = 90.0;
                        let mut elements = Vec::new();
                        // (element, has_aci_62, has_true_color_420, has_linetype_6)
                        let mut cur_elem: Option<(MLineStyleElement, bool, bool, bool)> = None;
                        let mut in_elements = false;
                        let mut pending_color: Option<(AciColor, bool, bool)> = None;
                        let mut pending_linetype: Option<String> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                2 => name = reader.value().as_str().to_string(),
                                5 => obj.handle = Some(reader.value().as_str().to_string()),
                                330 => obj.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut obj, None)? {
                                        break;
                                    }
                                }
                                3 => desc = reader.value().as_str().to_string(),
                                70 => flags = MLineStyleFlags::from_bits_truncate(reader.value().as_i16()),
                                71 => in_elements = true,
                                62 => {
                                    let c = AciColor::from_cad_index(reader.value().as_i16());
                                    if !in_elements {
                                        if !fill_color.use_true_color {
                                            fill_color = c;
                                        }
                                    } else if let Some((_, ref mut p_aci, p_tc)) = pending_color {
                                        if !*p_aci && !p_tc {
                                            pending_color = Some((c, true, false));
                                        } else {
                                            *p_aci = true;
                                        }
                                    } else if let Some((el, has_aci, has_tc, _)) = &mut cur_elem {
                                        if !*has_aci && !*has_tc {
                                            el.color = c;
                                            *has_aci = true;
                                        } else if *has_tc && !*has_aci {
                                            *has_aci = true;
                                        } else {
                                            pending_color = Some((c, true, false));
                                        }
                                    } else {
                                        pending_color = Some((c, true, false));
                                    }
                                }
                                420 => {
                                    let c = AciColor::from_true_color(reader.value().as_i32());
                                    if !in_elements {
                                        fill_color = c;
                                    } else if let Some((_, p_aci, _)) = pending_color {
                                        pending_color = Some((c, p_aci, true));
                                    } else if let Some((el, _, has_tc, _)) = &mut cur_elem {
                                        if !*has_tc {
                                            el.color = c;
                                            *has_tc = true;
                                        } else {
                                            pending_color = Some((c, false, true));
                                        }
                                    } else {
                                        pending_color = Some((c, false, true));
                                    }
                                }
                                51 => start_angle = reader.value().as_f64(),
                                52 => end_angle = reader.value().as_f64(),
                                49 => {
                                    in_elements = true;
                                    if let Some((el, _, _, _)) = cur_elem.take() {
                                        elements.push(el);
                                    }
                                    let mut el = MLineStyleElement::new(reader.value().as_f64());
                                    let mut has_aci = false;
                                    let mut has_tc = false;
                                    let mut has_lt = false;
                                    if let Some((c, aci, tc)) = pending_color.take() {
                                        el.color = c;
                                        has_aci = aci;
                                        has_tc = tc;
                                    }
                                    if let Some(lt) = pending_linetype.take() {
                                        el.linetype = lt;
                                        has_lt = true;
                                    }
                                    cur_elem = Some((el, has_aci, has_tc, has_lt));
                                }
                                6 => {
                                    let lt = reader.value().as_str().to_string();
                                    if let Some((el, _, _, has_lt)) = &mut cur_elem {
                                        if !*has_lt {
                                            el.linetype = lt;
                                            *has_lt = true;
                                        } else {
                                            pending_linetype = Some(lt);
                                        }
                                    } else {
                                        pending_linetype = Some(lt);
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        obj.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some((el, _, _, _)) = cur_elem {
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
                                ms.table.object = obj;
                                doc.mline_styles.insert(ms);
                            }
                        }
                        continue;
                    }
                    DxfObjectCode::RASTER_VARIABLES => {
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => doc.raster_variables.object.handle = Some(reader.value().as_str().to_string()),
                                330 => doc.raster_variables.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut doc.raster_variables.object, None)? {
                                        break;
                                    }
                                }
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
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        doc.raster_variables.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    "GEODATA" => {
                        let mut geo = DxfGeoData::default();
                        let mut cur_mesh_pt: Option<DxfGeoMeshPoint> = None;
                        let mut cur_mesh_face: Option<DxfGeoMeshFace> = None;
                        let mut in_geodata_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => geo.object.handle = Some(reader.value().as_str().to_string()),
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbGeoData") {
                                        in_geodata_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut geo.object, None)? {
                                        break;
                                    }
                                }
                                90 => geo.version = reader.value().as_i32(),
                                330 => {
                                    let h = reader.value().as_str().to_string();
                                    if in_geodata_subclass {
                                        geo.host_block_handle = Some(h);
                                    } else {
                                        geo.object.owner_handle = Some(h);
                                    }
                                }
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
                                294 => geo.sea_level_correction = reader.value().as_bool(),
                                46 => geo.coordinate_projection_radius = reader.value().as_f64(),
                                301 | 303 => geo.coordinate_system_definition.push_str(reader.value().as_str()),
                                302 => geo.geo_rss_tag = reader.value().as_str().to_string(),
                                305 => geo.observation_from_tag = reader.value().as_str().to_string(),
                                306 => geo.observation_to_tag = reader.value().as_str().to_string(),
                                307 => geo.observation_coverage_tag = reader.value().as_str().to_string(),
                                13 => {
                                    if let Some(pt) = cur_mesh_pt.take() {
                                        geo.mesh_points.push(pt);
                                    }
                                    cur_mesh_pt = Some(DxfGeoMeshPoint {
                                        source_x: reader.value().as_f64(),
                                        ..Default::default()
                                    });
                                }
                                23 => {
                                    if let Some(pt) = &mut cur_mesh_pt {
                                        pt.source_y = reader.value().as_f64();
                                    }
                                }
                                14 => {
                                    if let Some(pt) = &mut cur_mesh_pt {
                                        pt.target_x = reader.value().as_f64();
                                    }
                                }
                                24 => {
                                    if let Some(pt) = &mut cur_mesh_pt {
                                        pt.target_y = reader.value().as_f64();
                                    }
                                }
                                97 => {
                                    if let Some(face) = cur_mesh_face.take() {
                                        geo.mesh_faces.push(face);
                                    }
                                    cur_mesh_face = Some(DxfGeoMeshFace {
                                        index1: reader.value().as_i32(),
                                        ..Default::default()
                                    });
                                }
                                98 => {
                                    if let Some(face) = &mut cur_mesh_face {
                                        face.index2 = reader.value().as_i32();
                                    }
                                }
                                99 => {
                                    if let Some(face) = &mut cur_mesh_face {
                                        face.index3 = reader.value().as_i32();
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        geo.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(pt) = cur_mesh_pt {
                            geo.mesh_points.push(pt);
                        }
                        if let Some(face) = cur_mesh_face {
                            geo.mesh_faces.push(face);
                        }
                        doc.geo_data = Some(geo);
                        continue;
                    }
                    "SUN" => {
                        let mut sun = DxfSun::default();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => sun.object.handle = Some(reader.value().as_str().to_string()),
                                330 => sun.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut sun.object, None)? {
                                        break;
                                    }
                                }
                                90 => sun.version = reader.value().as_i32(),
                                290 => sun.status = reader.value().as_bool(),
                                63 => {
                                    if !sun.color.use_true_color {
                                        sun.color = AciColor::from_cad_index(reader.value().as_i16());
                                    }
                                }
                                421 => sun.color = AciColor::from_true_color(reader.value().as_i32()),
                                40 => sun.intensity = reader.value().as_f64(),
                                291 => sun.shadows = reader.value().as_bool(),
                                91 => sun.julian_day = reader.value().as_i32(),
                                92 => sun.time_milliseconds = reader.value().as_i32(),
                                292 => sun.daylight_savings = reader.value().as_bool(),
                                70 => sun.shadow_type = reader.value().as_i16() as i32,
                                71 => sun.shadow_map_size = reader.value().as_i16(),
                                280 => sun.shadow_softness = reader.value().as_i16(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        sun.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        doc.sun = Some(sun);
                        continue;
                    }
                    "SUNSTUDY" => {
                        let mut ss = DxfStoredSunStudy::default();
                        let mut pending_jd: Option<i32> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => ss.object.handle = Some(reader.value().as_str().to_string()),
                                330 => ss.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut ss.object, None)? {
                                        break;
                                    }
                                }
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
                                97 => ss.raw_hour_flags.push(reader.value().as_i32()),
                                340 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { ss.page_setup = Some(h); }
                                }
                                341 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { ss.text_style_handle = Some(h); }
                                }
                                342 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { ss.view_handle = Some(h); }
                                }
                                343 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { ss.visual_style_handle = Some(h); }
                                }
                                293 => ss.lock_view_viewport = reader.value().as_bool(),
                                74 => ss.shade_plot_type = reader.value().as_i16(),
                                75 => ss.viewports_per_page = reader.value().as_i16() as i32,
                                40 => ss.spacing_between_viewports = reader.value().as_f64(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        ss.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        doc.sun_studies.push(ss);
                        continue;
                    }
                    "MLEADERSTYLE" => {
                        let mut style = DxfMLeaderStyle::default_style();
                        style.table.is_reserved = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => style.table.object.handle = Some(reader.value().as_str().to_string()),
                                330 => style.table.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut style.table.object, None)? {
                                        break;
                                    }
                                }
                                300 => style.description = reader.value().as_str().to_string(),
                                302 => style.default_text = reader.value().as_str().to_string(),
                                170 => {
                                    if let Some(ct) = MLeaderContentType::from_i16(reader.value().as_i16()) {
                                        style.content_type = ct;
                                    }
                                }
                                171 => style.leader_line_weight = i32::from(reader.value().as_i16()),
                                172 => style.draw_leader_order_type = reader.value().as_i16(),
                                173 => style.leader_line_type = reader.value().as_i16(),
                                174 => style.text_left_attachment = reader.value().as_i16(),
                                175 => style.text_angle_type = reader.value().as_i16(),
                                176 => style.text_alignment = reader.value().as_i16(),
                                177 => style.block_connection_type = reader.value().as_i16(),
                                178 => style.text_right_attachment = reader.value().as_i16(),
                                179 => style.text_top_attachment = reader.value().as_i16(),
                                271 => style.text_attachment_direction = Some(reader.value().as_i16()),
                                272 => {
                                    let v = reader.value().as_i16();
                                    style.text_bottom_attachment = v;
                                    style.text_bottom_attachment_272 = Some(v);
                                }
                                273 => {
                                    let v = reader.value().as_i16();
                                    style.text_top_attachment = v;
                                    style.text_top_attachment_273 = Some(v);
                                }
                                90 => style.max_leader_segment_points = reader.value().as_i32(),
                                91 => style.leader_line_color = Self::decode_ac_cm_entity_color(reader.value().as_i32()),
                                92 => style.text_color = Self::decode_ac_cm_entity_color(reader.value().as_i32()),
                                93 => style.block_color = Self::decode_ac_cm_entity_color(reader.value().as_i32()),
                                290 => style.enable_landing = reader.value().as_bool(),
                                291 => style.enable_dogleg = reader.value().as_bool(),
                                292 => style.enable_frame_text = reader.value().as_bool(),
                                293 => style.enable_block_scale = reader.value().as_bool(),
                                294 => style.enable_block_rotation = reader.value().as_bool(),
                                295 => style.overwrite_property_value = reader.value().as_bool(),
                                296 => style.is_annotative = reader.value().as_bool(),
                                297 => style.text_always_left_justify = reader.value().as_bool(),
                                40 => style.first_segment_angle_constraint = reader.value().as_f64(),
                                41 => style.second_segment_angle_constraint = reader.value().as_f64(),
                                42 => style.landing_gap = reader.value().as_f64(),
                                43 => style.dogleg_length = reader.value().as_f64(),
                                44 => style.arrow_size = reader.value().as_f64(),
                                45 => style.text_height = reader.value().as_f64(),
                                46 => style.align_space = reader.value().as_f64(),
                                47 => style.block_scale_x = reader.value().as_f64(),
                                48 => style.block_scale_y = reader.value().as_f64(),
                                49 => style.block_scale_z = reader.value().as_f64(),
                                140 => style.block_rotation = reader.value().as_f64(),
                                142 => style.scale = reader.value().as_f64(),
                                143 => style.break_size = reader.value().as_f64(),
                                340 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { style.leader_linetype_handle = Some(h); }
                                }
                                341 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { style.arrow_head_handle = Some(h); }
                                }
                                342 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { style.text_style_handle = Some(h); }
                                }
                                343 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { style.block_content_handle = Some(h); }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        style.table.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let name = style
                            .table
                            .object
                            .handle
                            .as_deref()
                            .map(str::trim)
                            .filter(|h| !h.is_empty())
                            .map(|h| format!("__PENDING_DEF_{}", h.to_ascii_uppercase()))
                            .unwrap_or_else(|| style.description.clone());
                        if !name.is_empty() {
                            let is_pending = name.starts_with("__PENDING_DEF_");
                            style.table.name = name.clone();
                            style.table.is_reserved = !is_pending
                                && name.eq_ignore_ascii_case(DxfMLeaderStyle::DEFAULT_NAME);
                            doc.mleader_styles.insert(style);
                        }
                        continue;
                    }
                    "TABLESTYLE" => {
                        let mut style = DxfTableStyle::default_style();
                        style.table.is_reserved = false;
                        let mut desc = String::new();
                        let mut cur_row: Option<DxfTableStyleRow> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => style.table.object.handle = Some(reader.value().as_str().to_string()),
                                330 => style.table.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut style.table.object, None)? {
                                        break;
                                    }
                                }
                                3 => desc = reader.value().as_str().to_string(),
                                70 => style.flow_direction = reader.value().as_i16(),
                                40 => style.horizontal_cell_margin = reader.value().as_f64(),
                                41 => style.vertical_cell_margin = reader.value().as_f64(),
                                280 => style.suppress_title = reader.value().as_i16() != 0,
                                281 => style.suppress_header = reader.value().as_i16() != 0,
                                360 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        style.cell_style_map = Some(h.clone());
                                        style.stored_cell_style_map = Some(h);
                                    }
                                }
                                7 => {
                                    if let Some(r) = cur_row.take() {
                                        style.rows.push(r);
                                    }
                                    cur_row = Some(DxfTableStyleRow {
                                        text_style: reader.value().as_str().to_string(),
                                        ..Default::default()
                                    });
                                }
                                140 => {
                                    if let Some(r) = &mut cur_row { r.text_height = reader.value().as_f64(); }
                                }
                                170 => {
                                    if let Some(r) = &mut cur_row { r.alignment = reader.value().as_i16(); }
                                }
                                62 => {
                                    if let Some(r) = &mut cur_row {
                                        r.text_color = Some(AciColor::from_cad_index(reader.value().as_i16()));
                                    }
                                }
                                63 => {
                                    if let Some(r) = &mut cur_row {
                                        r.fill_color = Some(AciColor::from_cad_index(reader.value().as_i16()));
                                    }
                                }
                                283 => {
                                    if let Some(r) = &mut cur_row { r.fill_enabled = reader.value().as_i16() != 0; }
                                }
                                90 => {
                                    if let Some(r) = &mut cur_row { r.data_types.data_type = reader.value().as_i32(); }
                                }
                                91 => {
                                    if let Some(r) = &mut cur_row { r.data_types.unit_type = reader.value().as_i32(); }
                                }
                                c @ 274..=279 => {
                                    if let Some(r) = &mut cur_row {
                                        let v = reader.value().as_i16();
                                        match c - 274 {
                                            0 => r.borders.top.lineweight = v,
                                            1 => r.borders.horizontal_inside.lineweight = v,
                                            2 => r.borders.bottom.lineweight = v,
                                            3 => r.borders.left.lineweight = v,
                                            4 => r.borders.vertical_inside.lineweight = v,
                                            _ => r.borders.right.lineweight = v,
                                        }
                                    }
                                }
                                c @ 284..=289 => {
                                    if let Some(r) = &mut cur_row {
                                        let v = reader.value().as_i16() != 0;
                                        match c - 284 {
                                            0 => r.borders.top.visible = v,
                                            1 => r.borders.horizontal_inside.visible = v,
                                            2 => r.borders.bottom.visible = v,
                                            3 => r.borders.left.visible = v,
                                            4 => r.borders.vertical_inside.visible = v,
                                            _ => r.borders.right.visible = v,
                                        }
                                    }
                                }
                                c @ 64..=69 => {
                                    if let Some(r) = &mut cur_row {
                                        let col = Some(AciColor::from_cad_index(reader.value().as_i16()));
                                        match c - 64 {
                                            0 => r.borders.top.color = col,
                                            1 => r.borders.horizontal_inside.color = col,
                                            2 => r.borders.bottom.color = col,
                                            3 => r.borders.left.color = col,
                                            4 => r.borders.vertical_inside.color = col,
                                            _ => r.borders.right.color = col,
                                        }
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        style.table.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(r) = cur_row {
                            style.rows.push(r);
                        }
                        style.description = desc.clone();
                        let name = style
                            .table
                            .object
                            .handle
                            .as_deref()
                            .map(str::trim)
                            .filter(|h| !h.is_empty())
                            .map(|h| format!("__PENDING_DEF_{}", h.to_ascii_uppercase()))
                            .unwrap_or(desc);
                        if !name.is_empty() {
                            let is_pending = name.starts_with("__PENDING_DEF_");
                            style.table.name = name.clone();
                            style.table.is_reserved = !is_pending
                                && name.eq_ignore_ascii_case(DxfTableStyle::DEFAULT_NAME);
                            doc.table_styles.insert(style);
                        }
                        continue;
                    }
                    "WIPEOUTVARIABLES" => {
                        let mut vars = DxfWipeoutVariables::default();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => vars.object.handle = Some(reader.value().as_str().to_string()),
                                330 => vars.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut vars.object, None)? {
                                        break;
                                    }
                                }
                                70 => vars.display_frame = reader.value().as_i16(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        vars.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(h) = vars.object.handle.clone() {
                            let owner = vars.object.owner_handle.clone();
                            let xdict = vars.object.extension_dictionary_handle.clone();
                            let reactors = vars.object.persistent_reactors.clone();
                            doc.object_database.upsert_loaded(DxfDatabaseRecord {
                                handle: h,
                                owner_handle: owner,
                                extension_dictionary: xdict,
                                persistent_reactors: reactors,
                                payload: DxfDatabaseObjectPayload::WipeoutVariables(vars.clone()),
                            });
                        } else {
                            let _ = doc.object_database.set_wipeout_variables(vars.clone());
                        }
                        doc.wipeout_variables = Some(vars);
                        continue;
                    }
                    "PLOTSETTINGS" => {
                        let mut ps = DxfPlotSettingsObject::default();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => ps.object.handle = Some(reader.value().as_str().to_string()),
                                330 => ps.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut ps.object, None)? {
                                        break;
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        ps.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {
                                    Self::apply_plot_settings_code(reader, &mut ps.settings);
                                    if reader.code() == 1 {
                                        ps.page_setup_name = ps.settings.page_setup_name.clone();
                                    }
                                }
                            }
                        }
                        let handle = ps.object.handle.clone().unwrap_or_default();
                        let owner = ps.object.owner_handle.clone();
                        let xdict = ps.object.extension_dictionary_handle.clone();
                        let reactors = ps.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::PlotSettings(ps),
                        });
                        continue;
                    }
                    "SORTENTSTABLE" => {
                        let mut tbl = DxfSortentsTable::default();
                        let mut handle: Option<String> = None;
                        let mut pending_entity: Option<String> = None;
                        let mut in_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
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
                                100 => {
                                    if reader
                                        .value()
                                        .as_str()
                                        .eq_ignore_ascii_case("AcDbSortentsTable")
                                    {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut tbl.object, None)? {
                                        break;
                                    }
                                }
                                330 => {
                                    let h = reader.value().as_str().to_string();
                                    if !in_subclass && tbl.object.owner_handle.is_none() {
                                        tbl.object.owner_handle = Some(h.clone());
                                        // Also keep as fallback block_record_handle if no subclass 330 follows
                                        tbl.block_record_handle = Some(h);
                                    } else {
                                        tbl.block_record_handle = Some(h);
                                    }
                                }
                                331 => pending_entity = Some(reader.value().as_str().to_string()),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        tbl.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        tbl.object.handle = handle.clone();
                        let owner = tbl
                            .object
                            .owner_handle
                            .clone()
                            .or_else(|| Some(doc.object_database.root_handle().to_string()));
                        let xdict = tbl.object.extension_dictionary_handle.clone();
                        let reactors = tbl.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::SortentsTable(tbl),
                        });
                        continue;
                    }
                    "IDBUFFER" => {
                        let mut buf = DxfIdBuffer::default();
                        let mut handle: Option<String> = None;
                        let mut in_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbIdBuffer") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut buf.object, None)? {
                                        break;
                                    }
                                }
                                330 => {
                                    if in_subclass
                                        || !buf.object_handles.is_empty()
                                        || buf.object.owner_handle.is_some()
                                    {
                                        buf.object_handles.push(reader.value().as_str().to_string());
                                    } else {
                                        buf.object.owner_handle = Some(reader.value().as_str().to_string());
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        buf.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        buf.object.handle = handle.clone();
                        let owner = buf
                            .object
                            .owner_handle
                            .clone()
                            .or_else(|| Some(doc.object_database.root_handle().to_string()));
                        let xdict = buf.object.extension_dictionary_handle.clone();
                        let reactors = buf.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::IdBuffer(buf),
                        });
                        continue;
                    }
                    "FIELD" => {
                        let mut field = DxfStoredField::new("", "");
                        let mut handle: Option<String> = None;
                        let mut in_ac_value = false;
                        let mut saw_field_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    field.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            if in_ac_value {
                                if field.ac_value_tags.len() < DxfStoredField::MAXIMUM_RESULT_PAYLOAD_TAGS {
                                    field
                                        .ac_value_tags
                                        .push((code, reader.value().to_string_value()));
                                }
                                continue;
                            }
                            match code {
                                5 => handle = Some(reader.value().as_str().to_string()),
                                330 => field.object.owner_handle = Some(reader.value().as_str().to_string()),
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbField") {
                                        saw_field_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut field.object, None)? {
                                        break;
                                    }
                                }
                                1 => field.evaluator_id = reader.value().as_str().to_string(),
                                2 => field.field_code.push_str(reader.value().as_str()),
                                3 => field.field_code.push_str(reader.value().as_str()),
                                4 => field.format_string = reader.value().as_str().to_string(),
                                91 => field.evaluation_option = reader.value().as_i32(),
                                92 => field.filing_option = reader.value().as_i32(),
                                94 => field.field_state = reader.value().as_i32(),
                                95 => {
                                    let raw = reader.value().as_i32();
                                    field.eval_status_raw = Some(raw);
                                }
                                96 => field.evaluation_error_code = reader.value().as_i32(),
                                300 => {
                                    field.evaluation_error_message =
                                        reader.value().as_str().to_string();
                                }
                                301 => field.evaluated_text = reader.value().as_str().to_string(),
                                331 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        field.object_ids.push(h);
                                    }
                                }
                                360 => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        field.child_handles.push(h);
                                    }
                                }
                                93 | 6 | 7 | 140 | 302 | 304 if saw_field_subclass => {
                                    in_ac_value = true;
                                    if field.ac_value_tags.len()
                                        < DxfStoredField::MAXIMUM_RESULT_PAYLOAD_TAGS
                                    {
                                        field
                                            .ac_value_tags
                                            .push((code, reader.value().to_string_value()));
                                    }
                                }
                                _ => {}
                            }
                        }
                        field.object.handle = handle.clone();
                        let owner = field
                            .object
                            .owner_handle
                            .clone()
                            .or_else(|| Some(doc.object_database.root_handle().to_string()));
                        let xdict = field.object.extension_dictionary_handle.clone();
                        let reactors = field.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::Field(field),
                        });
                        continue;
                    }
                    DxfObjectCode::LAYOUT => {
                        let mut obj = crate::dxf_object::DxfObject::new(DxfObjectCode::LAYOUT);
                        let mut plot_settings = PlotSettings::default();
                        let mut name = String::new();
                        let mut layout_flags: i16 = 1;
                        let mut tab_order: i16 = 0;
                        let mut ucs_orthographic_type: i16 = 0;
                        let mut block_record_handle: Option<String> = None;
                        let mut viewport_handle: Option<String> = None;
                        let mut ucs_handle: Option<String> = None;
                        let mut base_ucs_handle: Option<String> = None;
                        let mut shade_plot_handle: Option<String> = None;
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
                        let mut in_plot_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            match reader.code() {
                                5 => obj.handle = Some(reader.value().as_str().to_string()),
                                330 if !in_layout_subclass => {
                                    obj.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut obj, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str();
                                    in_layout_subclass = sub.eq_ignore_ascii_case("AcDbLayout");
                                    in_plot_subclass = sub.eq_ignore_ascii_case("AcDbPlotSettings");
                                }
                                _ if in_plot_subclass => {
                                    Self::apply_plot_settings_code(reader, &mut plot_settings);
                                }
                                1 if in_layout_subclass => {
                                    name = reader.value().as_str().to_string();
                                }
                                70 if in_layout_subclass => layout_flags = reader.value().as_i16(),
                                71 if in_layout_subclass => tab_order = reader.value().as_i16(),
                                76 if in_layout_subclass => ucs_orthographic_type = reader.value().as_i16(),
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
                                333 if in_layout_subclass => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { shade_plot_handle = Some(h); }
                                }
                                345 if in_layout_subclass => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { ucs_handle = Some(h); }
                                }
                                346 if in_layout_subclass => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() { base_ucs_handle = Some(h); }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        obj.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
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
                            layout.table.object = obj;
                            layout.plot_settings = plot_settings;
                            layout.layout_flags = layout_flags;
                            layout.tab_order = tab_order;
                            layout.ucs_orthographic_type = ucs_orthographic_type;
                            layout.min_limit = min_limit;
                            layout.max_limit = max_limit;
                            layout.min_extents = min_extents;
                            layout.max_extents = max_extents;
                            layout.base_point = base_point;
                            layout.elevation = elevation;
                            layout.origin = origin;
                            layout.x_axis = x_axis;
                            layout.y_axis = y_axis;
                            layout.associated_block_handle = block_record_handle.clone();
                            layout.viewport_handle = viewport_handle;
                            layout.ucs_handle = ucs_handle;
                            layout.base_ucs_handle = base_ucs_handle;
                            layout.shade_plot_handle = shade_plot_handle;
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
                        let mut seen_cloning_flags = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                reader.set_code5_is_string(false);
                                reader.set_raw_fallback(false);
                                break;
                            }
                            let code = reader.code();
                            if !in_payload {
                                match code {
                                    5 => handle = Some(reader.value().as_str().to_string()),
                                    330 => xr.object.owner_handle = Some(reader.value().as_str().to_string()),
                                    102 => {
                                        if Self::read_application_group(reader, &mut xr.object, None)? {
                                            break;
                                        }
                                    }
                                    280 => {
                                        xr.cloning_flags = reader.value().as_i16();
                                        seen_cloning_flags = true;
                                    }
                                    100 if reader.value().as_str().eq_ignore_ascii_case("AcDbXrecord") => {
                                        in_payload = true;
                                        reader.set_code5_is_string(true);
                                        reader.set_raw_fallback(true);
                                    }
                                    1001 => {
                                        while !reader.is_eof() && reader.code() == 1001 {
                                            let xd = Self::read_xdata(reader)?;
                                            xr.object.add_xdata(xd);
                                        }
                                        if reader.is_eof() || reader.code() == 0 {
                                            break;
                                        }
                                        advance = false;
                                        continue;
                                    }
                                    _ => {}
                                }
                            } else if code == 280 && !seen_cloning_flags && xr.entries.is_empty() {
                                xr.cloning_flags = reader.value().as_i16();
                                seen_cloning_flags = true;
                            } else if code == 1001 {
                                reader.set_code5_is_string(false);
                                reader.set_raw_fallback(false);
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    xr.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                reader.set_code5_is_string(true);
                                reader.set_raw_fallback(true);
                                advance = false;
                                continue;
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
                        reader.set_raw_fallback(false);
                        xr.object.handle = handle.clone();
                        let owner = xr
                            .object
                            .owner_handle
                            .clone()
                            .or_else(|| Some(doc.object_database.root_handle().to_string()));
                        let xdict = xr.object.extension_dictionary_handle.clone();
                        let reactors = xr.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::XRecord(xr),
                        });
                        continue;
                    }
                    "SPATIAL_INDEX" => {
                        let mut si = DxfSpatialIndex::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => si.object.handle = Some(reader.value().as_str().to_string()),
                                330 => si.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut si.object, None)? {
                                        break;
                                    }
                                }
                                40 => si.timestamp = reader.value().as_f64(),
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        si.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let handle = si.object.handle.clone().unwrap_or_default();
                        let owner = si.object.owner_handle.clone();
                        let xdict = si.object.extension_dictionary_handle.clone();
                        let reactors = si.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::SpatialIndex(si),
                        });
                        continue;
                    }
                    "LAYER_INDEX" => {
                        let mut li = DxfLayerIndex::default();
                        let mut pending_layer: Option<String> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => li.object.handle = Some(reader.value().as_str().to_string()),
                                330 => li.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut li.object, None)? {
                                        break;
                                    }
                                }
                                40 => li.timestamp = reader.value().as_f64(),
                                8 => {
                                    if let Some(prev) = pending_layer.take() {
                                        li.entries.push((prev, 0));
                                    }
                                    pending_layer = Some(reader.value().as_str().to_string());
                                }
                                90 => {
                                    let cnt = reader.value().as_i32();
                                    if let Some(layer_name) = pending_layer.take() {
                                        li.entries.push((layer_name, cnt));
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        li.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(prev) = pending_layer.take() {
                            li.entries.push((prev, 0));
                        }
                        let handle = li.object.handle.clone().unwrap_or_default();
                        let owner = li.object.owner_handle.clone();
                        let xdict = li.object.extension_dictionary_handle.clone();
                        let reactors = li.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::LayerIndex(li),
                        });
                        continue;
                    }
                    "LIGHTLIST" => {
                        let mut ll = DxfLightList::new();
                        let mut handle: Option<String> = None;
                        let mut in_subclass = false;
                        let mut seen_version = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 if !in_subclass && handle.is_none() => {
                                    handle = Some(reader.value().as_str().to_string());
                                }
                                5 if in_subclass => {
                                    let lh = reader.value().as_str().trim().to_string();
                                    if !lh.is_empty() {
                                        ll.entries.push(DxfLightListEntry {
                                            light_handle: lh,
                                            light_name: String::new(),
                                        });
                                    }
                                }
                                1 if in_subclass => {
                                    if let Some(last) = ll.entries.last_mut() {
                                        last.light_name = reader.value().as_str().to_string();
                                    }
                                }
                                330 if !in_subclass => {
                                    ll.object.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbLightList") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut ll.object, None)? {
                                        break;
                                    }
                                }
                                90 if in_subclass && !seen_version => {
                                    ll.version = reader.value().as_i32();
                                    seen_version = true;
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        ll.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        ll.object.handle = handle.clone();
                        let owner = ll.object.owner_handle.clone();
                        let xdict = ll.object.extension_dictionary_handle.clone();
                        let reactors = ll.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::LightList(ll),
                        });
                        continue;
                    }
                    "SECTIONSETTINGS" | "SECTION_SETTINGS" => {
                        let mut ss = DxfSectionSettings::default();
                        let mut in_subclass = false;
                        let mut cur_type: Option<DxfSectionTypeSettings> = None;
                        let mut cur_geom: Option<DxfSectionGeometrySettings> = None;
                        let mut geom_marker_seen_in_type = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            let code = reader.code();
                            match code {
                                5 if !in_subclass => {
                                    ss.object.handle = Some(reader.value().as_str().to_string());
                                }
                                330 if !in_subclass => {
                                    ss.object.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbSectionSettings") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut ss.object, None)? {
                                        break;
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        ss.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                1 if cur_geom.is_none()
                                    && reader.value().as_str() == "SectionTypeSettings" =>
                                {
                                    if let Some(mut ts) = cur_type.take() {
                                        if let Some(g) = cur_geom.take() {
                                            ts.geometry_settings.push(g);
                                        }
                                        ss.type_settings.push(ts);
                                    }
                                    cur_type = Some(DxfSectionTypeSettings::default());
                                    geom_marker_seen_in_type = false;
                                }
                                2 if cur_type.is_some()
                                    && cur_geom.is_none()
                                    && reader.value().as_str() == "SectionGeometrySettings" =>
                                {
                                    if geom_marker_seen_in_type {
                                        if let Some(ts) = &mut cur_type {
                                            ts.repeat_geometry_markers = true;
                                        }
                                    }
                                    geom_marker_seen_in_type = true;
                                    cur_geom = Some(DxfSectionGeometrySettings::default());
                                }
                                3 if reader.value().as_str() == "SectionGeometrySettingsEnd" => {
                                    if let (Some(ts), Some(g)) = (&mut cur_type, cur_geom.take()) {
                                        ts.geometry_settings.push(g);
                                    }
                                }
                                3 if reader.value().as_str() == "SectionTypeSettingsEnd" => {
                                    if let Some(mut ts) = cur_type.take() {
                                        if let Some(g) = cur_geom.take() {
                                            ts.geometry_settings.push(g);
                                        }
                                        ss.type_settings.push(ts);
                                    }
                                    geom_marker_seen_in_type = false;
                                }
                                _ => {
                                    if let Some(g) = &mut cur_geom {
                                        match code {
                                            90 => g.section_type = reader.value().as_i32(),
                                            91 => {
                                                let v = reader.value().as_i32();
                                                g.geometry_type = v;
                                                g.geometry_value = v;
                                            }
                                            92 => {
                                                let fl = reader.value().as_i32();
                                                g.flags = fl;
                                                g.visible = (fl & 1) != 0;
                                            }
                                            62 | 63 => {
                                                g.color_code = i32::from(code);
                                                g.color_index = reader.value().as_i16();
                                            }
                                            8 => {
                                                let s = reader.value().as_str().to_string();
                                                g.layer = s.clone();
                                                g.layer_name = s;
                                            }
                                            6 => {
                                                let s = reader.value().as_str().to_string();
                                                g.linetype = s.clone();
                                                g.linetype_name = s;
                                            }
                                            40 => g.linetype_scale = reader.value().as_f64(),
                                            1 => g.plot_style_name = reader.value().as_str().to_string(),
                                            370 => g.lineweight = reader.value().as_i16(),
                                            70 => g.face_transparency = i32::from(reader.value().as_i16()),
                                            71 => g.edge_transparency = i32::from(reader.value().as_i16()),
                                            72 => g.hatch_pattern_type = i32::from(reader.value().as_i16()),
                                            2 => {
                                                let s = reader.value().as_str().to_string();
                                                g.hatch_pattern = s.clone();
                                                g.hatch_pattern_name = s;
                                            }
                                            41 => g.hatch_angle = reader.value().as_f64(),
                                            42 => g.hatch_scale = reader.value().as_f64(),
                                            43 => g.hatch_spacing = reader.value().as_f64(),
                                            _ => {}
                                        }
                                    } else if let Some(ts) = &mut cur_type {
                                        match code {
                                            90 if geom_marker_seen_in_type => {
                                                // Implicit next geometry entry when SectionGeometrySettings marker wasn't repeated
                                                cur_geom = Some(DxfSectionGeometrySettings {
                                                    section_type: reader.value().as_i32(),
                                                    ..Default::default()
                                                });
                                            }
                                            90 => ts.section_type = reader.value().as_i32(),
                                            91 => {
                                                let v = reader.value().as_i32();
                                                ts.generation_options = v;
                                                ts.is_generation_option = v != 0;
                                            }
                                            330 => {
                                                let h = reader.value().as_str().trim().to_string();
                                                if !h.is_empty() && h != "0" {
                                                    ts.source_objects.push(h);
                                                }
                                            }
                                            331 => {
                                                let h = reader.value().as_str().trim().to_string();
                                                if !h.is_empty() && h != "0" {
                                                    ts.destination_block_handle = Some(h);
                                                }
                                            }
                                            1 => ts.destination_file_name = reader.value().as_str().to_string(),
                                            _ => {}
                                        }
                                    } else if in_subclass {
                                        match code {
                                            90 => ss.current_section_type = reader.value().as_i32(),
                                            91 => ss.generation_settings_count = reader.value().as_i32(),
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(mut ts) = cur_type.take() {
                            if let Some(g) = cur_geom.take() {
                                ts.geometry_settings.push(g);
                            }
                            ss.type_settings.push(ts);
                        }
                        if !ss.type_settings.is_empty() {
                            ss.generation_settings_count = ss.type_settings.len() as i32;
                        }
                        let handle = ss.object.handle.clone().unwrap_or_default();
                        let owner = ss.object.owner_handle.clone();
                        let xdict = ss.object.extension_dictionary_handle.clone();
                        let reactors = ss.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::SectionSettings(ss),
                        });
                        continue;
                    }
                    "SECTIONMANAGER" | "SECTION_MANAGER" => {
                        let mut sm = DxfStoredSectionManager::default();
                        sm.object.code_name = obj_type.clone();
                        let mut in_subclass = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            let code = reader.code();
                            match code {
                                5 if !in_subclass => {
                                    sm.object.handle = Some(reader.value().as_str().to_string());
                                }
                                330 if !in_subclass => {
                                    sm.object.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbSectionManager") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut sm.object, None)? {
                                        break;
                                    }
                                }
                                70 if in_subclass => {
                                    sm.requires_full_update = reader.value().as_i16() != 0;
                                }
                                330 if in_subclass => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() && h != "0" {
                                        sm.section_handles.push(h);
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        sm.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let handle = sm.object.handle.clone().unwrap_or_default();
                        let owner = sm.object.owner_handle.clone();
                        let xdict = sm.object.extension_dictionary_handle.clone();
                        let reactors = sm.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::SectionManager(sm),
                        });
                        continue;
                    }
                    "DATATABLE" => {
                        let mut dt = DxfDataTable::default();
                        let mut in_subclass = false;
                        let mut cur_col: Option<DxfDataTableColumn> = None;
                        let mut pending_pt: Option<Vector3> = None;
                        let flush_pt = |col: &mut Option<DxfDataTableColumn>,
                                        pt: &mut Option<Vector3>| {
                            if let (Some(c), Some(p)) = (col.as_mut(), pt.take()) {
                                c.cells.push(DxfDataTableCell::Point3D(p));
                            }
                        };
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            let code = reader.code();
                            match code {
                                5 if !in_subclass => {
                                    dt.object.handle = Some(reader.value().as_str().to_string());
                                }
                                330 if !in_subclass => {
                                    dt.object.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbDataTable") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut dt.object, None)? {
                                        break;
                                    }
                                }
                                70 if in_subclass => dt.version = reader.value().as_i16(),
                                91 if in_subclass => {
                                    dt.row_count = reader.value().as_i32().max(0) as usize;
                                }
                                1 if in_subclass => dt.name = reader.value().as_str().to_string(),
                                92 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = cur_col.take() {
                                        dt.columns.push(col);
                                    }
                                    cur_col = Some(DxfDataTableColumn {
                                        name: String::new(),
                                        column_type: reader.value().as_i32(),
                                        cells: Vec::new(),
                                    });
                                }
                                2 if in_subclass => {
                                    if let Some(col) = &mut cur_col {
                                        col.name = reader.value().as_str().to_string();
                                    }
                                }
                                71 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = &mut cur_col {
                                        col.cells.push(DxfDataTableCell::Bool(
                                            reader.value().as_i16() != 0,
                                        ));
                                    }
                                }
                                93 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = &mut cur_col {
                                        col.cells.push(DxfDataTableCell::Int32(
                                            reader.value().as_i32(),
                                        ));
                                    }
                                }
                                40 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = &mut cur_col {
                                        col.cells.push(DxfDataTableCell::Double(
                                            reader.value().as_f64(),
                                        ));
                                    }
                                }
                                3 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = &mut cur_col {
                                        col.cells.push(DxfDataTableCell::String(
                                            reader.value().as_str().to_string(),
                                        ));
                                    }
                                }
                                10 | 11 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    pending_pt = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                                }
                                20 | 21 if in_subclass => {
                                    if let Some(p) = &mut pending_pt {
                                        p.y = reader.value().as_f64();
                                    }
                                }
                                30 | 31 if in_subclass => {
                                    if let Some(p) = &mut pending_pt {
                                        p.z = reader.value().as_f64();
                                    }
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                }
                                330 | 331 | 340 | 350 | 360 if in_subclass => {
                                    flush_pt(&mut cur_col, &mut pending_pt);
                                    if let Some(col) = &mut cur_col {
                                        col.cells.push(DxfDataTableCell::ObjectHandle(
                                            reader.value().as_str().to_string(),
                                        ));
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        dt.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        flush_pt(&mut cur_col, &mut pending_pt);
                        if let Some(col) = cur_col.take() {
                            dt.columns.push(col);
                        }
                        if dt.row_count == 0 {
                            dt.row_count = dt.columns.first().map_or(0, |c| c.cells.len());
                        }
                        let handle = dt.object.handle.clone().unwrap_or_default();
                        let owner = dt.object.owner_handle.clone();
                        let xdict = dt.object.extension_dictionary_handle.clone();
                        let reactors = dt.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::DataTable(dt),
                        });
                        continue;
                    }
                    "VBA_PROJECT" => {
                        let mut vp = DxfVbaProject::new();
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            match reader.code() {
                                5 => vp.object.handle = Some(reader.value().as_str().to_string()),
                                330 => vp.object.owner_handle = Some(reader.value().as_str().to_string()),
                                102 => {
                                    if Self::read_application_group(reader, &mut vp.object, None)? {
                                        break;
                                    }
                                }
                                310 => {
                                    let b = reader.value().as_bytes();
                                    if !b.is_empty() {
                                        vp.data.extend_from_slice(b);
                                    } else if let Some(dec) = decode_hex(reader.value().as_str()) {
                                        vp.data.extend_from_slice(&dec);
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        vp.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let handle = vp.object.handle.clone().unwrap_or_default();
                        let owner = vp.object.owner_handle.clone();
                        let xdict = vp.object.extension_dictionary_handle.clone();
                        let reactors = vp.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::VbaProject(vp),
                        });
                        continue;
                    }
                    "DIMASSOC" => {
                        let mut da = DxfStoredDimAssoc::default();
                        let mut in_subclass = false;
                        let mut cur_ref: Option<DimAssocOsnapPointRef> = None;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 { break; }
                            let code = reader.code();
                            match code {
                                5 if !in_subclass => {
                                    da.object.handle = Some(reader.value().as_str().to_string());
                                }
                                330 if !in_subclass => {
                                    da.object.owner_handle = Some(reader.value().as_str().to_string());
                                }
                                100 => {
                                    if reader.value().as_str().eq_ignore_ascii_case("AcDbDimAssoc") {
                                        in_subclass = true;
                                    }
                                }
                                102 => {
                                    if Self::read_application_group(reader, &mut da.object, None)? {
                                        break;
                                    }
                                }
                                330 if in_subclass && cur_ref.is_none() => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() && h != "0" {
                                        da.dimension_handle = Some(h);
                                    }
                                }
                                90 if in_subclass && cur_ref.is_none() => {
                                    da.associativity_flags = reader.value().as_i32();
                                }
                                70 if in_subclass && cur_ref.is_none() => {
                                    da.trans_space = reader.value().as_i16() != 0;
                                }
                                71 if in_subclass && cur_ref.is_none() => {
                                    da.rotated_dim_type = reader.value().as_i16();
                                }
                                1 if in_subclass
                                    && reader
                                        .value()
                                        .as_str()
                                        .eq_ignore_ascii_case("AcDbOsnapPointRef") =>
                                {
                                    if let Some(r) = cur_ref.take() {
                                        da.point_refs.push(r);
                                    }
                                    cur_ref = Some(DimAssocOsnapPointRef::default());
                                }
                                72 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.osnap_type = reader.value().as_i16();
                                    }
                                }
                                331 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        let h = reader.value().as_str().trim().to_string();
                                        if !h.is_empty() && h != "0" {
                                            r.main_entity_handle = Some(h);
                                        }
                                    }
                                }
                                73 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.subentity_type = reader.value().as_i16();
                                    }
                                }
                                91 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.gs_marker = reader.value().as_i32();
                                    }
                                }
                                10 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.osnap_point.x = reader.value().as_f64();
                                    }
                                }
                                20 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.osnap_point.y = reader.value().as_f64();
                                    }
                                }
                                30 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.osnap_point.z = reader.value().as_f64();
                                    }
                                }
                                40 if cur_ref.is_some() => {
                                    if let Some(r) = &mut cur_ref {
                                        r.near_param = reader.value().as_f64();
                                    }
                                }
                                1001 => {
                                    while !reader.is_eof() && reader.code() == 1001 {
                                        let xd = Self::read_xdata(reader)?;
                                        da.object.add_xdata(xd);
                                    }
                                    if reader.is_eof() || reader.code() == 0 {
                                        break;
                                    }
                                    advance = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if let Some(r) = cur_ref.take() {
                            da.point_refs.push(r);
                        }
                        let handle = da.object.handle.clone().unwrap_or_default();
                        let owner = da.object.owner_handle.clone();
                        let xdict = da.object.extension_dictionary_handle.clone();
                        let reactors = da.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::DimAssoc(da),
                        });
                        continue;
                    }
                    "LAYER_FILTER" => {
                        let mut lf = DxfLayerFilter::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_filter = false;
                        let mut seen_layer_filter = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    lf.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if lf.object.handle.is_none() => {
                                    lf.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && lf.object.owner_handle.is_none() => {
                                    lf.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut lf.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbFilter") && !seen_filter {
                                        seen_filter = true;
                                    } else if sub.eq_ignore_ascii_case("AcDbLayerFilter")
                                        && !seen_layer_filter
                                    {
                                        seen_layer_filter = true;
                                    } else {
                                        lf.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                8 if cur_sub.is_empty()
                                    || cur_sub.eq_ignore_ascii_case("AcDbLayerFilter") =>
                                {
                                    lf.layer_names.push(reader.value().as_str().to_string());
                                }
                                _ => lf
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = lf.object.handle.clone().unwrap_or_default();
                        let owner = lf.object.owner_handle.clone();
                        let xdict = lf.object.extension_dictionary_handle.clone();
                        let reactors = lf.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::LayerFilter(lf),
                        });
                        continue;
                    }
                    "OBJECT_PTR" => {
                        let mut op = DxfObjectPtr::new();
                        let mut enabled_code5 = false;
                        let mut in_sub = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    op.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if op.object.handle.is_none() => {
                                    op.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if !in_sub && op.object.owner_handle.is_none() => {
                                    op.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if !in_sub => {
                                    if Self::read_application_group(reader, &mut op.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    in_sub = true;
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    op.extra_tags
                                        .push(IoDxfTag::new(code, reader.value().clone()));
                                }
                                _ => op
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = op.object.handle.clone().unwrap_or_default();
                        let owner = op.object.owner_handle.clone();
                        let xdict = op.object.extension_dictionary_handle.clone();
                        let reactors = op.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::ObjectPtr(op),
                        });
                        continue;
                    }
                    "CELLSTYLEMAP" => {
                        let mut csm = DxfCellStyleMap::new();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_sub = false;
                        let mut saw_count = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    csm.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if csm.object.handle.is_none() => {
                                    csm.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && csm.object.owner_handle.is_none() => {
                                    csm.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut csm.object, None)?
                                    {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbCellStyleMap") && !seen_sub {
                                        seen_sub = true;
                                    } else {
                                        csm.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                90 if (cur_sub.is_empty()
                                    || cur_sub.eq_ignore_ascii_case("AcDbCellStyleMap"))
                                    && !saw_count =>
                                {
                                    csm.cell_style_count = reader.value().as_i32();
                                    saw_count = true;
                                }
                                _ => csm
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = csm.object.handle.clone().unwrap_or_default();
                        let owner = csm.object.owner_handle.clone();
                        let xdict = csm.object.extension_dictionary_handle.clone();
                        let reactors = csm.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::CellStyleMap(csm),
                        });
                        continue;
                    }
                    "TABLECONTENT" => {
                        let mut tc = DxfTableContent::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_linked_data = false;
                        let mut seen_name = false;
                        let mut seen_desc = false;
                        let mut seen_style = false;
                        let mut pending_tc_marker = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    tc.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if tc.object.handle.is_none() => {
                                    tc.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && tc.object.owner_handle.is_none() => {
                                    tc.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut tc.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbLinkedData")
                                        && !seen_linked_data
                                    {
                                        seen_linked_data = true;
                                    } else if sub.eq_ignore_ascii_case("AcDbTableContent") {
                                        pending_tc_marker = true;
                                    } else {
                                        if pending_tc_marker {
                                            tc.extra_tags.push(IoDxfTag::string(
                                                100,
                                                "AcDbTableContent",
                                            ));
                                            pending_tc_marker = false;
                                        }
                                        tc.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                1 if cur_sub.eq_ignore_ascii_case("AcDbLinkedData")
                                    && !seen_name =>
                                {
                                    tc.name = reader.value().as_str().to_string();
                                    seen_name = true;
                                }
                                300 if cur_sub.eq_ignore_ascii_case("AcDbLinkedData")
                                    && !seen_desc =>
                                {
                                    tc.description = reader.value().as_str().to_string();
                                    seen_desc = true;
                                }
                                340 if cur_sub.eq_ignore_ascii_case("AcDbTableContent")
                                    && !seen_style =>
                                {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        tc.table_style_handle = Some(h);
                                    }
                                    seen_style = true;
                                }
                                _ => {
                                    if pending_tc_marker {
                                        tc.extra_tags
                                            .push(IoDxfTag::string(100, "AcDbTableContent"));
                                        pending_tc_marker = false;
                                    }
                                    tc.extra_tags
                                        .push(IoDxfTag::new(code, reader.value().clone()));
                                }
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = tc.object.handle.clone().unwrap_or_default();
                        let owner = tc.object.owner_handle.clone();
                        let xdict = tc.object.extension_dictionary_handle.clone();
                        let reactors = tc.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::TableContent(tc),
                        });
                        continue;
                    }
                    "TABLEGEOMETRY" => {
                        let mut tg = DxfTableGeometry::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_sub = false;
                        let mut saw_rows = false;
                        let mut saw_cols = false;
                        let mut saw_cells = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    tg.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if tg.object.handle.is_none() => {
                                    tg.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && tg.object.owner_handle.is_none() => {
                                    tg.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut tg.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbTableGeometry") && !seen_sub {
                                        seen_sub = true;
                                    } else {
                                        tg.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                90 if (cur_sub.is_empty()
                                    || cur_sub.eq_ignore_ascii_case("AcDbTableGeometry"))
                                    && !saw_rows =>
                                {
                                    tg.num_rows = reader.value().as_i32();
                                    saw_rows = true;
                                }
                                91 if (cur_sub.is_empty()
                                    || cur_sub.eq_ignore_ascii_case("AcDbTableGeometry"))
                                    && !saw_cols =>
                                {
                                    tg.num_columns = reader.value().as_i32();
                                    saw_cols = true;
                                }
                                92 if (cur_sub.is_empty()
                                    || cur_sub.eq_ignore_ascii_case("AcDbTableGeometry"))
                                    && !saw_cells =>
                                {
                                    tg.num_cells = reader.value().as_i32();
                                    saw_cells = true;
                                }
                                _ => tg
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = tg.object.handle.clone().unwrap_or_default();
                        let owner = tg.object.owner_handle.clone();
                        let xdict = tg.object.extension_dictionary_handle.clone();
                        let reactors = tg.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::TableGeometry(tg),
                        });
                        continue;
                    }
                    "FIELDLIST" => {
                        let mut fl = DxfFieldList::new();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_id_set = false;
                        let mut seen_field_list = false;
                        let mut saw_flags = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    fl.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            match code {
                                5 if fl.object.handle.is_none() => {
                                    fl.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && fl.object.owner_handle.is_none() => {
                                    fl.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut fl.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbIdSet") && !seen_id_set {
                                        seen_id_set = true;
                                    } else if sub.eq_ignore_ascii_case("AcDbFieldList")
                                        && !seen_field_list
                                    {
                                        seen_field_list = true;
                                    } else {
                                        fl.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                90 if cur_sub.eq_ignore_ascii_case("AcDbIdSet") && !saw_flags => {
                                    fl.flags = reader.value().as_i32();
                                    saw_flags = true;
                                }
                                330 if cur_sub.eq_ignore_ascii_case("AcDbIdSet") => {
                                    let h = reader.value().as_str().trim().to_string();
                                    if !h.is_empty() {
                                        fl.field_handles.push(h);
                                    }
                                }
                                _ => fl
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = fl.object.handle.clone().unwrap_or_default();
                        let owner = fl.object.owner_handle.clone();
                        let xdict = fl.object.extension_dictionary_handle.clone();
                        let reactors = fl.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::FieldList(fl),
                        });
                        continue;
                    }
                    "SCALE" => {
                        let mut sc = DxfScale::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_sub = false;
                        let mut saw_flags = false;
                        let mut saw_name = false;
                        let mut saw_paper = false;
                        let mut saw_drawing = false;
                        let mut saw_unit = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    sc.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            let in_scale_sub =
                                cur_sub.is_empty() || cur_sub.eq_ignore_ascii_case("AcDbScale");
                            match code {
                                5 if sc.object.handle.is_none() => {
                                    sc.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && sc.object.owner_handle.is_none() => {
                                    sc.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut sc.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbScale") && !seen_sub {
                                        seen_sub = true;
                                    } else {
                                        sc.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                70 if in_scale_sub && !saw_flags => {
                                    sc.flags = reader.value().as_i16();
                                    saw_flags = true;
                                }
                                300 if in_scale_sub && !saw_name => {
                                    sc.name = reader.value().as_str().to_string();
                                    saw_name = true;
                                }
                                140 if in_scale_sub && !saw_paper => {
                                    sc.paper_units = reader.value().as_f64();
                                    saw_paper = true;
                                }
                                141 if in_scale_sub && !saw_drawing => {
                                    sc.drawing_units = reader.value().as_f64();
                                    saw_drawing = true;
                                }
                                290 if in_scale_sub && !saw_unit => {
                                    sc.is_unit_scale = reader.value().as_bool();
                                    saw_unit = true;
                                }
                                _ => sc
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = sc.object.handle.clone().unwrap_or_default();
                        let owner = sc.object.owner_handle.clone();
                        let xdict = sc.object.extension_dictionary_handle.clone();
                        let reactors = sc.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::Scale(sc),
                        });
                        continue;
                    }
                    "MATERIAL" => {
                        let mut mat = DxfMaterial::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_sub = false;
                        let mut saw_name = false;
                        let mut saw_desc = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    mat.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            let in_mat_sub =
                                cur_sub.is_empty() || cur_sub.eq_ignore_ascii_case("AcDbMaterial");
                            match code {
                                5 if mat.object.handle.is_none() => {
                                    mat.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && mat.object.owner_handle.is_none() => {
                                    mat.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut mat.object, None)?
                                    {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbMaterial") && !seen_sub {
                                        seen_sub = true;
                                    } else {
                                        mat.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                1 if in_mat_sub && !saw_name => {
                                    mat.name = reader.value().as_str().to_string();
                                    saw_name = true;
                                }
                                2 if in_mat_sub && !saw_desc => {
                                    mat.description = reader.value().as_str().to_string();
                                    saw_desc = true;
                                }
                                70 if in_mat_sub && mat.ambient_color_method.is_none() => {
                                    mat.ambient_color_method = Some(reader.value().as_i16());
                                }
                                40 if in_mat_sub && mat.ambient_color_factor.is_none() => {
                                    mat.ambient_color_factor = Some(reader.value().as_f64());
                                }
                                90 if in_mat_sub && mat.ambient_color_value.is_none() => {
                                    mat.ambient_color_value = Some(reader.value().as_i32());
                                }
                                71 if in_mat_sub && mat.diffuse_color_method.is_none() => {
                                    mat.diffuse_color_method = Some(reader.value().as_i16());
                                }
                                41 if in_mat_sub && mat.diffuse_color_factor.is_none() => {
                                    mat.diffuse_color_factor = Some(reader.value().as_f64());
                                }
                                91 if in_mat_sub && mat.diffuse_color_value.is_none() => {
                                    mat.diffuse_color_value = Some(reader.value().as_i32());
                                }
                                140 if in_mat_sub && mat.opacity_percent.is_none() => {
                                    mat.opacity_percent = Some(reader.value().as_f64());
                                }
                                _ => mat
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = mat.object.handle.clone().unwrap_or_default();
                        let owner = mat.object.owner_handle.clone();
                        let xdict = mat.object.extension_dictionary_handle.clone();
                        let reactors = mat.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::Material(mat),
                        });
                        continue;
                    }
                    "VISUALSTYLE" => {
                        let mut vs = DxfVisualStyle::default();
                        let mut enabled_code5 = false;
                        let mut cur_sub = String::new();
                        let mut seen_sub = false;
                        let mut saw_desc = false;
                        let mut saw_type = false;
                        let mut saw_internal = false;
                        let mut advance = true;
                        while !advance || reader.next()? {
                            advance = true;
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 1001 {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_xdata(reader)?;
                                    vs.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            let in_vs_sub = cur_sub.is_empty()
                                || cur_sub.eq_ignore_ascii_case("AcDbVisualStyle");
                            match code {
                                5 if vs.object.handle.is_none() => {
                                    vs.object.handle = Some(reader.value().as_str().to_string());
                                    reader.set_code5_is_string(true);
                                    enabled_code5 = true;
                                }
                                330 if cur_sub.is_empty() && vs.object.owner_handle.is_none() => {
                                    vs.object.owner_handle =
                                        Some(reader.value().as_str().to_string());
                                }
                                102 if cur_sub.is_empty() => {
                                    if Self::read_application_group(reader, &mut vs.object, None)? {
                                        break;
                                    }
                                }
                                100 => {
                                    let sub = reader.value().as_str().to_string();
                                    if !enabled_code5 {
                                        reader.set_code5_is_string(true);
                                        enabled_code5 = true;
                                    }
                                    cur_sub = sub.clone();
                                    if sub.eq_ignore_ascii_case("AcDbVisualStyle") && !seen_sub {
                                        seen_sub = true;
                                    } else {
                                        vs.extra_tags
                                            .push(IoDxfTag::new(code, reader.value().clone()));
                                    }
                                }
                                2 if in_vs_sub && !saw_desc => {
                                    vs.description = reader.value().as_str().to_string();
                                    saw_desc = true;
                                }
                                70 if in_vs_sub && !saw_type => {
                                    vs.style_type = reader.value().as_i16();
                                    saw_type = true;
                                }
                                71 if in_vs_sub && vs.face_lighting_model.is_none() => {
                                    vs.face_lighting_model = Some(reader.value().as_i16());
                                }
                                72 if in_vs_sub && vs.face_lighting_quality.is_none() => {
                                    vs.face_lighting_quality = Some(reader.value().as_i16());
                                }
                                73 if in_vs_sub && vs.face_color_mode.is_none() => {
                                    vs.face_color_mode = Some(reader.value().as_i16());
                                }
                                40 if in_vs_sub && vs.face_opacity.is_none() => {
                                    vs.face_opacity = Some(reader.value().as_f64());
                                }
                                291 if in_vs_sub && !saw_internal => {
                                    vs.is_internal_only = reader.value().as_bool();
                                    saw_internal = true;
                                }
                                _ => vs
                                    .extra_tags
                                    .push(IoDxfTag::new(code, reader.value().clone())),
                            }
                        }
                        if enabled_code5 {
                            reader.set_code5_is_string(false);
                        }
                        let handle = vs.object.handle.clone().unwrap_or_default();
                        let owner = vs.object.owner_handle.clone();
                        let xdict = vs.object.extension_dictionary_handle.clone();
                        let reactors = vs.object.persistent_reactors.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle,
                            owner_handle: owner,
                            extension_dictionary: xdict,
                            persistent_reactors: reactors,
                            payload: DxfDatabaseObjectPayload::VisualStyle(vs),
                        });
                        continue;
                    }
                    _ => {
                        // Preserve unrecognized / application-specific OBJECTS records
                        // (including IMAGEDEF_REACTOR, ACAMGFILTERDAT, MATERIAL, VISUALSTYLE, etc.)
                        // losslessly as DxfOpaqueObject inside doc.object_database.
                        let mut handle: Option<String> = None;
                        let mut owner_handle: Option<String> = None;
                        let mut tags: Vec<IoDxfTag> = Vec::new();
                        let mut in_group_102 = false;
                        let mut enabled_code5_string = false;
                        while reader.next()? {
                            if reader.code() == 0 {
                                break;
                            }
                            let code = reader.code();
                            if code == 102 {
                                let s = reader.value().as_str();
                                if s.starts_with('{') {
                                    in_group_102 = true;
                                } else if s == "}" {
                                    in_group_102 = false;
                                }
                            } else if code == 5 && handle.is_none() {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    handle = Some(h);
                                }
                                if !enabled_code5_string {
                                    reader.set_code5_is_string(true);
                                    enabled_code5_string = true;
                                }
                            } else if code == 100 && !enabled_code5_string {
                                reader.set_code5_is_string(true);
                                enabled_code5_string = true;
                            } else if code == 330 && !in_group_102 && owner_handle.is_none() {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    owner_handle = Some(h);
                                }
                            }
                            tags.push(IoDxfTag::new(code, reader.value().clone()));
                        }
                        if enabled_code5_string {
                            reader.set_code5_is_string(false);
                        }
                        let mut opaque = DxfOpaqueObject::new(obj_type, tags);
                        opaque.object.handle = handle.clone();
                        opaque.object.owner_handle = owner_handle.clone();
                        doc.object_database.upsert_loaded(DxfDatabaseRecord {
                            handle: handle.unwrap_or_default(),
                            owner_handle,
                            extension_dictionary: None,
                            persistent_reactors: Vec::new(),
                            payload: DxfDatabaseObjectPayload::Opaque(opaque),
                        });
                        continue;
                    }
                }
            }
            if !reader.next()? {
                break;
            }
        }
        // Post-pass: resolve dictionary-derived names for objects from their owning root subdictionary
        // (falling back to global dict_names_by_handle only if the owning root subdictionary is absent).
        fn dict_entries_for_root_key(
            db: &crate::objects::DxfObjectDatabase,
            root_key: &str,
        ) -> Option<std::collections::HashMap<String, String>> {
            let sub_h = db.root_entry_handle(root_key)?;
            let rec = db.get(sub_h)?;
            let entries = match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => &d.entries,
                DxfDatabaseObjectPayload::DictionaryWithDefault(d) => &d.dictionary.entries,
                _ => return None,
            };
            let mut map = std::collections::HashMap::with_capacity(entries.len());
            for e in entries {
                let key = e.target_handle.trim().to_ascii_uppercase();
                if !key.is_empty() && !e.name.is_empty() {
                    map.insert(key, e.name.clone());
                }
            }
            Some(map)
        }

        if !dict_names_by_handle.is_empty() {
            macro_rules! rename_from_dict {
                ($table:expr, $root_key:expr, $reserved_name:expr) => {{
                    let owner_map = dict_entries_for_root_key(&doc.object_database, $root_key);
                    let renames: Vec<(String, String)> = $table
                        .iter()
                        .filter_map(|item| {
                            let h = item.handle()?.trim().to_ascii_uppercase();
                            let dname = match &owner_map {
                                Some(map) => map.get(&h),
                                None => dict_names_by_handle.get(&h),
                            }?;
                            if !dname.is_empty() && !item.name().eq_ignore_ascii_case(dname) {
                                Some((item.name().to_string(), dname.clone()))
                            } else {
                                None
                            }
                        })
                        .collect();
                    let mut extracted = Vec::with_capacity(renames.len());
                    for (old_name, new_name) in renames {
                        if let Some(existing) = $table.get_mut(&old_name) {
                            existing.table_data_mut().is_reserved = false;
                        }
                        if let Ok(mut item) = $table.remove(&old_name) {
                            item.table_data_mut().name = new_name.clone();
                            if let Some(res) = $reserved_name {
                                item.table_data_mut().is_reserved =
                                    new_name.eq_ignore_ascii_case(res);
                            }
                            extracted.push(item);
                        }
                    }
                    for item in extracted {
                        $table.insert(item);
                    }
                }};
            }
            rename_from_dict!(
                doc.image_definitions,
                DxfObjectCode::IMAGE_DEF_DICTIONARY,
                Option::<&str>::None
            );
            rename_from_dict!(
                doc.underlay_pdf_definitions,
                DxfObjectCode::UNDERLAY_PDF_DEFINITION_DICTIONARY,
                Option::<&str>::None
            );
            rename_from_dict!(
                doc.underlay_dwf_definitions,
                DxfObjectCode::UNDERLAY_DWF_DEFINITION_DICTIONARY,
                Option::<&str>::None
            );
            rename_from_dict!(
                doc.underlay_dgn_definitions,
                DxfObjectCode::UNDERLAY_DGN_DEFINITION_DICTIONARY,
                Option::<&str>::None
            );
            rename_from_dict!(
                doc.groups,
                DxfObjectCode::GROUP_DICTIONARY,
                Option::<&str>::None
            );
            rename_from_dict!(
                doc.mleader_styles,
                "ACAD_MLEADERSTYLE",
                Some(DxfMLeaderStyle::DEFAULT_NAME)
            );
            rename_from_dict!(
                doc.table_styles,
                "ACAD_TABLESTYLE",
                Some(DxfTableStyle::DEFAULT_NAME)
            );
        }
        // Finalize any IMAGEDEF/UNDERLAYDEF/GROUP/MLEADERSTYLE/TABLESTYLE still keyed under a
        // temporary pending handle name (i.e., when no owning DICTIONARY entry referenced their handle).
        macro_rules! finalize_pending_defs {
            ($table:expr, $fallback_prefix:expr) => {{
                let pending: Vec<(String, String, Option<String>)> = $table
                    .iter()
                    .filter(|item| item.name().starts_with("__PENDING_DEF_"))
                    .map(|item| {
                        (
                            item.name().to_string(),
                            item.file.clone(),
                            item.handle().map(str::to_string),
                        )
                    })
                    .collect();
                for (old_name, file_path, handle_opt) in pending {
                    let stem = std::path::Path::new(&file_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let new_name = match stem {
                        Some(s) if !$table.contains(s) => s.to_string(),
                        _ => handle_opt
                            .filter(|h| !h.is_empty() && !$table.contains(h))
                            .unwrap_or_else(|| {
                                old_name
                                    .strip_prefix("__PENDING_DEF_")
                                    .unwrap_or($fallback_prefix)
                                    .to_string()
                            }),
                    };
                    if let Ok(mut item) = $table.remove(&old_name) {
                        item.table_data_mut().name = new_name;
                        $table.insert(item);
                    }
                }
            }};
        }
        finalize_pending_defs!(doc.image_definitions, "ImageDef");
        finalize_pending_defs!(doc.underlay_pdf_definitions, "UnderlayDef");
        finalize_pending_defs!(doc.underlay_dwf_definitions, "UnderlayDef");
        finalize_pending_defs!(doc.underlay_dgn_definitions, "UnderlayDef");
        {
            let pending_groups: Vec<(String, Option<String>)> = doc
                .groups
                .iter()
                .filter(|item| item.name().starts_with("__PENDING_DEF_"))
                .map(|item| (item.name().to_string(), item.handle().map(str::to_string)))
                .collect();
            for (old_name, handle_opt) in pending_groups {
                let new_name = handle_opt
                    .filter(|h| !h.is_empty() && !doc.groups.contains(h))
                    .unwrap_or_else(|| {
                        old_name
                            .strip_prefix("__PENDING_DEF_")
                            .unwrap_or("*A1")
                            .to_string()
                    });
                if let Ok(mut item) = doc.groups.remove(&old_name) {
                    item.table_data_mut().name = new_name;
                    doc.groups.insert(item);
                }
            }
        }
        macro_rules! finalize_pending_styles {
            ($table:expr, $default_name:expr) => {{
                let pending: Vec<(String, String, Option<String>)> = $table
                    .iter()
                    .filter(|item| item.name().starts_with("__PENDING_DEF_"))
                    .map(|item| {
                        (
                            item.name().to_string(),
                            item.description.clone(),
                            item.handle().map(str::to_string),
                        )
                    })
                    .collect();
                for (old_name, desc, handle_opt) in pending {
                    let desc_trim = desc.trim();
                    let can_use_desc = !desc_trim.is_empty()
                        && (!$table.contains(desc_trim)
                            || $table
                                .get(desc_trim)
                                .is_some_and(|existing| existing.handle().is_none()));
                    let new_name = if can_use_desc {
                        desc_trim.to_string()
                    } else {
                        handle_opt
                            .filter(|h| !h.is_empty() && !$table.contains(h))
                            .unwrap_or_else(|| {
                                old_name
                                    .strip_prefix("__PENDING_DEF_")
                                    .unwrap_or($default_name)
                                    .to_string()
                            })
                    };
                    if let Some(existing) = $table.get_mut(&old_name) {
                        existing.table_data_mut().is_reserved = false;
                    }
                    if let Ok(mut item) = $table.remove(&old_name) {
                        item.table_data_mut().name = new_name.clone();
                        item.table_data_mut().is_reserved =
                            new_name.eq_ignore_ascii_case($default_name);
                        $table.insert(item);
                    }
                }
            }};
        }
        finalize_pending_styles!(doc.mleader_styles, DxfMLeaderStyle::DEFAULT_NAME);
        finalize_pending_styles!(doc.table_styles, DxfTableStyle::DEFAULT_NAME);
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

    /// Parses a `102` application-defined group (`{ACAD_REACTORS}`, `{ACAD_XDICTIONARY}`, or
    /// arbitrary balanced `{...}`) into `obj` (and optional `extra_reactors`).
    /// Returns `Ok(true)` if `code == 0` was encountered early (caller must break).
    fn read_application_group(
        reader: &mut dyn ICodeValueReader,
        obj: &mut crate::dxf_object::DxfObject,
        mut extra_reactors: Option<&mut Vec<String>>,
    ) -> Result<bool> {
        let tag = reader.value().as_str();
        if !tag.starts_with('{') {
            return Ok(false);
        }
        let is_reactors = tag.eq_ignore_ascii_case("{ACAD_REACTORS");
        let is_xdict = tag.eq_ignore_ascii_case("{ACAD_XDICTIONARY");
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
            } else if depth == 1 {
                if is_reactors && reader.code() == 330 {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        if !obj.persistent_reactors.iter().any(|r| r.eq_ignore_ascii_case(&h)) {
                            obj.persistent_reactors.push(h.clone());
                        }
                        if let Some(ref mut extra) = extra_reactors {
                            if !extra.iter().any(|r| r.eq_ignore_ascii_case(&h)) {
                                extra.push(h);
                            }
                        }
                    }
                } else if is_xdict && reader.code() == 360 {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        obj.extension_dictionary_handle = Some(h);
                    }
                }
            }
        }
        Ok(false)
    }

    fn apply_common_code(reader: &mut dyn ICodeValueReader, common: &mut EntityCommon) -> Result<bool> {
        match reader.code() {
            5 => common.object.handle = Some(reader.value().as_str().to_string()),
            330 => common.object.owner_handle = Some(reader.value().as_str().to_string()),
            102 => {
                if Self::read_application_group(
                    reader,
                    &mut common.object,
                    Some(&mut common.reactors),
                )? {
                    return Ok(true);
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
            430 => common.color_name = reader.value().as_str().to_string(),
            284 => common.shadow_mode = EntityShadowMode::from_i16(reader.value().as_i16()),
            347 => {
                let h = reader.value().as_str().trim().to_string();
                if !h.is_empty() {
                    common.material_handle = Some(h);
                }
            }
            390 => {
                let h = reader.value().as_str().trim().to_string();
                if !h.is_empty() {
                    common.plot_style_handle = Some(h);
                }
            }
            92 => {
                let size = reader.value().as_i32().max(0) as usize;
                if size > 0 && size <= EntityObject::MAXIMUM_PROXY_GRAPHICS_BYTES {
                    common
                        .proxy_graphics
                        .get_or_insert_with(|| Vec::with_capacity(size.min(65536)));
                }
            }
            310 => {
                let chunk: Vec<u8> = {
                    let b = reader.value().as_bytes();
                    if !b.is_empty() {
                        b.to_vec()
                    } else {
                        decode_hex(reader.value().as_str()).unwrap_or_default()
                    }
                };
                if !chunk.is_empty() {
                    let buf = common.proxy_graphics.get_or_insert_with(Vec::new);
                    if buf.len() + chunk.len() <= EntityObject::MAXIMUM_PROXY_GRAPHICS_BYTES {
                        buf.extend_from_slice(&chunk);
                    }
                }
            }
            370 => {
                if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                    common.lineweight = lw;
                }
            }
            440 => common.transparency = Transparency::from_dxf_alpha_value(reader.value().as_i32()),
            210 => common.normal.x = reader.value().as_f64(),
            220 => common.normal.y = reader.value().as_f64(),
            230 => common.normal.z = reader.value().as_f64(),
            1001 => {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    common.object.add_xdata(xd);
                }
                return Ok(true);
            }
            _ => return Ok(false),
        }
        Ok(false)
    }

    /// Applies `AcDbEntity` common codes only when `in_derived_subclass` is `false`.
    /// Inside a derived entity subclass, only `210`/`220`/`230` (normal) and `1001` (XData)
    /// are handled here so subclass codes (`92`, `310`, `330`, `62`, `420`, `430`, `370`, `440`)
    /// never overwrite `EntityCommon` fields.
    fn apply_common_code_scoped(
        reader: &mut dyn ICodeValueReader,
        common: &mut EntityCommon,
        in_derived_subclass: bool,
    ) -> Result<bool> {
        if !in_derived_subclass {
            return Self::apply_common_code(reader, common);
        }
        match reader.code() {
            210 => common.normal.x = reader.value().as_f64(),
            220 => common.normal.y = reader.value().as_f64(),
            230 => common.normal.z = reader.value().as_f64(),
            1001 => {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    common.object.add_xdata(xd);
                }
                return Ok(true);
            }
            _ => {}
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

    #[inline]
    fn is_known_subclass(sub: &str, allowed: &[&str]) -> bool {
        allowed.iter().any(|&a| sub.eq_ignore_ascii_case(a))
    }

    fn read_entity(
        reader: &mut dyn ICodeValueReader,
        default_text_style: &str,
    ) -> Result<Option<EntityObject>> {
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
            DxfObjectCode::TEXT => Self::read_text(reader, default_text_style)?.into(),
            DxfObjectCode::MTEXT => Self::read_mtext(reader)?.into(),
            DxfObjectCode::LW_POLYLINE => Self::read_lwpolyline(reader)?.into(),
            DxfObjectCode::POLYLINE => return Self::read_polyline(reader),
            DxfObjectCode::SPLINE => Self::read_spline(reader)?.into(),
            DxfObjectCode::HATCH => Self::read_hatch(reader)?.into(),
            DxfObjectCode::INSERT => Self::read_insert(reader, default_text_style)?.into(),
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut p.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbLine"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        l.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut r.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut x.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbCircle"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        c.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut c.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbCircle", "AcDbArc"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        a.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut a.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbEllipse"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        e.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut e.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut in_spline_subclass = false;
        let mut in_helix_subclass = false;
        let mut spline = Spline::from_control_points(Vec::new(), 3, false);
        let mut cur_cp: Option<(Vector3, f64, bool)> = None;
        let mut leading_weights: Vec<f64> = Vec::new();
        let mut trailing_weights: Vec<f64> = Vec::new();
        let mut cur_fp: Option<Vector3> = None;
        let mut st = Vector3::ZERO;
        let mut has_st = false;
        let mut et = Vector3::ZERO;
        let mut has_et = false;
        let mut saw_spline = false;

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            let code = reader.code();
            if code == 100 {
                let sub = reader.value().as_str();
                if sub.eq_ignore_ascii_case(crate::subclass_marker::SubclassMarker::SPLINE) {
                    in_spline_subclass = true;
                    in_helix_subclass = false;
                    saw_spline = true;
                } else if sub.eq_ignore_ascii_case(crate::subclass_marker::SubclassMarker::HELIX) {
                    in_spline_subclass = false;
                    in_helix_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut h.common)? {
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            if in_spline_subclass && !in_helix_subclass {
                match reader.code() {
                    70 => spline.flags = SplineTypeFlags::from_bits_truncate(reader.value().as_i16()),
                    71 => spline.degree = reader.value().as_i16(),
                    40 => spline.knots.push(reader.value().as_f64()),
                    41 => {
                        let w = reader.value().as_f64();
                        if let Some((_, ref mut cur_w, ref mut has_w)) = cur_cp {
                            if !*has_w {
                                *cur_w = w;
                                *has_w = true;
                                trailing_weights.clear();
                                trailing_weights.push(w);
                            } else {
                                trailing_weights.push(w);
                            }
                        } else if spline.control_points.is_empty() {
                            leading_weights.push(w);
                        } else {
                            trailing_weights.push(w);
                        }
                    }
                    42 => spline.knot_tolerance = reader.value().as_f64(),
                    43 => spline.control_point_tolerance = reader.value().as_f64(),
                    44 => spline.fit_tolerance = reader.value().as_f64(),
                    10 => {
                        if let Some((p, w, _)) = cur_cp.take() {
                            spline.control_points.push(p);
                            spline.weights.push(w);
                        }
                        trailing_weights.clear();
                        cur_cp = Some((Vector3::new(reader.value().as_f64(), 0.0, 0.0), 1.0, false));
                    }
                    20 => {
                        if let Some((p, _, _)) = &mut cur_cp {
                            p.y = reader.value().as_f64();
                        }
                    }
                    30 => {
                        if let Some((p, _, _)) = &mut cur_cp {
                            p.z = reader.value().as_f64();
                        }
                    }
                    11 => {
                        if let Some(p) = cur_fp.take() {
                            spline.fit_points.push(p);
                        }
                        cur_fp = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                    }
                    21 => {
                        if let Some(p) = &mut cur_fp {
                            p.y = reader.value().as_f64();
                        }
                    }
                    31 => {
                        if let Some(p) = &mut cur_fp {
                            p.z = reader.value().as_f64();
                        }
                    }
                    12 => {
                        st.x = reader.value().as_f64();
                        has_st = true;
                    }
                    22 => st.y = reader.value().as_f64(),
                    32 => st.z = reader.value().as_f64(),
                    13 => {
                        et.x = reader.value().as_f64();
                        has_et = true;
                    }
                    23 => et.y = reader.value().as_f64(),
                    33 => et.z = reader.value().as_f64(),
                    _ => {}
                }
            } else {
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
        }
        if let Some((p, w, _)) = cur_cp {
            spline.control_points.push(p);
            spline.weights.push(w);
        }
        if let Some(p) = cur_fp {
            spline.fit_points.push(p);
        }
        if !leading_weights.is_empty() && !spline.control_points.is_empty() {
            for (dst, &src) in spline.weights.iter_mut().zip(leading_weights.iter()) {
                *dst = src;
            }
        } else if trailing_weights.len() > 1 && !spline.control_points.is_empty() {
            spline.weights.fill(1.0);
            for (dst, &src) in spline.weights.iter_mut().zip(trailing_weights.iter()) {
                *dst = src;
            }
        }
        if has_st {
            spline.start_tangent = Some(st);
        }
        if has_et {
            spline.end_tangent = Some(et);
        }
        if saw_spline
            && (!spline.control_points.is_empty()
                || !spline.fit_points.is_empty()
                || !spline.knots.is_empty())
        {
            if spline.weights.len() != spline.control_points.len() {
                spline.weights.resize(spline.control_points.len(), 1.0);
            }
            h.spline = Some(spline);
        }
        Ok(h)
    }

    fn read_solid(reader: &mut dyn ICodeValueReader) -> Result<Solid> {
        let mut s = Solid::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
        let mut has_fourth = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                10 => s.first_vertex.x = reader.value().as_f64(),
                20 => s.first_vertex.y = reader.value().as_f64(),
                30 => s.elevation = reader.value().as_f64(),
                11 => s.second_vertex.x = reader.value().as_f64(),
                21 => s.second_vertex.y = reader.value().as_f64(),
                12 => s.third_vertex.x = reader.value().as_f64(),
                22 => s.third_vertex.y = reader.value().as_f64(),
                13 => { s.fourth_vertex.x = reader.value().as_f64(); has_fourth = true; }
                23 => { s.fourth_vertex.y = reader.value().as_f64(); has_fourth = true; }
                39 => s.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        if !has_fourth {
            s.fourth_vertex = s.third_vertex;
        }
        Ok(s)
    }

    fn read_trace(reader: &mut dyn ICodeValueReader) -> Result<Trace> {
        let mut t = Trace::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
        let mut has_fourth = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                10 => t.first_vertex.x = reader.value().as_f64(),
                20 => t.first_vertex.y = reader.value().as_f64(),
                30 => t.elevation = reader.value().as_f64(),
                11 => t.second_vertex.x = reader.value().as_f64(),
                21 => t.second_vertex.y = reader.value().as_f64(),
                12 => t.third_vertex.x = reader.value().as_f64(),
                22 => t.third_vertex.y = reader.value().as_f64(),
                13 => { t.fourth_vertex.x = reader.value().as_f64(); has_fourth = true; }
                23 => { t.fourth_vertex.y = reader.value().as_f64(); has_fourth = true; }
                39 => t.thickness = reader.value().as_f64(),
                _ => {}
            }
        }
        if !has_fourth {
            t.fourth_vertex = t.third_vertex;
        }
        Ok(t)
    }

    fn read_face3d(reader: &mut dyn ICodeValueReader) -> Result<Face3D> {
        let mut f = Face3D::new(Vector3::ZERO, Vector3::ZERO, Vector3::ZERO, Vector3::ZERO);
        let mut has_fourth = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut f.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                13 => { f.fourth_vertex.x = reader.value().as_f64(); has_fourth = true; }
                23 => { f.fourth_vertex.y = reader.value().as_f64(); has_fourth = true; }
                33 => { f.fourth_vertex.z = reader.value().as_f64(); has_fourth = true; }
                70 => f.edge_flags = Face3DEdgeFlags::from_bits_truncate(reader.value().as_i16()),
                _ => {}
            }
        }
        if !has_fourth {
            f.fourth_vertex = f.third_vertex;
        }
        Ok(f)
    }

    fn read_text(reader: &mut dyn ICodeValueReader, default_text_style: &str) -> Result<Text> {
        let mut t = Text::new("", Vector3::ZERO, 1.0);
        t.style = default_text_style.to_string();
        let mut first_pt = Vector3::ZERO;
        let mut second_pt = Vector3::ZERO;
        let mut has_second = false;
        let mut has_rotation = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbText"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        t.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                1 => t.value = reader.value().as_str().to_string(),
                7 => {
                    let s = reader.value().as_str();
                    if !s.trim().is_empty() {
                        t.style = s.to_string();
                    }
                }
                10 => first_pt.x = reader.value().as_f64(),
                20 => first_pt.y = reader.value().as_f64(),
                30 => first_pt.z = reader.value().as_f64(),
                11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                21 => { second_pt.y = reader.value().as_f64(); has_second = true; }
                31 => { second_pt.z = reader.value().as_f64(); has_second = true; }
                39 => t.thickness = reader.value().as_f64(),
                40 => t.height = reader.value().as_f64().abs().max(f64::EPSILON),
                41 => {
                    let wf = reader.value().as_f64();
                    t.width_factor = if (0.01..=100.0).contains(&wf) { wf } else { 1.0 };
                }
                50 => {
                    t.rotation = reader.value().as_f64();
                    has_rotation = true;
                }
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
        if has_second && matches!(t.alignment, TextAlignment::Aligned | TextAlignment::Fit) {
            t.second_alignment_point = Some(Vector2::new(second_pt.x, second_pt.y));
            if !has_rotation {
                let delta = Vector2::new(second_pt.x - first_pt.x, second_pt.y - first_pt.y);
                if delta.modulus() > f64::EPSILON {
                    t.rotation = MathHelper::normalize_angle(
                        Vector2::angle(delta) * MathHelper::RAD_TO_DEG,
                    );
                }
            }
        }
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
        let mut bg_color_name: Option<String> = None;
        let mut bg_scale: f64 = 1.5;
        let mut bg_transparency = Transparency::default();
        let mut has_bg = false;
        let mut x_axis_dir = Vector3::ZERO;
        let mut use_x_axis_dir = false;
        let mut in_mtext_subclass = false;

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            let code = reader.code();
            if !(in_embedded || (in_mtext_subclass && code == 48))
                && Self::apply_common_code_scoped(reader, &mut mt.common, in_mtext_subclass)?
            {
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            let code = reader.code();
            if in_embedded {
                if code == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        mt.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    advance = false;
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
                    }
                }
                63 => {
                    if !bg_color.use_true_color {
                        bg_color = AciColor::from_cad_index(reader.value().as_i16());
                    }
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
                421..=429 => {
                    bg_color = AciColor::from_true_color(reader.value().as_i32());
                    has_bg = true;
                }
                431..=439 => {
                    let s = reader.value().as_str().to_string();
                    if !s.is_empty() {
                        bg_color_name = Some(s);
                        has_bg = true;
                    }
                }
                441 => {
                    bg_transparency = Transparency::from_dxf_alpha_value(reader.value().as_i32());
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
                color_name: bg_color_name,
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut pl.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                91 => {
                    if let Some((v, _, _)) = &mut current {
                        v.identifier = reader.value().as_i32();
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

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut fitted_verts3d = Vec::new();
        let mut verts2d = Vec::new();
        let mut control_verts2d = Vec::new();
        let mut verts2d_tangents: Vec<Option<f64>> = Vec::new();
        let mut verts2d_flags: Vec<i16> = Vec::new();
        let mut faces = Vec::new();
        let is_spline_fit = flags.contains(PolylineTypeFlags::SPLINE_FIT);
        let is_polyface = flags.contains(PolylineTypeFlags::POLYFACE_MESH);
        let is_polygon_mesh = flags.contains(PolylineTypeFlags::POLYGON_MESH_3D);
        let is_3d = flags.contains(PolylineTypeFlags::POLYLINE_3D);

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
            let mut tangent: Option<f64> = None;
            let mut v_identifier = 0i32;
            let mut vflags = 0i16;
            let mut fidx = [0i16; 4];
            let mut face_layer: Option<String> = None;
            let mut face_linetype: Option<String> = None;
            let mut face_color: Option<AciColor> = None;
            let mut face_color_name: Option<String> = None;
            let mut face_lineweight: Option<Lineweight> = None;
            let mut face_transparency: Option<Transparency> = None;
            while reader.next()? {
                if reader.code() == 0 { break; }
                match reader.code() {
                    6 => face_linetype = Some(reader.value().as_str().to_string()),
                    8 => face_layer = Some(reader.value().as_str().to_string()),
                    10 => pos.x = reader.value().as_f64(),
                    20 => pos.y = reader.value().as_f64(),
                    30 => pos.z = reader.value().as_f64(),
                    40 => sw = reader.value().as_f64(),
                    41 => ew = reader.value().as_f64(),
                    42 => bulge = reader.value().as_f64(),
                    50 => tangent = Some(reader.value().as_f64()),
                    62 => {
                        if !face_color.is_some_and(|c| c.use_true_color) {
                            face_color = Some(AciColor::from_cad_index(reader.value().as_i16()));
                        }
                    }
                    370 => {
                        if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                            face_lineweight = Some(lw);
                        }
                    }
                    420 => face_color = Some(AciColor::from_true_color(reader.value().as_i32())),
                    430 => {
                        let cn = reader.value().as_str().to_string();
                        if !cn.is_empty() {
                            face_color_name = Some(cn);
                        }
                    }
                    440 => {
                        face_transparency =
                            Some(Transparency::from_dxf_alpha_value(reader.value().as_i32()));
                    }
                    70 => vflags = reader.value().as_i16(),
                    71 => fidx[0] = reader.value().as_i16(),
                    72 => fidx[1] = reader.value().as_i16(),
                    73 => fidx[2] = reader.value().as_i16(),
                    74 => fidx[3] = reader.value().as_i16(),
                    91 => v_identifier = reader.value().as_i32(),
                    _ => {}
                }
            }
            if is_polyface && (vflags & 128) != 0 && (vflags & 64) == 0 {
                let idx_vec: Vec<i16> = fidx.into_iter().filter(|&x| x != 0).collect();
                if !idx_vec.is_empty() {
                    let mut f = PolyfaceMeshFace::new(idx_vec);
                    f.face_layer =
                        face_layer.filter(|l| !l.eq_ignore_ascii_case(&common.layer));
                    f.face_linetype = face_linetype;
                    f.face_color = face_color;
                    f.face_color_name = face_color_name;
                    f.face_lineweight = face_lineweight;
                    f.face_transparency = face_transparency;
                    faces.push(f);
                }
            } else if is_polyface {
                verts3d.push(pos);
            } else if is_polygon_mesh || is_3d {
                if is_spline_fit
                    && (vflags & VertexTypeFlags::SPLINE_VERTEX_CREATED.bits()) != 0
                    && (vflags & VertexTypeFlags::SPLINE_CONTROL_FRAME.bits()) == 0
                {
                    fitted_verts3d.push(pos);
                } else {
                    verts3d.push(pos);
                }
            } else {
                let v2d = Polyline2DVertex {
                    position: pos.to_vector2(),
                    start_width: sw,
                    end_width: ew,
                    bulge,
                    identifier: v_identifier,
                };
                if is_spline_fit && (vflags & VertexTypeFlags::SPLINE_CONTROL_FRAME.bits()) != 0 {
                    control_verts2d.push(v2d);
                } else {
                    verts2d.push(v2d);
                    verts2d_tangents.push(tangent);
                    verts2d_flags.push(vflags);
                }
            }
        }

        // Consume SEQEND and capture its handle
        let mut seqend_handle: Option<String> = None;
        if reader.code() == 0
            && reader
                .value()
                .as_str()
                .eq_ignore_ascii_case(DxfObjectCode::END_SEQUENCE)
        {
            while reader.next()? {
                if reader.code() == 0 { break; }
                if reader.code() == 5 {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        seqend_handle = Some(h);
                    }
                }
            }
        }

        if is_polyface {
            common.entity_type = EntityType::PolyfaceMesh;
            let mut pf = PolyfaceMesh::new(verts3d, faces);
            pf.common = common;
            pf.end_sequence_handle = seqend_handle;
            Ok(Some(pf.into()))
        } else if is_polygon_mesh {
            common.entity_type = EntityType::PolygonMesh;
            let fitted_verts = if is_spline_fit { fitted_verts3d } else { Vec::new() };
            let mut pm = PolygonMesh::new(m, n, verts3d);
            pm.common = common;
            pm.spline_fit_vertexes = fitted_verts;
            pm.is_spline_fit = is_spline_fit;
            pm.is_closed_in_m = flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M);
            pm.is_closed_in_n = flags.contains(PolylineTypeFlags::CLOSED_POLYGON_MESH_IN_N);
            pm.smooth_type = smooth;
            pm.density_m = density_m;
            pm.density_n = density_n;
            pm.end_sequence_handle = seqend_handle;
            Ok(Some(pm.into()))
        } else if is_3d {
            let fitted_verts = if is_spline_fit { fitted_verts3d } else { Vec::new() };
            let mut pl3 = Polyline3D::new(
                verts3d,
                flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M),
            );
            pl3.common = common;
            pl3.spline_fit_vertexes = fitted_verts;
            pl3.is_spline_fit = is_spline_fit;
            pl3.smooth_type = smooth;
            pl3.linetype_generation = flags.contains(PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN);
            pl3.end_sequence_handle = seqend_handle;
            Ok(Some(pl3.into()))
        } else {
            common.entity_type = EntityType::Polyline2D;
            common.object.code_name = DxfObjectCode::POLYLINE.to_string();
            let (primary_2d, ctrl_2d, tangents_2d, vflags_2d) =
                if verts2d.is_empty() && !control_verts2d.is_empty() {
                    let count = control_verts2d.len();
                    (
                        control_verts2d,
                        Vec::new(),
                        Vec::new(),
                        vec![VertexTypeFlags::SPLINE_CONTROL_FRAME.bits(); count],
                    )
                } else {
                    (verts2d, control_verts2d, verts2d_tangents, verts2d_flags)
                };
            let mut pl2 = Polyline2D::new(
                primary_2d,
                flags.contains(PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M),
            );
            pl2.common = common;
            pl2.elevation = elevation;
            pl2.thickness = thickness;
            pl2.linetype_generation = flags.contains(PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN);
            pl2.legacy_default_start_width = default_sw;
            pl2.legacy_default_end_width = default_ew;
            pl2.end_sequence_handle = seqend_handle;
            pl2.smooth_type = smooth;
            pl2.is_heavyweight = true;
            pl2.is_curve_fit = flags.contains(PolylineTypeFlags::CURVE_FIT);
            pl2.is_spline_fit = is_spline_fit;
            if tangents_2d.iter().any(Option::is_some) {
                pl2.vertex_tangents = tangents_2d;
            }
            if vflags_2d.iter().any(|&f| f != 0) {
                pl2.vertex_flags = vflags_2d;
            }
            pl2.spline_control_vertexes = ctrl_2d;
            Ok(Some(pl2.into()))
        }
    }

    fn read_spline(reader: &mut dyn ICodeValueReader) -> Result<Spline> {
        let mut s = Spline::from_control_points(Vec::new(), 3, false);
        let mut cur_ctrl: Option<(Vector3, f64, bool)> = None;
        let mut leading_weights: Vec<f64> = Vec::new();
        let mut trailing_weights: Vec<f64> = Vec::new();
        let mut cur_fit: Option<Vector3> = None;
        let mut start_t = Vector3::ZERO;
        let mut has_st = false;
        let mut end_t = Vector3::ZERO;
        let mut has_et = false;
        let mut saw_normal = false;
        let mut in_unknown_subclass = false;

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbSpline"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        s.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    advance = false;
                }
                continue;
            }
            if matches!(reader.code(), 210 | 220 | 230) {
                saw_normal = true;
            }
            if Self::apply_common_code(reader, &mut s.common)? {
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            match reader.code() {
                70 => s.flags = SplineTypeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => s.degree = reader.value().as_i16().max(1),
                40 => s.knots.push(reader.value().as_f64()),
                41 => {
                    let w = reader.value().as_f64();
                    if let Some((_, ref mut cur_w, ref mut has_w)) = cur_ctrl {
                        if !*has_w {
                            *cur_w = w;
                            *has_w = true;
                            trailing_weights.clear();
                            trailing_weights.push(w);
                        } else {
                            trailing_weights.push(w);
                        }
                    } else if s.control_points.is_empty() {
                        leading_weights.push(w);
                    } else {
                        trailing_weights.push(w);
                    }
                }
                42 => s.knot_tolerance = reader.value().as_f64(),
                43 => s.control_point_tolerance = reader.value().as_f64(),
                44 => s.fit_tolerance = reader.value().as_f64(),
                10 => {
                    if let Some((p, w, _)) = cur_ctrl.take() {
                        s.control_points.push(p);
                        s.weights.push(w);
                    }
                    trailing_weights.clear();
                    cur_ctrl = Some((Vector3::new(reader.value().as_f64(), 0.0, 0.0), 1.0, false));
                }
                20 => {
                    if let Some((p, _, _)) = &mut cur_ctrl {
                        p.y = reader.value().as_f64();
                    }
                }
                30 => {
                    if let Some((p, _, _)) = &mut cur_ctrl {
                        p.z = reader.value().as_f64();
                    }
                }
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
        if let Some((p, w, _)) = cur_ctrl {
            s.control_points.push(p);
            s.weights.push(w);
        }
        if let Some(p) = cur_fit { s.fit_points.push(p); }
        if !leading_weights.is_empty() && !s.control_points.is_empty() {
            for (dst, &src) in s.weights.iter_mut().zip(leading_weights.iter()) {
                *dst = src;
            }
        } else if trailing_weights.len() > 1 && !s.control_points.is_empty() {
            s.weights.fill(1.0);
            for (dst, &src) in s.weights.iter_mut().zip(trailing_weights.iter()) {
                *dst = src;
            }
        }
        if s.weights.len() != s.control_points.len() && !s.control_points.is_empty() {
            s.weights.resize(s.control_points.len(), 1.0);
        }
        if has_st { s.start_tangent = Some(start_t); }
        if has_et { s.end_tangent = Some(end_t); }
        s.has_planar_normal = saw_normal || s.flags.contains(SplineTypeFlags::PLANAR);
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
        let mut grad_color_names: Vec<String> = Vec::new();
        let mut grad_stops: Vec<f64> = Vec::new();
        let mut advance = true;
        let mut in_derived_subclass = false;
        loop {
            if advance && !reader.next()? {
                break;
            }
            advance = true;
            if reader.code() == 0 {
                break;
            }
            if reader.code() == 100 {
                if !reader.value().as_str().eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut h.common, in_derived_subclass)? {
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
                78 if h.pattern.fill == HatchFillType::PatternFill => {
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
                    if num_seeds > 0 {
                        let mut has_tag = reader.next()?;
                        for _ in 0..num_seeds {
                            if !has_tag || reader.code() != 10 {
                                break;
                            }
                            let sx = reader.value().as_f64();
                            has_tag = reader.next()?;
                            let mut sy = 0.0;
                            if has_tag && reader.code() == 20 {
                                sy = reader.value().as_f64();
                                has_tag = reader.next()?;
                            }
                            h.seed_points.push(Vector2::new(sx, sy));
                        }
                        advance = false;
                    }
                }
                450 => is_gradient = reader.value().as_i32() != 0,
                451 => {
                    let _reserved = reader.value().as_i32();
                }
                453 => {
                    let _color_count = reader.value().as_i32();
                }
                460 => grad_angle = reader.value().as_f64() * MathHelper::RAD_TO_DEG,
                461 => grad_shift = reader.value().as_f64(),
                452 => grad_single_color = reader.value().as_i32() != 0,
                462 => grad_tint = reader.value().as_f64(),
                463 => grad_stops.push(reader.value().as_f64()),
                470 => grad_name = reader.value().as_str().to_string(),
                63 => grad_colors.push(AciColor::from_cad_index(reader.value().as_i16())),
                421 => {
                    let tc = AciColor::from_true_color(reader.value().as_i32());
                    if let Some(last) = grad_colors.last_mut() {
                        if !last.use_true_color {
                            *last = tc;
                        } else {
                            grad_colors.push(tc);
                        }
                    } else {
                        grad_colors.push(tc);
                    }
                }
                430 if in_derived_subclass => grad_color_names.push(reader.value().as_str().to_string()),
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
            let clamped_shift = grad_shift.clamp(0.0, 1.0);
            h.gradient = Some(HatchGradientPattern {
                gradient_type: gtype,
                color1: c1,
                color2: c2,
                color_name1: grad_color_names.first().cloned().unwrap_or_default(),
                color_name2: grad_color_names.get(1).cloned().unwrap_or_default(),
                single_color: grad_single_color,
                tint: grad_tint,
                angle: grad_angle,
                centered: clamped_shift < 0.5,
                shift: clamped_shift,
                color_stops: if grad_stops.is_empty() {
                    vec![0.0, 1.0]
                } else {
                    grad_stops
                },
            });
        }
        for path in &h.boundary_paths {
            for sh in &path.source_handles {
                if !h.boundary_source_handles.iter().any(|e| e.eq_ignore_ascii_case(sh)) {
                    h.boundary_source_handles.push(sh.clone());
                }
            }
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
        let mut source_handles: Vec<String> = Vec::new();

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
                if !has_tag || reader.code() == 0 || reader.code() != 10 {
                    break;
                }
                let x = reader.value().as_f64();
                let mut y = 0.0;
                let mut bulge = 0.0;
                has_tag = reader.next()?;
                if has_tag && reader.code() == 20 {
                    y = reader.value().as_f64();
                    has_tag = reader.next()?;
                }
                // Optional bulge code 42: consume whenever present, even when 72 == 0,
                // so unexpected 42 tags never terminate the polyline vertex loop early.
                let _ = has_bulge;
                if has_tag && reader.code() == 42 {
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
                        if !ccw {
                            sa = 360.0 - sa;
                            ea = 360.0 - ea;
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
                        if !ccw {
                            sa = 360.0 - sa;
                            ea = 360.0 - ea;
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
                        let mut start_tangent: Option<Vector2> = None;
                        let mut end_tangent: Option<Vector2> = None;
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
                                        // Collect the fit_n source handles that belonged to path-level 97!
                                        for idx_s in 0..fit_n {
                                            if idx_s > 0 && !reader.next()? {
                                                has_tag = false;
                                                break;
                                            }
                                            if reader.code() == 330 {
                                                let h = reader.value().as_str().trim().to_string();
                                                if !h.is_empty() {
                                                    source_handles.push(h);
                                                }
                                            }
                                        }
                                        if has_tag {
                                            has_tag = reader.next()?;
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
                                12 => {
                                    let t = start_tangent.get_or_insert(Vector2::ZERO);
                                    t.x = reader.value().as_f64();
                                }
                                22 => {
                                    let t = start_tangent.get_or_insert(Vector2::ZERO);
                                    t.y = reader.value().as_f64();
                                }
                                13 => {
                                    let t = end_tangent.get_or_insert(Vector2::ZERO);
                                    t.x = reader.value().as_f64();
                                }
                                23 => {
                                    let t = end_tangent.get_or_insert(Vector2::ZERO);
                                    t.y = reader.value().as_f64();
                                }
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
                            start_tangent,
                            end_tangent,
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

        // Collect source boundary object handles (code 97 + N * 330) and leave reader on the next tag.
        if reader.code() == 97 {
            let count = reader.value().as_i32().max(0);
            for _ in 0..count {
                if !reader.next()? {
                    break;
                }
                if reader.code() == 330 {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        source_handles.push(h);
                    }
                }
            }
            let _ = reader.next()?;
        }

        Ok(Some(HatchBoundaryPath {
            path_type_flags: flags,
            edges,
            source_handles,
        }))
    }

    fn read_insert(reader: &mut dyn ICodeValueReader, default_text_style: &str) -> Result<Insert> {
        let mut ins = Insert::new("");
        let mut has_attribs = false;
        let mut ocs_pos = Vector3::ZERO;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut ins.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                att.style = default_text_style.to_string();
                let mut first_pt = Vector3::ZERO;
                let mut second_pt = Vector3::ZERO;
                let mut has_second = false;
                let mut has_rotation = false;
                let mut h_align = 0i16;
                let mut v_align = 0i16;
                let mut in_attr_subclass = false;
                let mut seen_lock_280 = false;
                let mut in_trailer_header = false;
                let mut mtext_acc: Option<AttributeMTextAcc> = None;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.code() == 0 { break; }
                    let code = reader.code();
                    if code == 1001 {
                        while !reader.is_eof() && reader.code() == 1001 {
                            let xd = Self::read_xdata(reader)?;
                            att.object.add_xdata(xd);
                        }
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        advance = false;
                        continue;
                    }
                    if code == 101 && reader.value().as_str().eq_ignore_ascii_case("Embedded Object") {
                        in_trailer_header = false;
                        mtext_acc.get_or_insert_with(|| {
                            AttributeMTextAcc::from_defaults(att.height, &att.style, att.normal)
                        });
                        continue;
                    }
                    if code == 100 {
                        let sub = reader.value().as_str();
                        if sub.eq_ignore_ascii_case("AcDbAttribute") {
                            in_attr_subclass = true;
                        } else if sub.eq_ignore_ascii_case("AcDbMText") {
                            in_trailer_header = false;
                            mtext_acc.get_or_insert_with(|| {
                                AttributeMTextAcc::from_defaults(att.height, &att.style, att.normal)
                            });
                        } else if sub.eq_ignore_ascii_case("AcDbXrecord") && in_attr_subclass {
                            in_trailer_header = true;
                        }
                        continue;
                    }
                    if let Some(ref mut acc) = mtext_acc {
                        acc.apply_code(reader);
                        continue;
                    }
                    if in_trailer_header {
                        // R2007+ multiline attribute trailer header (280, 70, 71, 72, 11/21/31, 340)
                        continue;
                    }
                    match code {
                        5 => att.object.handle = Some(reader.value().as_str().to_string()),
                        330 => att.object.owner_handle = Some(reader.value().as_str().to_string()),
                        102 => {
                            if Self::read_application_group(reader, &mut att.object, None)? {
                                break;
                            }
                        }
                        1 => att.value = reader.value().as_str().to_string(),
                        2 => att.tag = reader.value().as_str().to_string(),
                        6 => att.linetype = reader.value().as_str().to_string(),
                        7 => {
                            let s = reader.value().as_str();
                            if !s.trim().is_empty() {
                                att.style = s.to_string();
                            }
                        }
                        8 => att.layer = reader.value().as_str().to_string(),
                        10 => first_pt.x = reader.value().as_f64(),
                        20 => first_pt.y = reader.value().as_f64(),
                        30 => first_pt.z = reader.value().as_f64(),
                        11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                        21 => { second_pt.y = reader.value().as_f64(); has_second = true; }
                        31 => { second_pt.z = reader.value().as_f64(); has_second = true; }
                        39 => att.thickness = reader.value().as_f64(),
                        40 => att.height = reader.value().as_f64().abs().max(f64::EPSILON),
                        41 => att.width_factor = reader.value().as_f64(),
                        48 => {
                            let s = reader.value().as_f64();
                            if s > 0.0 {
                                att.linetype_scale_value = s;
                            }
                        }
                        50 => {
                            att.rotation = reader.value().as_f64();
                            has_rotation = true;
                        }
                        51 => att.oblique_angle = reader.value().as_f64(),
                        60 => {
                            let hidden = reader.value().as_i16() != 0;
                            att.is_entity_visible = !hidden;
                            if hidden {
                                att.flags |= AttributeFlags::HIDDEN;
                            }
                        }
                        67 => att.is_paper_space = reader.value().as_i16() != 0,
                        62 => {
                            if !att.color.use_true_color {
                                att.color = AciColor::from_cad_index(reader.value().as_i16());
                            }
                        }
                        420 => att.color = AciColor::from_true_color(reader.value().as_i32()),
                        430 => att.color_name = reader.value().as_str().to_string(),
                        70 => att.flags |= AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                        71 if !in_attr_subclass => {
                            let g = reader.value().as_i16();
                            att.is_backward = (g & 2) != 0;
                            att.is_upside_down = (g & 4) != 0;
                        }
                        72 if !in_attr_subclass => h_align = reader.value().as_i16(),
                        73 => att.field_length = reader.value().as_i16(),
                        74 => v_align = reader.value().as_i16(),
                        347 => {
                            let h = reader.value().as_str().trim().to_string();
                            if !h.is_empty() {
                                att.material_handle = Some(h);
                            }
                        }
                        390 => {
                            let h = reader.value().as_str().trim().to_string();
                            if !h.is_empty() {
                                att.plot_style_handle = Some(h);
                            }
                        }
                        280 => {
                            if in_attr_subclass && seen_lock_280 {
                                in_trailer_header = true;
                            } else {
                                att.is_position_locked = reader.value().as_i16() != 0;
                                if in_attr_subclass {
                                    seen_lock_280 = true;
                                }
                            }
                        }
                        284 => {
                            att.shadow_mode_value =
                                EntityShadowMode::from_i16(reader.value().as_i16());
                        }
                        92 => {
                            let sz = reader.value().as_i32().max(0) as usize;
                            if sz > 0 && sz <= Attribute::MAXIMUM_PROXY_GRAPHICS_BYTES {
                                att.proxy_graphics_data
                                    .get_or_insert_with(|| Vec::with_capacity(sz.min(65536)));
                            }
                        }
                        310 => {
                            let chunk: Vec<u8> = {
                                let b = reader.value().as_bytes();
                                if !b.is_empty() {
                                    b.to_vec()
                                } else {
                                    decode_hex(reader.value().as_str()).unwrap_or_default()
                                }
                            };
                            if !chunk.is_empty() {
                                let buf = att.proxy_graphics_data.get_or_insert_with(Vec::new);
                                if buf.len() + chunk.len() <= Attribute::MAXIMUM_PROXY_GRAPHICS_BYTES {
                                    buf.extend_from_slice(&chunk);
                                }
                            }
                        }
                        210 => att.normal.x = reader.value().as_f64(),
                        220 => att.normal.y = reader.value().as_f64(),
                        230 => att.normal.z = reader.value().as_f64(),
                        370 => {
                            if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                                att.lineweight = lw;
                            }
                        }
                        440 => att.transparency = Transparency::from_dxf_alpha_value(reader.value().as_i32()),
                        _ => {}
                    }
                }
                if let Some(acc) = mtext_acc {
                    att.mtext = Some(acc.finish());
                }
                att.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
                let att_ocs = if has_second
                    && !matches!(
                        att.alignment,
                        TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
                    )
                {
                    second_pt
                } else {
                    first_pt
                };
                if has_second && matches!(att.alignment, TextAlignment::Aligned | TextAlignment::Fit)
                {
                    att.second_alignment_point = Some(Vector2::new(second_pt.x, second_pt.y));
                    if !has_rotation {
                        let delta = Vector2::new(second_pt.x - first_pt.x, second_pt.y - first_pt.y);
                        if delta.modulus() > f64::EPSILON {
                            att.rotation = MathHelper::normalize_angle(
                                Vector2::angle(delta) * MathHelper::RAD_TO_DEG,
                            );
                        }
                    }
                }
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
                    if reader.code() == 5 {
                        let h = reader.value().as_str().trim().to_string();
                        if !h.is_empty() {
                            ins.attribute_sequence_end_handle = Some(h);
                        }
                    }
                }
            }
        }
        Ok(ins)
    }

    fn read_attdef(
        reader: &mut dyn ICodeValueReader,
        default_text_style: &str,
    ) -> Result<AttributeDefinition> {
        let mut ad = AttributeDefinition::new("");
        ad.style = default_text_style.to_string();
        let mut first_pt = Vector3::ZERO;
        let mut second_pt = Vector3::ZERO;
        let mut has_second = false;
        let mut has_rotation = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        let mut in_attdef_subclass = false;
        let mut seen_lock_280 = false;
        let mut in_trailer_header = false;
        let mut mtext_acc: Option<AttributeMTextAcc> = None;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            let code = reader.code();
            if code == 1001 {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    ad.object.add_xdata(xd);
                }
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            if code == 101 && reader.value().as_str().eq_ignore_ascii_case("Embedded Object") {
                in_trailer_header = false;
                mtext_acc.get_or_insert_with(|| {
                    AttributeMTextAcc::from_defaults(ad.height, &ad.style, ad.normal)
                });
                continue;
            }
            if code == 100 {
                let sub = reader.value().as_str();
                if sub.eq_ignore_ascii_case("AcDbAttributeDefinition") {
                    in_attdef_subclass = true;
                } else if sub.eq_ignore_ascii_case("AcDbMText") {
                    in_trailer_header = false;
                    mtext_acc.get_or_insert_with(|| {
                        AttributeMTextAcc::from_defaults(ad.height, &ad.style, ad.normal)
                    });
                } else if sub.eq_ignore_ascii_case("AcDbXrecord") && in_attdef_subclass {
                    in_trailer_header = true;
                }
                continue;
            }
            if let Some(ref mut acc) = mtext_acc {
                acc.apply_code(reader);
                continue;
            }
            if in_trailer_header {
                // R2007+ multiline attribute definition trailer header (280, 70, 71, 72, 11/21/31, 340)
                continue;
            }
            match code {
                5 => ad.object.handle = Some(reader.value().as_str().to_string()),
                330 => ad.object.owner_handle = Some(reader.value().as_str().to_string()),
                102 => {
                    if Self::read_application_group(reader, &mut ad.object, None)? {
                        break;
                    }
                }
                1 => ad.value = reader.value().as_str().to_string(),
                2 => ad.tag = reader.value().as_str().to_string(),
                3 => ad.prompt = reader.value().as_str().to_string(),
                6 => ad.linetype = reader.value().as_str().to_string(),
                7 => {
                    let s = reader.value().as_str();
                    if !s.trim().is_empty() {
                        ad.style = s.to_string();
                    }
                }
                8 => ad.layer = reader.value().as_str().to_string(),
                10 => first_pt.x = reader.value().as_f64(),
                20 => first_pt.y = reader.value().as_f64(),
                30 => first_pt.z = reader.value().as_f64(),
                11 => { second_pt.x = reader.value().as_f64(); has_second = true; }
                21 => { second_pt.y = reader.value().as_f64(); has_second = true; }
                31 => { second_pt.z = reader.value().as_f64(); has_second = true; }
                39 => ad.thickness = reader.value().as_f64(),
                40 => ad.height = reader.value().as_f64().abs().max(f64::EPSILON),
                41 => ad.width_factor = reader.value().as_f64(),
                48 => {
                    let s = reader.value().as_f64();
                    if s > 0.0 {
                        ad.linetype_scale_value = s;
                    }
                }
                50 => {
                    ad.rotation = reader.value().as_f64();
                    has_rotation = true;
                }
                51 => ad.oblique_angle = reader.value().as_f64(),
                60 => {
                    let hidden = reader.value().as_i16() != 0;
                    ad.is_entity_visible = !hidden;
                    if hidden {
                        ad.flags |= AttributeFlags::HIDDEN;
                    }
                }
                67 => ad.is_paper_space = reader.value().as_i16() != 0,
                62 => {
                    if !ad.color.use_true_color {
                        ad.color = AciColor::from_cad_index(reader.value().as_i16());
                    }
                }
                420 => ad.color = AciColor::from_true_color(reader.value().as_i32()),
                430 => ad.color_name = reader.value().as_str().to_string(),
                70 => ad.flags |= AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                71 if !in_attdef_subclass => {
                    let g = reader.value().as_i16();
                    ad.is_backward = (g & 2) != 0;
                    ad.is_upside_down = (g & 4) != 0;
                }
                72 if !in_attdef_subclass => h_align = reader.value().as_i16(),
                73 => ad.field_length = reader.value().as_i16(),
                74 => v_align = reader.value().as_i16(),
                347 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        ad.material_handle = Some(h);
                    }
                }
                390 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        ad.plot_style_handle = Some(h);
                    }
                }
                280 => {
                    if in_attdef_subclass && seen_lock_280 {
                        in_trailer_header = true;
                    } else {
                        ad.is_position_locked = reader.value().as_i16() != 0;
                        if in_attdef_subclass {
                            seen_lock_280 = true;
                        }
                    }
                }
                284 => {
                    ad.shadow_mode_value = EntityShadowMode::from_i16(reader.value().as_i16());
                }
                92 => {
                    let sz = reader.value().as_i32().max(0) as usize;
                    if sz > 0 && sz <= AttributeDefinition::MAXIMUM_PROXY_GRAPHICS_BYTES {
                        ad.proxy_graphics_data
                            .get_or_insert_with(|| Vec::with_capacity(sz.min(65536)));
                    }
                }
                310 => {
                    let chunk: Vec<u8> = {
                        let b = reader.value().as_bytes();
                        if !b.is_empty() {
                            b.to_vec()
                        } else {
                            decode_hex(reader.value().as_str()).unwrap_or_default()
                        }
                    };
                    if !chunk.is_empty() {
                        let buf = ad.proxy_graphics_data.get_or_insert_with(Vec::new);
                        if buf.len() + chunk.len() <= AttributeDefinition::MAXIMUM_PROXY_GRAPHICS_BYTES
                        {
                            buf.extend_from_slice(&chunk);
                        }
                    }
                }
                210 => ad.normal.x = reader.value().as_f64(),
                220 => ad.normal.y = reader.value().as_f64(),
                230 => ad.normal.z = reader.value().as_f64(),
                370 => {
                    if let Some(lw) = Lineweight::from_i16(reader.value().as_i16()) {
                        ad.lineweight = lw;
                    }
                }
                440 => ad.transparency = Transparency::from_dxf_alpha_value(reader.value().as_i32()),
                _ => {}
            }
        }
        if let Some(acc) = mtext_acc {
            ad.mtext = Some(acc.finish());
        }
        ad.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
        let ad_ocs = if has_second
            && !matches!(
                ad.alignment,
                TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
            )
        {
            second_pt
        } else {
            first_pt
        };
        if has_second && matches!(ad.alignment, TextAlignment::Aligned | TextAlignment::Fit) {
            ad.second_alignment_point = Some(Vector2::new(second_pt.x, second_pt.y));
            if !has_rotation {
                let delta = Vector2::new(second_pt.x - first_pt.x, second_pt.y - first_pt.y);
                if delta.modulus() > f64::EPSILON {
                    ad.rotation = MathHelper::normalize_angle(
                        Vector2::angle(delta) * MathHelper::RAD_TO_DEG,
                    );
                }
            }
        }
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
        let mut mid_raw = Vector3::ZERO;
        let mut has_mid = false;
        let mut has_pt16 = false;
        let mut pt16 = Vector3::ZERO;
        let mut has_pt17 = false;
        let mut pt17 = Vector3::ZERO;
        let mut in_arc_dim_subclass = false;
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                let sub = reader.value().as_str();
                in_unknown_subclass = !Self::is_known_subclass(
                    sub,
                    &[
                        "AcDbEntity",
                        "AcDbDimension",
                        "AcDbAlignedDimension",
                        "AcDbRotatedDimension",
                        "AcDbRadialDimension",
                        "AcDbRadialDimensionLarge",
                        "AcDbDiametricDimension",
                        "AcDbAngularDimension",
                        "AcDb3PointAngularDimension",
                        "AcDb2LineAngularDimension",
                        "AcDbOrdinateDimension",
                        "AcDbArcDimension",
                    ],
                );
                in_arc_dim_subclass = sub.eq_ignore_ascii_case("AcDbArcDimension");
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        d.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut d.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                11 => { mid_raw.x = reader.value().as_f64(); has_mid = true; }
                21 => { mid_raw.y = reader.value().as_f64(); has_mid = true; }
                31 => { mid_raw.z = reader.value().as_f64(); has_mid = true; }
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
                17 => { pt17.x = reader.value().as_f64(); has_pt17 = true; }
                27 => { pt17.y = reader.value().as_f64(); has_pt17 = true; }
                37 => { pt17.z = reader.value().as_f64(); has_pt17 = true; }
                40 => d.leader_length = reader.value().as_f64(),
                41 => {
                    if in_arc_dim_subclass {
                        d.arc_start_parameter = reader.value().as_f64();
                    } else {
                        d.line_spacing_factor = reader.value().as_f64();
                    }
                }
                42 => {
                    if in_arc_dim_subclass {
                        d.arc_end_parameter = reader.value().as_f64();
                    } else {
                        d.measurement = reader.value().as_f64();
                    }
                }
                50 => d.rotation = reader.value().as_f64(),
                51 => d.horizontal_direction = reader.value().as_f64(),
                52 => d.oblique_angle = reader.value().as_f64(),
                53 => d.text_rotation = reader.value().as_f64(),
                70 => {
                    let raw70 = reader.value().as_i16();
                    if in_arc_dim_subclass {
                        d.is_partial = raw70 != 0;
                    } else {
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
                }
                71 => {
                    let v = reader.value().as_i16();
                    if in_arc_dim_subclass {
                        d.has_leader = v != 0;
                    } else if let Some(ap) = MTextAttachmentPoint::from_i16(v) {
                        d.attachment_point = ap;
                    }
                }
                72 if !in_arc_dim_subclass => {
                    if let Some(ls) = MTextLineSpacingStyle::from_i16(reader.value().as_i16()) {
                        d.line_spacing_style = ls;
                    }
                }
                _ => {}
            }
        }
        if has_mid {
            let mid_wcs = if d.common.normal != Vector3::UNIT_Z {
                MathHelper::transform_3d(
                    mid_raw,
                    d.common.normal,
                    crate::coordinate_system::CoordinateSystem::Object,
                    crate::coordinate_system::CoordinateSystem::World,
                )
            } else {
                mid_raw
            };
            d.text_reference_point = Vector2::new(mid_wcs.x, mid_wcs.y);
            d.elevation = mid_wcs.z;
        }
        if has_pt16 {
            if matches!(d.dimension_type, DimensionType::Angular) {
                d.second_arc_definition_point = if d.common.normal != Vector3::UNIT_Z {
                    MathHelper::transform_3d(
                        pt16,
                        d.common.normal,
                        crate::coordinate_system::CoordinateSystem::Object,
                        crate::coordinate_system::CoordinateSystem::World,
                    )
                } else {
                    pt16
                };
            } else if is_arc_dim || matches!(d.dimension_type, DimensionType::ArcLength) {
                d.leader_point1 = Some(pt16);
                d.has_leader = true;
            }
        }
        if has_pt17 && (is_arc_dim || matches!(d.dimension_type, DimensionType::ArcLength)) {
            d.leader_point2 = Some(pt17);
            d.has_leader = true;
        }
        if matches!(d.dimension_type, DimensionType::Radius | DimensionType::Diameter)
            && d.first_reference_point == Vector3::ZERO
            && d.arc_definition_point != Vector3::ZERO
        {
            d.first_reference_point = d.arc_definition_point;
        }
        Self::parse_dimension_style_overrides(&mut d);
        Ok(d)
    }

    fn read_leader(reader: &mut dyn ICodeValueReader) -> Result<Leader> {
        let mut l = Leader::new(Vec::new());
        let mut raw_verts: Vec<Vector3> = Vec::new();
        let mut cur: Option<Vector3> = None;
        let mut saw_hdir = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                3 => l.style = reader.value().as_str().to_string(),
                40 => l.annotation_height = reader.value().as_f64(),
                41 => l.annotation_width = reader.value().as_f64(),
                71 => l.show_arrowhead = reader.value().as_i16() != 0,
                72 => {
                    l.path_type = if reader.value().as_i16() == 1 {
                        LeaderPathType::Spline
                    } else {
                        LeaderPathType::StraightLineSegments
                    };
                }
                73 => l.annotation_type = reader.value().as_i16(),
                74 => l.hookline_direction = reader.value().as_i16(),
                75 => l.has_hookline = reader.value().as_i16() != 0,
                77 => l.line_color = AciColor::from_cad_index(reader.value().as_i16()),
                10 => {
                    if let Some(v) = cur.take() { raw_verts.push(v); }
                    cur = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                20 => { if let Some(v) = &mut cur { v.y = reader.value().as_f64(); } }
                30 => { if let Some(v) = &mut cur { v.z = reader.value().as_f64(); } }
                211 => { l.horizontal_direction.x = reader.value().as_f64(); saw_hdir = true; }
                221 => { l.horizontal_direction.y = reader.value().as_f64(); saw_hdir = true; }
                231 => { l.horizontal_direction.z = reader.value().as_f64(); saw_hdir = true; }
                212 => l.block_offset.x = reader.value().as_f64(),
                222 => l.block_offset.y = reader.value().as_f64(),
                232 => l.block_offset.z = reader.value().as_f64(),
                213 => l.annotation_offset.x = reader.value().as_f64(),
                223 => l.annotation_offset.y = reader.value().as_f64(),
                233 => l.annotation_offset.z = reader.value().as_f64(),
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
        if saw_hdir {
            l.direction = Vector2::new(l.horizontal_direction.x, l.horizontal_direction.y);
        }
        Self::parse_dimension_style_overrides_from_xdata(
            &mut l.common.object,
            &mut l.style_overrides_list,
        );
        Ok(l)
    }

    fn read_mline(reader: &mut dyn ICodeValueReader) -> Result<MLine> {
        struct RawMLineVertex {
            pos_wcs: Vector3,
            dir_wcs: Vector3,
            miter_wcs: Vector3,
            distances: Vec<Vec<f64>>,
            area_fill_params: Vec<Vec<f64>>,
        }
        let mut ml = MLine::new(Vec::new());
        let mut saw_style_name = false;
        let mut raw_verts: Vec<RawMLineVertex> = Vec::new();
        let mut cur: Option<RawMLineVertex> = None;
        let mut start_pt = Vector3::ZERO;
        let mut has_start = false;
        let mut in_unknown_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                in_unknown_subclass = !Self::is_known_subclass(
                    reader.value().as_str(),
                    &["AcDbEntity", "AcDbMline"],
                );
                continue;
            }
            if in_unknown_subclass {
                if reader.code() == 1001 {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_xdata(reader)?;
                        ml.common.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 { break; }
                    advance = false;
                }
                continue;
            }
            if Self::apply_common_code(reader, &mut ml.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                2 => {
                    let s = reader.value().as_str().to_string();
                    if !s.trim().is_empty() {
                        saw_style_name = true;
                    }
                    ml.style = s;
                }
                340 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        ml.style_handle = Some(h);
                    }
                }
                10 => { start_pt.x = reader.value().as_f64(); has_start = true; }
                20 => { start_pt.y = reader.value().as_f64(); has_start = true; }
                30 => { start_pt.z = reader.value().as_f64(); has_start = true; }
                40 => ml.scale = reader.value().as_f64(),
                70 => {
                    if let Some(j) = MLineJustification::from_i16(reader.value().as_i16()) {
                        ml.justification = j;
                    }
                }
                71 => ml.flags = MLineFlags::from_bits_truncate(reader.value().as_i16()),
                73 => ml.element_count = reader.value().as_i16(),
                11 => {
                    if let Some(v) = cur.take() { raw_verts.push(v); }
                    cur = Some(RawMLineVertex {
                        pos_wcs: Vector3::new(reader.value().as_f64(), 0.0, 0.0),
                        dir_wcs: Vector3::UNIT_X,
                        miter_wcs: Vector3::UNIT_Y,
                        distances: Vec::new(),
                        area_fill_params: Vec::new(),
                    });
                }
                21 => { if let Some(v) = &mut cur { v.pos_wcs.y = reader.value().as_f64(); } }
                31 => { if let Some(v) = &mut cur { v.pos_wcs.z = reader.value().as_f64(); } }
                12 => { if let Some(v) = &mut cur { v.dir_wcs.x = reader.value().as_f64(); } }
                22 => { if let Some(v) = &mut cur { v.dir_wcs.y = reader.value().as_f64(); } }
                32 => { if let Some(v) = &mut cur { v.dir_wcs.z = reader.value().as_f64(); } }
                13 => { if let Some(v) = &mut cur { v.miter_wcs.x = reader.value().as_f64(); } }
                23 => { if let Some(v) = &mut cur { v.miter_wcs.y = reader.value().as_f64(); } }
                33 => { if let Some(v) = &mut cur { v.miter_wcs.z = reader.value().as_f64(); } }
                74 => {
                    if let Some(v) = &mut cur {
                        let cap = reader.value().as_i16().max(0) as usize;
                        v.distances.push(Vec::with_capacity(cap));
                    }
                }
                41 => {
                    if let Some(v) = &mut cur {
                        if v.distances.is_empty() {
                            v.distances.push(Vec::new());
                        }
                        if let Some(last) = v.distances.last_mut() {
                            last.push(reader.value().as_f64());
                        }
                    }
                }
                75 => {
                    if let Some(v) = &mut cur {
                        let cap = reader.value().as_i16().max(0) as usize;
                        v.area_fill_params.push(Vec::with_capacity(cap));
                    }
                }
                42 => {
                    if let Some(v) = &mut cur {
                        if v.area_fill_params.is_empty() {
                            v.area_fill_params.push(Vec::new());
                        }
                        if let Some(last) = v.area_fill_params.last_mut() {
                            last.push(reader.value().as_f64());
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(v) = cur { raw_verts.push(v); }
        for (i, raw) in raw_verts.into_iter().enumerate() {
            let (pos_ocs, elev) = MathHelper::transform_wcs_to_ocs(raw.pos_wcs, ml.common.normal);
            if i == 0 {
                ml.elevation = elev;
            }
            let (dir_ocs, _) = MathHelper::transform_wcs_to_ocs(raw.dir_wcs, ml.common.normal);
            let (miter_ocs, _) = MathHelper::transform_wcs_to_ocs(raw.miter_wcs, ml.common.normal);
            ml.vertexes.push(MLineVertex {
                position: pos_ocs,
                direction: dir_ocs,
                miter: miter_ocs,
                distances: raw.distances,
                area_fill_params: raw.area_fill_params,
            });
        }
        if has_start {
            ml.start_point = Some(start_pt);
        }
        if !saw_style_name && ml.style_handle.is_some() {
            ml.style.clear();
        }
        Ok(ml)
    }

    fn read_mesh(reader: &mut dyn ICodeValueReader) -> Result<Mesh> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum MeshPhase {
            Header,
            Faces,
            Edges,
            Creases,
        }
        let mut m = Mesh::new(Vec::new(), Vec::new());
        let mut cur_v: Option<Vector3> = None;
        let mut phase = MeshPhase::Header;
        let mut face_remaining = 0usize;
        let mut cur_face = Vec::new();
        let mut edge_pending_start: Option<i32> = None;
        let mut edges_expected = 0usize;
        let mut crease_idx = 0usize;
        let mut in_derived_subclass = false;

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                if !reader.value().as_str().eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut m.common, in_derived_subclass)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                72 => {
                    m.blend_crease = reader.value().as_i16() != 0;
                }
                91 => {
                    m.subdivision_level = reader.value().as_i32().clamp(0, 255) as u8;
                }
                10 => {
                    if let Some(v) = cur_v.take() { m.vertexes.push(v); }
                    cur_v = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                20 => { if let Some(v) = &mut cur_v { v.y = reader.value().as_f64(); } }
                30 => { if let Some(v) = &mut cur_v { v.z = reader.value().as_f64(); } }
                93 => { phase = MeshPhase::Faces; }
                94 => {
                    phase = MeshPhase::Edges;
                    edges_expected = reader.value().as_i32().max(0) as usize;
                    edge_pending_start = None;
                }
                95 => {
                    phase = MeshPhase::Creases;
                    crease_idx = 0;
                }
                90 if phase == MeshPhase::Faces => {
                    const MAX_MESH_FACE_VERTICES: usize = 65_536;
                    let val = reader.value().as_i32();
                    if face_remaining == 0 {
                        let count = val.max(0) as usize;
                        if count > 0 && count <= MAX_MESH_FACE_VERTICES {
                            face_remaining = count;
                            cur_face = Vec::with_capacity(face_remaining.min(1024));
                        }
                    } else {
                        cur_face.push(val);
                        face_remaining -= 1;
                        if face_remaining == 0 {
                            m.faces.push(std::mem::take(&mut cur_face));
                        }
                    }
                }
                90 if phase == MeshPhase::Edges => {
                    if m.edges.len() < edges_expected {
                        let val = reader.value().as_i32();
                        if let Some(start) = edge_pending_start.take() {
                            m.edges.push(MeshEdge {
                                start_vertex_index: start,
                                end_vertex_index: val,
                                crease: 0.0,
                            });
                        } else {
                            edge_pending_start = Some(val);
                        }
                    }
                }
                140 if phase == MeshPhase::Creases => {
                    if let Some(edge) = m.edges.get_mut(crease_idx) {
                        edge.crease = reader.value().as_f64();
                    }
                    crease_idx += 1;
                }
                _ => {}
            }
        }
        if let Some(v) = cur_v { m.vertexes.push(v); }
        Ok(m)
    }

    fn read_viewport(reader: &mut dyn ICodeValueReader) -> Result<Viewport> {
        let mut vp = Viewport::new();
        let mut sun_ctx = SunOwnerContext::new(
            crate::subclass_marker::SubclassMarker::ENTITY,
            crate::subclass_marker::SubclassMarker::VIEWPORT,
        );
        let mut in_viewport_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            let code = reader.code();
            if code == 1001 {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    vp.common.object.add_xdata(xd);
                }
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            if code == 100 {
                let marker = reader.value().as_str();
                sun_ctx.observe_subclass(marker);
                if marker.eq_ignore_ascii_case(crate::subclass_marker::SubclassMarker::VIEWPORT) {
                    in_viewport_subclass = true;
                }
                continue;
            }
            if code == 102 {
                if sun_ctx.is_public() && !in_viewport_subclass {
                    if Self::read_application_group(
                        reader,
                        &mut vp.common.object,
                        Some(&mut vp.common.reactors),
                    )? {
                        break;
                    }
                } else {
                    sun_ctx.observe_control(reader.value().as_str());
                }
                continue;
            }
            if !sun_ctx.is_public() {
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut vp.common, in_viewport_subclass)? {
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            match reader.code() {
                1 => vp.plot_style_sheet = reader.value().as_str().to_string(),
                10 => vp.center.x = reader.value().as_f64(),
                20 => vp.center.y = reader.value().as_f64(),
                30 => vp.center.z = reader.value().as_f64(),
                40 => vp.width = reader.value().as_f64(),
                41 => vp.height = reader.value().as_f64(),
                43 => vp.front_clip_plane = reader.value().as_f64(),
                44 => vp.back_clip_plane = reader.value().as_f64(),
                50 => vp.snap_angle = reader.value().as_f64(),
                61 => vp.major_grid_lines = Some(reader.value().as_i16()),
                63 => {
                    let idx = reader.value().as_i16();
                    if (0..=256).contains(&idx)
                        && !vp.ambient_light_color.as_ref().is_some_and(|c| c.use_true_color)
                    {
                        vp.ambient_light_color = Some(AciColor::from_cad_index(idx));
                    }
                }
                68 => vp.stacking = reader.value().as_i16(),
                69 => vp.id = reader.value().as_i16(),
                12 => vp.view_center.x = reader.value().as_f64(),
                22 => vp.view_center.y = reader.value().as_f64(),
                13 => vp.snap_base_point.x = reader.value().as_f64(),
                23 => vp.snap_base_point.y = reader.value().as_f64(),
                14 => vp.snap_spacing.x = reader.value().as_f64(),
                24 => vp.snap_spacing.y = reader.value().as_f64(),
                15 => vp.grid_spacing.x = reader.value().as_f64(),
                25 => vp.grid_spacing.y = reader.value().as_f64(),
                16 => vp.view_direction.x = reader.value().as_f64(),
                26 => vp.view_direction.y = reader.value().as_f64(),
                36 => vp.view_direction.z = reader.value().as_f64(),
                17 => vp.view_target.x = reader.value().as_f64(),
                27 => vp.view_target.y = reader.value().as_f64(),
                37 => vp.view_target.z = reader.value().as_f64(),
                42 => vp.lens_length = reader.value().as_f64(),
                45 => vp.view_height = reader.value().as_f64(),
                51 => vp.twist_angle = reader.value().as_f64(),
                71 => vp.ucs_per_viewport = Some(reader.value().as_i16()),
                72 => vp.circle_zoom_percent = reader.value().as_i16(),
                74 => vp.ucs_icon = Some(reader.value().as_i16()),
                79 => vp.ucs_orthographic_type = reader.value().as_i16(),
                90 => vp.status = ViewportStatusFlags::from_bits_truncate(reader.value().as_i32()),
                110 => vp.ucs_origin.x = reader.value().as_f64(),
                120 => vp.ucs_origin.y = reader.value().as_f64(),
                130 => vp.ucs_origin.z = reader.value().as_f64(),
                111 => vp.ucs_x_axis_dir.x = reader.value().as_f64(),
                121 => vp.ucs_x_axis_dir.y = reader.value().as_f64(),
                131 => vp.ucs_x_axis_dir.z = reader.value().as_f64(),
                112 => vp.ucs_y_axis_dir.x = reader.value().as_f64(),
                122 => vp.ucs_y_axis_dir.y = reader.value().as_f64(),
                132 => vp.ucs_y_axis_dir.z = reader.value().as_f64(),
                141 => vp.brightness = Some(reader.value().as_f64()),
                142 => vp.contrast = Some(reader.value().as_f64()),
                146 => vp.elevation = reader.value().as_f64(),
                170 => vp.shade_plot_mode = Some(reader.value().as_i16()),
                281 => vp.render_mode = reader.value().as_i16(),
                282 => vp.default_lighting_type = Some(reader.value().as_i16()),
                292 => vp.default_lighting_on = Some(reader.value().as_bool()),
                331 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        vp.frozen_layers.push(h);
                    }
                }
                332 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.background_handle = Some(h);
                    }
                }
                333 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.shade_plot_handle = Some(h);
                    }
                }
                340 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.clipping_boundary = Some(h);
                    }
                }
                345 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.named_ucs_handle = Some(h);
                    }
                }
                346 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.base_ucs_handle = Some(h);
                    }
                }
                348 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.visual_style_handle = Some(h);
                    }
                }
                361 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() && h != "0" {
                        vp.sun = Some(h);
                    }
                }
                421 => {
                    vp.ambient_light_color =
                        Some(AciColor::from_true_color(reader.value().as_i32()));
                }
                431 => {
                    let s = reader.value().as_str().to_string();
                    if !s.is_empty() {
                        vp.ambient_light_color_name = Some(s);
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut t.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                1 => {
                    let raw = reader.value().as_str().to_string();
                    t.parse_string_representation(&raw);
                }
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
        // Preserve all ACAD DSTYLE overrides (including 140 DIMTXT, 178 DIMCLRT, 340 DIMTXSTY)
        Self::parse_dimension_style_overrides_from_xdata(
            &mut t.common.object,
            &mut t.style_overrides,
        );
        for ov in &t.style_overrides {
            if ov.override_type == DimensionStyleOverrideType::TextHeight {
                if let DimensionStyleOverrideValue::Float64(v) = ov.value {
                    t.text_height = v;
                }
            }
        }
        Ok(t)
    }

    fn read_shape(reader: &mut dyn ICodeValueReader) -> Result<Shape> {
        let mut s = Shape::new("", "", Vector3::ZERO, 1.0);
        let mut ocs_pos = Vector3::ZERO;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut s.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut img.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                360 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        img.reactor_handle = Some(h);
                    }
                }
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
                290 => img.clip_mode_inverted = reader.value().as_bool(),
                _ => {}
            }
        }
        if let Some(p) = cur_clip { clip_verts.push(p); }
        img.image_size = Vector2::new(img_w, img_h);
        if btype == ClippingBoundaryType::Polygonal
            && clip_verts.len() > 1
            && (clip_verts[0].x - clip_verts[clip_verts.len() - 1].x).abs() <= 1e-12
            && (clip_verts[0].y - clip_verts[clip_verts.len() - 1].y).abs() <= 1e-12
        {
            clip_verts.pop();
        }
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut w.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                70 => {
                    w.display_options =
                        ImageDisplayFlags::from_bits_truncate(reader.value().as_i16());
                }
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
                280 => w.clipping = reader.value().as_i16() != 0,
                281 => w.brightness = reader.value().as_i16(),
                282 => w.contrast = reader.value().as_i16(),
                283 => w.fade = reader.value().as_i16(),
                290 => w.clip_mode_inverted = reader.value().as_bool(),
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
                let normal = Vector3::normalize_finite_direction(Vector3::cross_product(u, v))
                    .unwrap_or(Vector3::UNIT_Z);
                w.transform_by(
                    crate::matrix3::Matrix3::new(
                        u.x, v.x, normal.x,
                        u.y, v.y, normal.y,
                        u.z, v.z, normal.z,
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
        let mut ocs_pos = Vector3::ZERO;
        let mut clip_verts: Vec<Vector2> = Vec::new();
        let mut cur_clip: Option<Vector2> = None;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut u.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                340 => u.definition_handle = Some(reader.value().as_str().to_string()),
                10 => ocs_pos.x = reader.value().as_f64(),
                20 => ocs_pos.y = reader.value().as_f64(),
                30 => ocs_pos.z = reader.value().as_f64(),
                11 => {
                    if let Some(p) = cur_clip.take() {
                        clip_verts.push(p);
                    }
                    cur_clip = Some(Vector2::new(reader.value().as_f64(), 0.0));
                }
                21 => {
                    if let Some(p) = &mut cur_clip {
                        p.y = reader.value().as_f64();
                    }
                }
                41 => u.scale.x = reader.value().as_f64(),
                42 => u.scale.y = reader.value().as_f64(),
                43 => u.scale_z_value = reader.value().as_f64(),
                50 => u.rotation = reader.value().as_f64(),
                280 => u.display_options = UnderlayDisplayFlags::from_bits_truncate(reader.value().as_i16()),
                281 => u.contrast = reader.value().as_i16(),
                282 => u.fade = reader.value().as_i16(),
                _ => {}
            }
        }
        u.position = MathHelper::transform_3d(
            ocs_pos,
            u.common.normal,
            crate::coordinate_system::CoordinateSystem::Object,
            crate::coordinate_system::CoordinateSystem::World,
        );
        if let Some(p) = cur_clip {
            clip_verts.push(p);
        }
        if !clip_verts.is_empty() {
            let btype = if clip_verts.len() == 2 {
                ClippingBoundaryType::Rectangular
            } else {
                ClippingBoundaryType::Polygonal
            };
            u.clipping_boundary = Some(ClippingBoundary {
                boundary_type: btype,
                vertexes: clip_verts,
            });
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
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
        let mut row_heights = Vec::new();
        let mut col_widths = Vec::new();
        let mut raw_cells: Vec<StoredTableCell> = Vec::new();
        let mut cur_cell: Option<StoredTableCell> = None;
        let mut legacy_texts: Vec<String> = Vec::new();
        let mut in_derived_subclass = false;
        let mut in_table_subclass = false;
        let finalize_cell = |mut cell: StoredTableCell| -> StoredTableCell {
            if cell.text.starts_with('=') {
                cell.formula = Some(cell.text.clone());
                cell.value = TableCellValue::Formula(cell.text.clone());
            } else if !cell.text.is_empty() {
                cell.value = TableCellValue::Text(cell.text.clone());
            } else {
                cell.value = TableCellValue::Empty;
            }
            cell
        };
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            let code = reader.code();
            if code == 100 {
                let sub = reader.value().as_str();
                if !sub.eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                if sub.eq_ignore_ascii_case("AcDbTable") {
                    in_table_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut t.common, in_derived_subclass)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            if in_table_subclass && code == 171 {
                if let Some(prev) = cur_cell.take() {
                    raw_cells.push(finalize_cell(prev));
                }
                let idx = raw_cells.len();
                let cols = t.column_count.max(1);
                cur_cell = Some(StoredTableCell {
                    row: idx / cols,
                    column: idx % cols,
                    cell_type: reader.value().as_i16(),
                    stored_flags: 0,
                    text: String::new(),
                    formula: None,
                    field_handle: None,
                    value: TableCellValue::Empty,
                    block_name: None,
                    tags: Vec::new(),
                });
                continue;
            }
            if let Some(cell) = &mut cur_cell {
                match code {
                    172 => cell.stored_flags = i32::from(reader.value().as_i16()),
                    302 | 303 | 1 => cell.text.push_str(reader.value().as_str()),
                    340 => {
                        let h = reader.value().as_str().trim().to_string();
                        if !h.is_empty() {
                            if cell.cell_type == 2 {
                                cell.block_name = Some(h);
                            } else if cell.field_handle.is_none() {
                                cell.field_handle = Some(h);
                            }
                        }
                    }
                    344 => {
                        let h = reader.value().as_str().trim().to_string();
                        if !h.is_empty() {
                            cell.field_handle = Some(h);
                        }
                    }
                    173 | 175 | 176 | 170 | 144 | 62 | 63 | 64 | 7 | 145 | 90 | 93 | 94 | 300 | 304 => {
                        cell.tags
                            .push((i32::from(code), reader.value().to_string_value()));
                    }
                    _ => {}
                }
            } else {
                match code {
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
                    342 => {
                        let s = reader.value().as_str().trim();
                        if !s.is_empty() {
                            t.table_style = s.to_string();
                        }
                    }
                    343 => {
                        let h = reader.value().as_str().trim().to_string();
                        if !h.is_empty() {
                            t.backing_content = Some(h.clone());
                            t.stored_backing_content = Some(h);
                        }
                    }
                    1 => legacy_texts.push(reader.value().as_str().to_string()),
                    _ => {}
                }
            }
        }
        if let Some(prev) = cur_cell.take() {
            raw_cells.push(finalize_cell(prev));
        }
        if !row_heights.is_empty() { t.row_heights = row_heights; }
        if !col_widths.is_empty() { t.column_widths = col_widths; }
        let total = t.row_count * t.column_count;
        t.cells.clear();
        if !raw_cells.is_empty() {
            let cols = t.column_count.max(1);
            for (idx, mut cell) in raw_cells.into_iter().enumerate() {
                cell.row = idx / cols;
                cell.column = idx % cols;
                t.cells.push(cell);
            }
            while t.cells.len() < total {
                let idx = t.cells.len();
                t.cells.push(StoredTableCell::text(idx / cols, idx % cols, ""));
            }
        } else {
            let cols = t.column_count.max(1);
            for idx in 0..total {
                let txt = legacy_texts.get(idx).cloned().unwrap_or_default();
                t.cells.push(StoredTableCell::text(idx / cols, idx % cols, txt));
            }
        }
        Ok(t)
    }

    fn read_multileader(reader: &mut dyn ICodeValueReader) -> Result<MultiLeader> {
        let mut ml = MultiLeader::with_mtext("", Vector3::ZERO, Vec::new());
        ml.leaders.clear();
        let mut in_mleader_subclass = false;
        let mut in_context_data = false;
        let mut seen_context_data_end = false;
        let mut in_leader = false;
        let mut in_leader_line = false;
        let mut cur_node: Option<MLeaderLeaderNode> = None;
        let mut cur_line: Option<MLeaderLeaderLine> = None;
        let mut cur_pt: Option<Vector3> = None;
        let mut pending_arrow_idx: Option<i32> = None;
        let mut cur_block_attr: Option<MLeaderBlockAttribute> = None;

        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            let code = reader.code();
            if code == 1001 {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_xdata(reader)?;
                    ml.common.object.add_xdata(xd);
                }
                if reader.is_eof() || reader.code() == 0 {
                    break;
                }
                advance = false;
                continue;
            }
            if !in_mleader_subclass {
                if code == 100 && reader.value().as_str().eq_ignore_ascii_case("AcDbMLeader") {
                    in_mleader_subclass = true;
                    continue;
                }
                if Self::apply_common_code(reader, &mut ml.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            }
            match code {
                300 => {
                    if reader.value().as_str().eq_ignore_ascii_case("CONTEXT_DATA{") {
                        in_context_data = true;
                    }
                }
                301 => {
                    if in_context_data {
                        if let Some(pt) = cur_pt.take() {
                            if let Some(l) = &mut cur_line { l.points.push(pt); }
                        }
                        if let Some(l) = cur_line.take() {
                            if let Some(n) = &mut cur_node { n.leader_lines.push(l); }
                        }
                        if let Some(n) = cur_node.take() {
                            ml.leaders.push(n);
                        }
                        in_leader_line = false;
                        in_leader = false;
                        in_context_data = false;
                        seen_context_data_end = true;
                    }
                }
                302 => {
                    let s = reader.value().as_str();
                    if in_context_data && s.eq_ignore_ascii_case("LEADER{") {
                        in_leader = true;
                        cur_node = Some(MLeaderLeaderNode::default());
                    } else if !in_context_data && seen_context_data_end {
                        if let Some(mut ba) = cur_block_attr.take() {
                            ba.text = s.to_string();
                            ml.block_attributes.push(ba);
                        }
                    }
                }
                303 => {
                    if in_leader {
                        if let Some(pt) = cur_pt.take() {
                            if let Some(l) = &mut cur_line { l.points.push(pt); }
                        }
                        if let Some(l) = cur_line.take() {
                            if let Some(n) = &mut cur_node { n.leader_lines.push(l); }
                        }
                        if let Some(n) = cur_node.take() { ml.leaders.push(n); }
                        in_leader_line = false;
                        in_leader = false;
                    }
                }
                304 => {
                    let s = reader.value().as_str();
                    if in_leader && s.eq_ignore_ascii_case("LEADER_LINE{") {
                        in_leader_line = true;
                        cur_line = Some(MLeaderLeaderLine { points: Vec::new(), index: 0 });
                    } else if in_context_data && !in_leader && !in_leader_line {
                        ml.text.push_str(s);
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
                270 if !in_context_data => {
                    let v = reader.value().as_i16();
                    ml.version = v;
                    ml.stored_version = v;
                }
                271 if !in_context_data => ml.attachment_direction_271 = Some(reader.value().as_i16()),
                272 => {
                    let v = reader.value().as_i16();
                    ml.bottom_attachment_272 = Some(v);
                }
                273 => {
                    let v = reader.value().as_i16();
                    ml.top_attachment_273 = Some(v);
                }
                340 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        if in_context_data && !in_leader && !in_leader_line {
                            ml.text_style_handle = Some(h);
                        } else if !in_context_data {
                            ml.style_handle = Some(h);
                        }
                    }
                }
                341 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        if !in_context_data {
                            ml.leader_linetype_handle = Some(h);
                        } else if !in_leader && !in_leader_line && ml.block_handle.is_none() {
                            ml.block_handle = Some(h);
                        }
                    }
                }
                342 if !in_context_data => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        ml.arrowhead_handle = Some(h);
                    }
                }
                344 if in_context_data && !in_leader && !in_leader_line => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        ml.block_handle = Some(h);
                    }
                }
                170 if !in_context_data => ml.leader_line_type = reader.value().as_i16(),
                171 => {
                    let v = reader.value().as_i16();
                    if in_context_data && !in_leader && !in_leader_line {
                        ml.text_attachment = v;
                    } else if !in_context_data {
                        if let Some(lw) = Lineweight::from_i16(v) {
                            ml.leader_line_weight = lw;
                        }
                    }
                }
                172 => {
                    let v = reader.value().as_i16();
                    if in_context_data && !in_leader && !in_leader_line {
                        ml.text_flow_direction = v;
                    } else if !in_context_data {
                        if let Some(ct) = MLeaderContentType::from_i16(v) {
                            ml.content_type = ct;
                        }
                    }
                }
                173 if !in_context_data => ml.text_left_attachment = Some(reader.value().as_i16()),
                174 if !in_context_data => ml.text_right_attachment = Some(reader.value().as_i16()),
                175 if !in_context_data => ml.text_angle_type = Some(reader.value().as_i16()),
                176 if !in_context_data => ml.text_alignment = Some(reader.value().as_i16()),
                178 if !in_context_data => ml.text_attachment_direction = Some(reader.value().as_i16()),
                90 => {
                    if in_leader && !in_leader_line {
                        if let Some(n) = &mut cur_node {
                            n.index = reader.value().as_i32();
                        }
                    } else if in_context_data && !in_leader && !in_leader_line {
                        ml.text_color = Self::decode_ac_cm_entity_color(reader.value().as_i32());
                    }
                }
                91 => {
                    if in_leader_line {
                        if let Some(l) = &mut cur_line {
                            l.index = reader.value().as_i32();
                        }
                    } else if in_context_data && !in_leader {
                        ml.background_fill_color =
                            Some(Self::decode_ac_cm_entity_color(reader.value().as_i32()));
                    } else if !in_context_data {
                        ml.leader_line_color = Self::decode_ac_cm_entity_color(reader.value().as_i32());
                    }
                }
                92 if in_context_data && !in_leader && !in_leader_line => {
                    ml.background_transparency = reader.value().as_i32();
                }
                93 if in_context_data && !in_leader && !in_leader_line => {
                    ml.block_color = Self::decode_ac_cm_entity_color(reader.value().as_i32());
                }
                94 if !in_context_data => {
                    pending_arrow_idx = Some(reader.value().as_i32());
                }
                95 if !in_context_data => {
                    ml.override_flags = reader.value().as_i32();
                }
                141 if in_context_data && !in_leader && !in_leader_line => {
                    ml.background_scale_factor = reader.value().as_f64();
                }
                345 if !in_context_data => {
                    let bh = reader.value().as_str().trim().to_string();
                    if !bh.is_empty() {
                        ml.arrow_heads.push(MLeaderArrowHead {
                            index: pending_arrow_idx.take().unwrap_or(0),
                            block_handle: bh,
                        });
                    }
                }
                330 if !in_context_data && seen_context_data_end => {
                    if let Some(ba) = cur_block_attr.take() {
                        ml.block_attributes.push(ba);
                    }
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        cur_block_attr = Some(MLeaderBlockAttribute {
                            attribute_definition_handle: h,
                            index: 0,
                            width: 0.0,
                            text: String::new(),
                        });
                    }
                }
                177 if !in_context_data && seen_context_data_end => {
                    if let Some(ba) = &mut cur_block_attr {
                        ba.index = reader.value().as_i16();
                    } else {
                        ml.block_connection_type = Some(reader.value().as_i16());
                    }
                }
                44 if !in_context_data && seen_context_data_end => {
                    if let Some(ba) = &mut cur_block_attr {
                        ba.width = reader.value().as_f64();
                    }
                }
                290 => {
                    let b = reader.value().as_bool();
                    if in_leader && !in_leader_line {
                        if let Some(n) = &mut cur_node {
                            n.has_last_leader_line_point = b;
                        }
                    } else if !in_context_data {
                        ml.enable_landing = b;
                    }
                }
                291 => {
                    let b = reader.value().as_bool();
                    if in_leader && !in_leader_line {
                        if let Some(n) = &mut cur_node {
                            n.has_dogleg_vector = b;
                        }
                    } else if in_context_data && !in_leader {
                        ml.use_background_fill = b;
                    } else if !in_context_data {
                        ml.enable_dogleg = b;
                    }
                }
                292 if in_context_data && !in_leader && !in_leader_line => {
                    ml.use_background_mask_fill = reader.value().as_bool();
                }
                40 => {
                    if in_leader && !in_leader_line {
                        if let Some(n) = &mut cur_node { n.dogleg_length = reader.value().as_f64(); }
                    } else if in_context_data && !in_leader {
                        ml.content_scale = reader.value().as_f64();
                    } else if !in_context_data {
                        ml.entity_scale = Some(reader.value().as_f64());
                    }
                }
                41 => {
                    if in_context_data && !in_leader && !in_leader_line {
                        ml.text_height = reader.value().as_f64();
                    } else if !in_context_data {
                        ml.dogleg_length = Some(reader.value().as_f64());
                    }
                }
                42 => {
                    if in_context_data && !in_leader && !in_leader_line {
                        ml.text_rotation = reader.value().as_f64();
                    } else if !in_context_data {
                        ml.arrowhead_size = reader.value().as_f64();
                    }
                }
                43 if in_context_data && !in_leader && !in_leader_line => {
                    ml.text_width = reader.value().as_f64();
                }
                45 => {
                    ml.landing_gap = Some(reader.value().as_f64());
                }
                46 if in_context_data && !in_leader && !in_leader_line => {
                    ml.block_rotation = reader.value().as_f64();
                }
                47 if in_context_data && !in_leader && !in_leader_line => {
                    if ml.block_transform.len() < 16 {
                        ml.block_transform.push(reader.value().as_f64());
                    }
                }
                10 => {
                    if in_leader_line {
                        if let Some(pt) = cur_pt.take() {
                            if let Some(l) = &mut cur_line { l.points.push(pt); }
                        }
                        cur_pt = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.x = reader.value().as_f64(); }
                    } else if in_context_data {
                        ml.content_base_point.x = reader.value().as_f64();
                    }
                }
                20 => {
                    if in_leader_line {
                        if let Some(pt) = &mut cur_pt { pt.y = reader.value().as_f64(); }
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.y = reader.value().as_f64(); }
                    } else if in_context_data {
                        ml.content_base_point.y = reader.value().as_f64();
                    }
                }
                30 => {
                    if in_leader_line {
                        if let Some(pt) = &mut cur_pt { pt.z = reader.value().as_f64(); }
                    } else if in_leader {
                        if let Some(n) = &mut cur_node { n.last_leader_line_point.z = reader.value().as_f64(); }
                    } else if in_context_data {
                        ml.content_base_point.z = reader.value().as_f64();
                    }
                }
                11 if in_leader && !in_leader_line => {
                    if let Some(n) = &mut cur_node { n.dogleg_vector.x = reader.value().as_f64(); }
                }
                21 if in_leader && !in_leader_line => {
                    if let Some(n) = &mut cur_node { n.dogleg_vector.y = reader.value().as_f64(); }
                }
                31 if in_leader && !in_leader_line => {
                    if let Some(n) = &mut cur_node { n.dogleg_vector.z = reader.value().as_f64(); }
                }
                12 if in_context_data && !in_leader => ml.text_location.x = reader.value().as_f64(),
                22 if in_context_data && !in_leader => ml.text_location.y = reader.value().as_f64(),
                32 if in_context_data && !in_leader => ml.text_location.z = reader.value().as_f64(),
                13 if in_context_data && !in_leader => ml.text_direction.x = reader.value().as_f64(),
                23 if in_context_data && !in_leader => ml.text_direction.y = reader.value().as_f64(),
                33 if in_context_data && !in_leader => ml.text_direction.z = reader.value().as_f64(),
                15 if in_context_data && !in_leader => ml.block_position.x = reader.value().as_f64(),
                25 if in_context_data && !in_leader => ml.block_position.y = reader.value().as_f64(),
                35 if in_context_data && !in_leader => ml.block_position.z = reader.value().as_f64(),
                16 if in_context_data && !in_leader => ml.block_scale.x = reader.value().as_f64(),
                26 if in_context_data && !in_leader => ml.block_scale.y = reader.value().as_f64(),
                36 if in_context_data && !in_leader => ml.block_scale.z = reader.value().as_f64(),
                _ => {}
            }
        }
        if let Some(ba) = cur_block_attr {
            ml.block_attributes.push(ba);
        }
        Ok(ml)
    }

    fn read_light(reader: &mut dyn ICodeValueReader) -> Result<Light> {
        let mut l = Light::new("", LightType::Point, Vector3::ZERO);
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if Self::apply_common_code(reader, &mut l.common)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                73 => {
                    l.shadow_type = if reader.value().as_i16() == 1 {
                        LightShadowType::ShadowMap
                    } else {
                        LightShadowType::RayTraced
                    };
                }
                90 => l.version_number = reader.value().as_i32(),
                280 => l.shadow_map_size = reader.value().as_i16(),
                281 => l.shadow_map_softness = reader.value().as_i16(),
                293 => l.cast_shadows = reader.value().as_bool(),
                _ => {}
            }
        }
        Ok(l)
    }

    fn read_ole2_frame(reader: &mut dyn ICodeValueReader) -> Result<Ole2Frame> {
        let mut f = Ole2Frame::new(Vector3::ZERO, Vector3::ZERO, Vec::new());
        let mut in_derived_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                if !reader.value().as_str().eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut f.common, in_derived_subclass)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                310 if in_derived_subclass => {
                    let b = reader.value().as_bytes();
                    if !b.is_empty() {
                        f.binary_data.extend_from_slice(b);
                    } else if let Some(dec) = decode_hex(reader.value().as_str()) {
                        f.binary_data.extend_from_slice(&dec);
                    }
                }
                1 => {} // "OLE" terminator
                _ => {}
            }
        }
        Ok(f)
    }

    fn read_ole_frame(reader: &mut dyn ICodeValueReader) -> Result<OleFrame> {
        let mut f = OleFrame::new(Vec::new());
        let mut in_derived_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                if !reader.value().as_str().eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut f.common, in_derived_subclass)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
            match reader.code() {
                70 => f.ole_version = reader.value().as_i16(),
                310 if in_derived_subclass => {
                    let b = reader.value().as_bytes();
                    if !b.is_empty() {
                        f.binary_data.extend_from_slice(b);
                    } else if let Some(dec) = decode_hex(reader.value().as_str()) {
                        f.binary_data.extend_from_slice(&dec);
                    }
                }
                1 => {} // "OLE" terminator
                _ => {}
            }
        }
        Ok(f)
    }

    fn read_section_entity(reader: &mut dyn ICodeValueReader) -> Result<Section> {
        let mut s = Section::new("", Vec::new());
        let mut cur_v: Option<Vector3> = None;
        let mut cur_bv: Option<Vector3> = None;
        let mut in_derived_subclass = false;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.code() == 0 { break; }
            if reader.code() == 100 {
                if !reader.value().as_str().eq_ignore_ascii_case("AcDbEntity") {
                    in_derived_subclass = true;
                }
                continue;
            }
            if Self::apply_common_code_scoped(reader, &mut s.common, in_derived_subclass)? { if reader.is_eof() || reader.code() == 0 { break; } advance = false; continue; }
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
                63 => {
                    if !s.indicator_color.use_true_color {
                        s.indicator_color = AciColor::from_cad_index(reader.value().as_i16());
                    }
                }
                421 => {
                    let raw = reader.value().as_i32();
                    s.native_indicator_color = Some(raw);
                    s.indicator_color = AciColor::from_true_color(raw);
                }
                431 => s.indicator_color_name = reader.value().as_str().to_string(),
                11 => {
                    if let Some(v) = cur_v.take() { s.vertices.push(v); }
                    cur_v = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                21 => { if let Some(v) = &mut cur_v { v.y = reader.value().as_f64(); } }
                31 => { if let Some(v) = &mut cur_v { v.z = reader.value().as_f64(); } }
                12 => {
                    if let Some(v) = cur_bv.take() { s.back_line_vertices.push(v); }
                    cur_bv = Some(Vector3::new(reader.value().as_f64(), 0.0, 0.0));
                }
                22 => { if let Some(v) = &mut cur_bv { v.y = reader.value().as_f64(); } }
                32 => { if let Some(v) = &mut cur_bv { v.z = reader.value().as_f64(); } }
                360 => {
                    let h = reader.value().as_str().trim().to_string();
                    if !h.is_empty() {
                        s.geometry_settings = Some(h);
                    }
                }
                _ => {}
            }
        }
        if let Some(v) = cur_v { s.vertices.push(v); }
        if let Some(v) = cur_bv { s.back_line_vertices.push(v); }
        Ok(s)
    }

    fn read_opaque(reader: &mut dyn ICodeValueReader, entity_name: &str) -> Result<DxfOpaqueEntity> {
        let mut tags = Vec::new();
        let mut common = EntityCommon::new(EntityType::Opaque, "");
        common.object.code_name = entity_name.to_string();
        let mut in_app_group = 0usize;
        while reader.next()? {
            if reader.code() == 0 { break; }
            let c = reader.code();
            let v = reader.value().to_string_value();
            if c == 102 {
                if v.starts_with('{') {
                    in_app_group += 1;
                } else if v == "}" && in_app_group > 0 {
                    in_app_group -= 1;
                }
            } else if in_app_group == 0 {
                if c == 5 { common.object.handle = Some(v.clone()); }
                if c == 8 { common.layer = v.clone(); }
                if c == 67 { common.is_paper_space = reader.value().as_i16() != 0; }
                if c == 330 && common.object.owner_handle.is_none() {
                    common.object.owner_handle = Some(v.clone());
                }
            }
            tags.push(DxfTag::new(c, v));
        }
        let mut o = DxfOpaqueEntity::new(entity_name, tags);
        o.common = common;
        Ok(o)
    }

    fn strip_dstyle_records(records: &[XDataRecord]) -> Vec<XDataRecord> {
        let mut out = Vec::with_capacity(records.len());
        let mut i = 0usize;
        while i < records.len() {
            let rec = &records[i];
            if rec.code == XDataCode::String
                && matches!(&rec.value, XDataValue::String(s) if s.eq_ignore_ascii_case("DSTYLE"))
            {
                i += 1;
                if let Some(next) = records.get(i) {
                    if next.code == XDataCode::ControlString
                        && matches!(&next.value, XDataValue::String(s) if s == "{")
                    {
                        let mut depth = 1usize;
                        i += 1;
                        while i < records.len() && depth > 0 {
                            if records[i].code == XDataCode::ControlString {
                                if let XDataValue::String(ref s) = records[i].value {
                                    if s == "{" {
                                        depth += 1;
                                    } else if s == "}" {
                                        depth -= 1;
                                    }
                                }
                            }
                            i += 1;
                        }
                    }
                }
                continue;
            }
            out.push(rec.clone());
            i += 1;
        }
        out
    }

    fn parse_dimension_style_overrides(d: &mut Dimension) {
        Self::parse_dimension_style_overrides_from_xdata(
            &mut d.common.object,
            &mut d.style_overrides_list,
        );
    }

    fn parse_dimension_style_overrides_from_xdata(
        obj: &mut crate::dxf_object::DxfObject,
        out: &mut Vec<DimensionStyleOverride>,
    ) {
        let Some(acad_key) = obj
            .x_data
            .keys()
            .find(|k| k.eq_ignore_ascii_case("ACAD"))
            .cloned()
        else {
            return;
        };
        let recs: Vec<XDataRecord> = match obj.x_data.get(&acad_key) {
            Some(acad) => acad.x_data_record.clone(),
            None => return,
        };
        let mut i = 0usize;
        let mut in_dstyle = false;
        let mut saw_dstyle = false;
        let mut depth = 0usize;
        let mut dimtol: Option<bool> = None;
        let mut dimlim: Option<bool> = None;
        let mut basic_from_gap = false;
        let mut dimsah: Option<bool> = None;
        let mut dstyle_342: Option<Option<String>> = None;
        let mut dstyle_343: Option<Option<String>> = None;
        let mut dstyle_344: Option<Option<String>> = None;
        let mut saw_277 = false;
        let mut saw_289 = false;
        let mut saw_279 = false;
        let mut dimunit_270: Option<i16> = None;
        let mut dimfit_287: Option<i16> = None;

        while i < recs.len() {
            let rec = &recs[i];
            if !in_dstyle {
                if rec.code == XDataCode::String {
                    if let XDataValue::String(ref s) = rec.value {
                        if s.eq_ignore_ascii_case("DSTYLE") {
                            in_dstyle = true;
                            saw_dstyle = true;
                        }
                    }
                }
                i += 1;
                continue;
            }
            if rec.code == XDataCode::ControlString {
                if let XDataValue::String(ref s) = rec.value {
                    if s == "{" {
                        depth += 1;
                    } else if s == "}" {
                        if depth <= 1 {
                            break;
                        }
                        depth -= 1;
                    }
                }
                i += 1;
                continue;
            }
            if depth > 0 && rec.code == XDataCode::Int16 {
                if let XDataValue::Int16(dim_code) = rec.value {
                    if let Some(val_rec) = recs.get(i + 1) {
                        match dim_code {
                            71 => {
                                if let XDataValue::Int16(v) = val_rec.value {
                                    dimtol = Some(v != 0);
                                }
                            }
                            72 => {
                                if let XDataValue::Int16(v) = val_rec.value {
                                    dimlim = Some(v != 0);
                                }
                            }
                            147 => {
                                if let XDataValue::Real(v) = val_rec.value {
                                    if v < 0.0 {
                                        basic_from_gap = true;
                                    }
                                }
                            }
                            173 => {
                                if let XDataValue::Int16(v) = val_rec.value {
                                    dimsah = Some(v != 0);
                                }
                            }
                            270 => {
                                if let XDataValue::Int16(v) = val_rec.value {
                                    dimunit_270 = Some(v);
                                }
                            }
                            277 => saw_277 = true,
                            279 => saw_279 = true,
                            287 => {
                                if let XDataValue::Int16(v) = val_rec.value {
                                    dimfit_287 = Some(v);
                                }
                            }
                            289 => saw_289 = true,
                            342 => {
                                if let XDataValue::String(ref s) = val_rec.value {
                                    let t = s.trim();
                                    dstyle_342 = if t.is_empty() || t == "0" || t == "." {
                                        Some(None)
                                    } else {
                                        Some(Some(t.to_string()))
                                    };
                                }
                            }
                            343 => {
                                if let XDataValue::String(ref s) = val_rec.value {
                                    let t = s.trim();
                                    dstyle_343 = if t.is_empty() || t == "0" || t == "." {
                                        Some(None)
                                    } else {
                                        Some(Some(t.to_string()))
                                    };
                                }
                            }
                            344 => {
                                if let XDataValue::String(ref s) = val_rec.value {
                                    let t = s.trim();
                                    dstyle_344 = if t.is_empty() || t == "0" || t == "." {
                                        Some(None)
                                    } else {
                                        Some(Some(t.to_string()))
                                    };
                                }
                            }
                            _ => {}
                        }
                        Self::apply_dstyle_override(dim_code, val_rec, out);
                        i += 2;
                        continue;
                    }
                }
            }
            i += 1;
        }
        if saw_dstyle {
            if let Some(acad) = obj.x_data.get_mut(&acad_key) {
                acad.x_data_record = Self::strip_dstyle_records(&acad.x_data_record);
                if acad.x_data_record.is_empty() {
                    obj.x_data.shift_remove(&acad_key);
                }
            }
        }
        // Reconcile 173 (DIMSAH) with 342/343/344 arrow block overrides.
        if let Some(separate) = dimsah {
            if !separate {
                if let Some(shared) = dstyle_342 {
                    out.retain(|o| {
                        o.override_type != DimensionStyleOverrideType::DimArrow1
                            && o.override_type != DimensionStyleOverrideType::DimArrow2
                    });
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::DimArrow1,
                        value: DimensionStyleOverrideValue::OptionalString(shared.clone()),
                    });
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::DimArrow2,
                        value: DimensionStyleOverrideValue::OptionalString(shared),
                    });
                }
            } else {
                if let Some(a1) = dstyle_343 {
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::DimArrow1);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::DimArrow1,
                        value: DimensionStyleOverrideValue::OptionalString(a1),
                    });
                }
                if let Some(a2) = dstyle_344 {
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::DimArrow2);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::DimArrow2,
                        value: DimensionStyleOverrideValue::OptionalString(a2),
                    });
                }
            }
        }
        // Legacy R14 270 (DIMUNIT) fallback when 277 (DIMLUNIT) is absent.
        if !saw_277 {
            if let Some(v) = dimunit_270 {
                let (unit, frac) = match v {
                    1 => (Some(LinearUnitType::Scientific), None),
                    2 => (Some(LinearUnitType::Decimal), None),
                    3 => (Some(LinearUnitType::Engineering), None),
                    4 => (Some(LinearUnitType::Architectural), Some(FractionFormatType::Horizontal)),
                    5 => (Some(LinearUnitType::Fractional), Some(FractionFormatType::Horizontal)),
                    6 => (Some(LinearUnitType::Architectural), Some(FractionFormatType::NotStacked)),
                    7 => (Some(LinearUnitType::Fractional), Some(FractionFormatType::NotStacked)),
                    8 => (Some(LinearUnitType::WindowsDesktop), None),
                    _ => (None, None),
                };
                if let Some(u) = unit {
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::DimLengthUnits);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::DimLengthUnits,
                        value: DimensionStyleOverrideValue::LinearUnitType(u),
                    });
                }
                if let Some(f) = frac {
                    if !out.iter().any(|o| o.override_type == DimensionStyleOverrideType::FractionalType) {
                        out.push(DimensionStyleOverride {
                            override_type: DimensionStyleOverrideType::FractionalType,
                            value: DimensionStyleOverrideValue::FractionFormatType(f),
                        });
                    }
                }
            }
        }
        // Legacy R14 287 (DIMFIT) fallback when 289 (DIMATFIT) / 279 (DIMTMOVE) are absent.
        if let Some(v) = dimfit_287 {
            match v {
                0..=3 if !saw_289 => {
                    let fo = match v {
                        0 => DimensionStyleFitOptions::TextAndArrows,
                        1 => DimensionStyleFitOptions::TextFirst,
                        2 => DimensionStyleFitOptions::ArrowsFirst,
                        _ => DimensionStyleFitOptions::BestFit,
                    };
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::FitOptions);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::FitOptions,
                        value: DimensionStyleOverrideValue::FitOptions(fo),
                    });
                }
                4 if !saw_279 => {
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::FitTextMove);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::FitTextMove,
                        value: DimensionStyleOverrideValue::FitTextMove(
                            DimensionStyleFitTextMove::OverDimLineWithLeader,
                        ),
                    });
                }
                5 if !saw_279 => {
                    out.retain(|o| o.override_type != DimensionStyleOverrideType::FitTextMove);
                    out.push(DimensionStyleOverride {
                        override_type: DimensionStyleOverrideType::FitTextMove,
                        value: DimensionStyleOverrideValue::FitTextMove(
                            DimensionStyleFitTextMove::OverDimLineWithoutLeader,
                        ),
                    });
                }
                _ => {}
            }
        }
        if dimlim == Some(true) {
            out.retain(|o| o.override_type != DimensionStyleOverrideType::TolerancesDisplayMethod);
            out.push(DimensionStyleOverride {
                override_type: DimensionStyleOverrideType::TolerancesDisplayMethod,
                value: DimensionStyleOverrideValue::TolerancesDisplayMethod(
                    DimensionStyleTolerancesDisplayMethod::Limits,
                ),
            });
        } else if dimtol == Some(true) {
            let upper = out.iter().find_map(|o| match (&o.override_type, &o.value) {
                (
                    DimensionStyleOverrideType::TolerancesUpperLimit,
                    DimensionStyleOverrideValue::Float64(v),
                ) => Some(*v),
                _ => None,
            });
            let lower = out.iter().find_map(|o| match (&o.override_type, &o.value) {
                (
                    DimensionStyleOverrideType::TolerancesLowerLimit,
                    DimensionStyleOverrideValue::Float64(v),
                ) => Some(*v),
                _ => None,
            });
            let method = match (upper, lower) {
                (Some(u), Some(l)) if (u - l).abs() > f64::EPSILON => {
                    DimensionStyleTolerancesDisplayMethod::Deviation
                }
                (None, Some(l)) if l.abs() > f64::EPSILON => {
                    DimensionStyleTolerancesDisplayMethod::Deviation
                }
                _ => DimensionStyleTolerancesDisplayMethod::Symmetrical,
            };
            out.retain(|o| o.override_type != DimensionStyleOverrideType::TolerancesDisplayMethod);
            out.push(DimensionStyleOverride {
                override_type: DimensionStyleOverrideType::TolerancesDisplayMethod,
                value: DimensionStyleOverrideValue::TolerancesDisplayMethod(method),
            });
        } else if basic_from_gap {
            out.retain(|o| o.override_type != DimensionStyleOverrideType::TolerancesDisplayMethod);
            out.push(DimensionStyleOverride {
                override_type: DimensionStyleOverrideType::TolerancesDisplayMethod,
                value: DimensionStyleOverrideValue::TolerancesDisplayMethod(
                    DimensionStyleTolerancesDisplayMethod::Basic,
                ),
            });
        } else if dimtol == Some(false) || dimlim == Some(false) {
            out.retain(|o| o.override_type != DimensionStyleOverrideType::TolerancesDisplayMethod);
            out.push(DimensionStyleOverride {
                override_type: DimensionStyleOverrideType::TolerancesDisplayMethod,
                value: DimensionStyleOverrideValue::TolerancesDisplayMethod(
                    DimensionStyleTolerancesDisplayMethod::None,
                ),
            });
        }
    }

    fn apply_dstyle_override(
        dim_code: i16,
        val_rec: &XDataRecord,
        out: &mut Vec<DimensionStyleOverride>,
    ) {
        use DimensionStyleOverrideType as T;
        use DimensionStyleOverrideValue as V;

        let as_f64 = || -> Option<f64> {
            match &val_rec.value {
                XDataValue::Real(v) => Some(*v),
                XDataValue::Int16(v) => Some(f64::from(*v)),
                XDataValue::Int32(v) => Some(f64::from(*v)),
                _ => None,
            }
        };
        let as_i16 = || -> Option<i16> {
            match &val_rec.value {
                XDataValue::Int16(v) => Some(*v),
                XDataValue::Int32(v) => Some(*v as i16),
                _ => None,
            }
        };
        let as_str = || -> Option<String> {
            match &val_rec.value {
                XDataValue::String(s) => Some(s.clone()),
                _ => None,
            }
        };

        let mut push = |ty: T, val: V| {
            out.retain(|o| o.override_type != ty);
            out.push(DimensionStyleOverride {
                override_type: ty,
                value: val,
            });
        };

        match dim_code {
            3 => {
                if let Some(raw) = as_str() {
                    if let Some(idx) = raw.find("<>") {
                        push(T::DimPrefix, V::String(raw[..idx].to_string()));
                        push(T::DimSuffix, V::String(raw[idx + 2..].to_string()));
                    } else {
                        push(T::DimSuffix, V::String(raw));
                    }
                }
            }
            4 => {
                if let Some(raw) = as_str() {
                    if let Some(idx) = raw.find("[]") {
                        push(T::AltUnitsPrefix, V::String(raw[..idx].to_string()));
                        push(T::AltUnitsSuffix, V::String(raw[idx + 2..].to_string()));
                    } else {
                        push(T::AltUnitsSuffix, V::String(raw));
                    }
                }
            }
            40 => { if let Some(v) = as_f64() { push(T::DimScaleOverall, V::Float64(v)); } }
            41 => { if let Some(v) = as_f64() { push(T::ArrowSize, V::Float64(v)); } }
            42 => { if let Some(v) = as_f64() { push(T::ExtLineOffset, V::Float64(v)); } }
            43 => { if let Some(v) = as_f64() { push(T::DimBaselineSpacing, V::Float64(v)); } }
            44 => { if let Some(v) = as_f64() { push(T::ExtLineExtend, V::Float64(v)); } }
            45 => { if let Some(v) = as_f64() { push(T::DimRoundoff, V::Float64(v)); } }
            46 => { if let Some(v) = as_f64() { push(T::DimLineExtend, V::Float64(v)); } }
            47 => { if let Some(v) = as_f64() { push(T::TolerancesUpperLimit, V::Float64(v)); } }
            48 => { if let Some(v) = as_f64() { push(T::TolerancesLowerLimit, V::Float64(v)); } }
            49 => { if let Some(v) = as_f64() { push(T::ExtLineFixedLength, V::Float64(v)); } }
            50 => { if let Some(v) = as_f64() { push(T::JogAngle, V::Float64(v)); } }
            69 => {
                if let Some(v) = as_i16() {
                    if v == 0 {
                        push(T::TextFillColor, V::OptionalColor(None));
                    } else if v == 1 {
                        push(T::TextFillColor, V::OptionalColor(Some(AciColor::BY_LAYER)));
                    }
                }
            }
            70 => {
                if let Some(v) = as_i16() {
                    push(T::TextFillColor, V::OptionalColor(Some(AciColor::from_cad_index(v))));
                }
            }
            71 => {
                if let Some(v) = as_i16() {
                    if v != 0 {
                        push(
                            T::TolerancesDisplayMethod,
                            V::TolerancesDisplayMethod(DimensionStyleTolerancesDisplayMethod::Deviation),
                        );
                    }
                }
            }
            72 => {
                if let Some(v) = as_i16() {
                    if v != 0 {
                        push(
                            T::TolerancesDisplayMethod,
                            V::TolerancesDisplayMethod(DimensionStyleTolerancesDisplayMethod::Limits),
                        );
                    }
                }
            }
            73 => { if let Some(v) = as_i16() { push(T::TextInsideAlign, V::Bool(v != 0)); } }
            74 => { if let Some(v) = as_i16() { push(T::TextOutsideAlign, V::Bool(v != 0)); } }
            75 => { if let Some(v) = as_i16() { push(T::ExtLine1Off, V::Bool(v != 0)); } }
            76 => { if let Some(v) = as_i16() { push(T::ExtLine2Off, V::Bool(v != 0)); } }
            77 => {
                if let Some(v) = as_i16() {
                    let vp = match v {
                        1 => DimensionStyleTextVerticalPlacement::Above,
                        2 => DimensionStyleTextVerticalPlacement::Outside,
                        3 => DimensionStyleTextVerticalPlacement::JIS,
                        4 => DimensionStyleTextVerticalPlacement::Below,
                        _ => DimensionStyleTextVerticalPlacement::Centered,
                    };
                    push(T::TextVerticalPlacement, V::TextVerticalPlacement(vp));
                }
            }
            78 => {
                if let Some(v) = as_i16() {
                    let (mut zf, mut zi, mut lz, mut tz) = (true, true, false, false);
                    Self::apply_dimzin_bits(v, &mut zf, &mut zi, &mut lz, &mut tz);
                    push(T::SuppressZeroFeet, V::Bool(zf));
                    push(T::SuppressZeroInches, V::Bool(zi));
                    push(T::SuppressLinearLeadingZeros, V::Bool(lz));
                    push(T::SuppressLinearTrailingZeros, V::Bool(tz));
                }
            }
            79 => {
                if let Some(v) = as_i16() {
                    push(T::SuppressAngularLeadingZeros, V::Bool((v & 1) != 0));
                    push(T::SuppressAngularTrailingZeros, V::Bool((v & 2) != 0));
                }
            }
            90 => { if let Some(v) = as_i16() { push(T::ArcLengthSymbol, V::Int16(v)); } }
            140 => { if let Some(v) = as_f64() { push(T::TextHeight, V::Float64(v)); } }
            141 => { if let Some(v) = as_f64() { push(T::CenterMarkSize, V::Float64(v)); } }
            142 => { if let Some(v) = as_f64() { push(T::TickSize, V::Float64(v)); } }
            143 => { if let Some(v) = as_f64() { push(T::AltUnitsMultiplier, V::Float64(v)); } }
            144 => { if let Some(v) = as_f64() { push(T::DimScaleLinear, V::Float64(v)); } }
            145 => { if let Some(v) = as_f64() { push(T::TextVerticalPosition, V::Float64(v)); } }
            146 => { if let Some(v) = as_f64() { push(T::TextFractionHeightScale, V::Float64(v)); } }
            147 => {
                if let Some(v) = as_f64() {
                    if v < 0.0 {
                        push(T::TextOffset, V::Float64(v.abs()));
                        push(
                            T::TolerancesDisplayMethod,
                            V::TolerancesDisplayMethod(DimensionStyleTolerancesDisplayMethod::Basic),
                        );
                    } else {
                        push(T::TextOffset, V::Float64(v));
                    }
                }
            }
            148 => { if let Some(v) = as_f64() { push(T::AltUnitsRoundoff, V::Float64(v)); } }
            170 => { if let Some(v) = as_i16() { push(T::AltUnitsEnabled, V::Bool(v != 0)); } }
            171 => { if let Some(v) = as_i16() { push(T::AltUnitsLengthPrecision, V::Int16(v)); } }
            172 => { if let Some(v) = as_i16() { push(T::FitDimLineForce, V::Bool(v != 0)); } }
            174 => { if let Some(v) = as_i16() { push(T::FitTextInside, V::Bool(v != 0)); } }
            175 => { if let Some(v) = as_i16() { push(T::FitDimLineInside, V::Bool(v != 0)); } }
            176 => { if let Some(v) = as_i16() { push(T::DimLineColor, V::Color(AciColor::from_cad_index(v))); } }
            177 => { if let Some(v) = as_i16() { push(T::ExtLineColor, V::Color(AciColor::from_cad_index(v))); } }
            178 => { if let Some(v) = as_i16() { push(T::TextColor, V::Color(AciColor::from_cad_index(v))); } }
            179 => { if let Some(v) = as_i16() { push(T::AngularPrecision, V::Int16(v)); } }
            271 => { if let Some(v) = as_i16() { push(T::LengthPrecision, V::Int16(v)); } }
            272 => { if let Some(v) = as_i16() { push(T::TolerancesPrecision, V::Int16(v)); } }
            273 => {
                if let Some(v) = as_i16() {
                    match v {
                        7 => {
                            push(T::AltUnitsLengthUnits, V::LinearUnitType(LinearUnitType::Architectural));
                            push(T::AltUnitsStackedUnits, V::Bool(true));
                        }
                        8 => {
                            push(T::AltUnitsLengthUnits, V::LinearUnitType(LinearUnitType::Fractional));
                            push(T::AltUnitsStackedUnits, V::Bool(true));
                        }
                        _ => {
                            if let Some(u) = LinearUnitType::from_i16(v) {
                                push(T::AltUnitsLengthUnits, V::LinearUnitType(u));
                            }
                        }
                    }
                }
            }
            274 => { if let Some(v) = as_i16() { push(T::TolerancesAlternatePrecision, V::Int16(v)); } }
            275 => {
                if let Some(v) = as_i16() {
                    if let Some(u) = AngleUnitType::from_i16(v) {
                        push(T::DimAngularUnits, V::AngleUnitType(u));
                    }
                }
            }
            276 => {
                if let Some(v) = as_i16() {
                    if let Some(f) = FractionFormatType::from_i16(v) {
                        push(T::FractionalType, V::FractionFormatType(f));
                    }
                }
            }
            277 => {
                if let Some(v) = as_i16() {
                    if let Some(u) = LinearUnitType::from_i16(v) {
                        push(T::DimLengthUnits, V::LinearUnitType(u));
                    }
                }
            }
            278 => {
                if let Some(v) = as_i16() {
                    if v == 0 {
                        push(T::DecimalSeparator, V::Char('.'));
                    } else if v > 0 {
                        if let Some(ch) = char::from_u32(v as u32) {
                            push(T::DecimalSeparator, V::Char(ch));
                        }
                    }
                }
            }
            279 => {
                if let Some(v) = as_i16() {
                    let fm = match v {
                        1 => DimensionStyleFitTextMove::OverDimLineWithLeader,
                        2 => DimensionStyleFitTextMove::OverDimLineWithoutLeader,
                        _ => DimensionStyleFitTextMove::BesideDimLine,
                    };
                    push(T::FitTextMove, V::FitTextMove(fm));
                }
            }
            280 => {
                if let Some(v) = as_i16() {
                    let hp = match v {
                        1 => DimensionStyleTextHorizontalPlacement::AtExtLine1,
                        2 => DimensionStyleTextHorizontalPlacement::AtExtLine2,
                        3 => DimensionStyleTextHorizontalPlacement::OverExtLine1,
                        4 => DimensionStyleTextHorizontalPlacement::OverExtLine2,
                        _ => DimensionStyleTextHorizontalPlacement::Centered,
                    };
                    push(T::TextHorizontalPlacement, V::TextHorizontalPlacement(hp));
                }
            }
            281 => { if let Some(v) = as_i16() { push(T::DimLine1Off, V::Bool(v != 0)); } }
            282 => { if let Some(v) = as_i16() { push(T::DimLine2Off, V::Bool(v != 0)); } }
            283 => {
                if let Some(v) = as_i16() {
                    let vp = match v {
                        0 => DimensionStyleTolerancesVerticalPlacement::Bottom,
                        2 => DimensionStyleTolerancesVerticalPlacement::Top,
                        _ => DimensionStyleTolerancesVerticalPlacement::Middle,
                    };
                    push(T::TolerancesVerticalPlacement, V::TolerancesVerticalPlacement(vp));
                }
            }
            284 => {
                if let Some(v) = as_i16() {
                    let (mut zf, mut zi, mut lz, mut tz) = (true, true, false, false);
                    Self::apply_dimzin_bits(v, &mut zf, &mut zi, &mut lz, &mut tz);
                    push(T::TolerancesSuppressZeroFeet, V::Bool(zf));
                    push(T::TolerancesSuppressZeroInches, V::Bool(zi));
                    push(T::TolerancesSuppressLinearLeadingZeros, V::Bool(lz));
                    push(T::TolerancesSuppressLinearTrailingZeros, V::Bool(tz));
                }
            }
            285 => {
                if let Some(v) = as_i16() {
                    let (mut zf, mut zi, mut lz, mut tz) = (true, true, false, false);
                    Self::apply_dimzin_bits(v, &mut zf, &mut zi, &mut lz, &mut tz);
                    push(T::AltUnitsSuppressZeroFeet, V::Bool(zf));
                    push(T::AltUnitsSuppressZeroInches, V::Bool(zi));
                    push(T::AltUnitsSuppressLinearLeadingZeros, V::Bool(lz));
                    push(T::AltUnitsSuppressLinearTrailingZeros, V::Bool(tz));
                }
            }
            286 => {
                if let Some(v) = as_i16() {
                    let (mut zf, mut zi, mut lz, mut tz) = (true, true, false, false);
                    Self::apply_dimzin_bits(v, &mut zf, &mut zi, &mut lz, &mut tz);
                    push(T::TolerancesAltSuppressZeroFeet, V::Bool(zf));
                    push(T::TolerancesAltSuppressZeroInches, V::Bool(zi));
                    push(T::TolerancesAltSuppressLinearLeadingZeros, V::Bool(lz));
                    push(T::TolerancesAltSuppressLinearTrailingZeros, V::Bool(tz));
                }
            }
            288 => { if let Some(v) = as_i16() { push(T::UserPositionedText, V::Bool(v != 0)); } }
            289 => {
                if let Some(v) = as_i16() {
                    let fo = match v {
                        0 => DimensionStyleFitOptions::TextAndArrows,
                        1 => DimensionStyleFitOptions::ArrowsFirst,
                        2 => DimensionStyleFitOptions::TextFirst,
                        _ => DimensionStyleFitOptions::BestFit,
                    };
                    push(T::FitOptions, V::FitOptions(fo));
                }
            }
            290 => { if let Some(v) = as_i16() { push(T::ExtLineFixed, V::Bool(v != 0)); } }
            294 => {
                if let Some(v) = as_i16() {
                    let dir = if v != 0 {
                        DimensionStyleTextDirection::RightToLeft
                    } else {
                        DimensionStyleTextDirection::LeftToRight
                    };
                    push(T::TextDirection, V::TextDirection(dir));
                }
            }
            340 => { if let Some(s) = as_str() { push(T::TextStyle, V::String(s)); } }
            341 => {
                if let Some(s) = as_str() {
                    let t = s.trim();
                    let val = if t.is_empty() || t == "0" || t == "." { None } else { Some(t.to_string()) };
                    push(T::LeaderArrow, V::OptionalString(val));
                }
            }
            342 => {
                if let Some(s) = as_str() {
                    let t = s.trim();
                    let val = if t.is_empty() || t == "0" || t == "." { None } else { Some(t.to_string()) };
                    push(T::DimArrow1, V::OptionalString(val.clone()));
                    push(T::DimArrow2, V::OptionalString(val));
                }
            }
            343 => {
                if let Some(s) = as_str() {
                    let t = s.trim();
                    let val = if t.is_empty() || t == "0" || t == "." { None } else { Some(t.to_string()) };
                    push(T::DimArrow1, V::OptionalString(val));
                }
            }
            344 => {
                if let Some(s) = as_str() {
                    let t = s.trim();
                    let val = if t.is_empty() || t == "0" || t == "." { None } else { Some(t.to_string()) };
                    push(T::DimArrow2, V::OptionalString(val));
                }
            }
            345 => { if let Some(s) = as_str() { push(T::DimLineLinetype, V::String(s)); } }
            346 => { if let Some(s) = as_str() { push(T::ExtLine1Linetype, V::String(s)); } }
            347 => { if let Some(s) = as_str() { push(T::ExtLine2Linetype, V::String(s)); } }
            371 => {
                if let Some(v) = as_i16() {
                    if let Some(lw) = Lineweight::from_i16(v) {
                        push(T::DimLineLineweight, V::Lineweight(lw));
                    }
                }
            }
            372 => {
                if let Some(v) = as_i16() {
                    if let Some(lw) = Lineweight::from_i16(v) {
                        push(T::ExtLineLineweight, V::Lineweight(lw));
                    }
                }
            }
            _ => {}
        }
    }

    fn resolve_loaded_references(doc: &mut DxfDocument) {
        use std::collections::HashMap;

        let mut layer_by_handle: HashMap<String, String> = HashMap::new();
        for layer in doc.layers.iter() {
            if let Some(h) = layer.handle() {
                layer_by_handle.insert(h.to_ascii_uppercase(), layer.name().to_string());
            }
        }

        let mut style_by_handle: HashMap<String, String> = HashMap::new();
        for ts in doc.text_styles.iter() {
            if let Some(h) = ts.handle() {
                style_by_handle.insert(h.to_ascii_uppercase(), ts.name().to_string());
            }
        }
        for ss in doc.shape_styles.iter() {
            if let Some(h) = ss.handle() {
                style_by_handle.insert(h.to_ascii_uppercase(), ss.name().to_string());
            }
        }

        let mut ltype_by_handle: HashMap<String, String> = HashMap::new();
        for lt in doc.linetypes.iter() {
            if let Some(h) = lt.handle() {
                ltype_by_handle.insert(h.to_ascii_uppercase(), lt.name().to_string());
            }
        }

        let mut block_by_handle: HashMap<String, String> = HashMap::new();
        for blk in doc.blocks.iter() {
            if let Some(h) = blk.record.object.handle.as_deref() {
                block_by_handle.insert(h.to_ascii_uppercase(), blk.name().to_string());
            }
        }

        let mut ucs_by_handle: HashMap<String, String> = HashMap::new();
        for ucs in doc.ucss.iter() {
            if let Some(h) = ucs.handle() {
                ucs_by_handle.insert(h.to_ascii_uppercase(), ucs.name().to_string());
            }
        }

        let mut mline_style_by_handle: HashMap<String, String> = HashMap::new();
        for ms in doc.mline_styles.iter() {
            if let Some(h) = ms.handle() {
                mline_style_by_handle.insert(h.to_ascii_uppercase(), ms.name().to_string());
            }
        }

        let mut mleader_style_by_handle: HashMap<String, String> = HashMap::new();
        for ms in doc.mleader_styles.iter() {
            if let Some(h) = ms.handle() {
                mleader_style_by_handle.insert(h.to_ascii_uppercase(), ms.name().to_string());
            }
        }

        let mut table_style_by_handle: HashMap<String, String> = HashMap::new();
        for ts in doc.table_styles.iter() {
            if let Some(h) = ts.handle() {
                table_style_by_handle.insert(h.to_ascii_uppercase(), ts.name().to_string());
            }
        }

        // Map image handle -> IMAGEDEF_REACTOR handle (for 3-way Image/IMAGEDEF/IMAGEDEF_REACTOR wiring)
        let mut image_reactor_by_image: HashMap<String, String> = HashMap::new();
        for rec in doc.object_database.items() {
            if let DxfDatabaseObjectPayload::Opaque(op) = &rec.payload {
                if op
                    .object
                    .code_name
                    .eq_ignore_ascii_case(DxfObjectCode::IMAGE_DEF_REACTOR)
                {
                    let img_h = rec.owner_handle.clone().or_else(|| {
                        op.tags
                            .iter()
                            .find(|t| t.code == 330)
                            .map(|t| t.value.as_str().trim().to_string())
                    });
                    if let Some(ih) = img_h {
                        if !ih.is_empty() && !rec.handle.is_empty() {
                            image_reactor_by_image
                                .entry(ih.to_ascii_uppercase())
                                .or_insert_with(|| rec.handle.clone());
                        }
                    }
                }
            }
        }

        let mut image_def_by_handle: HashMap<String, String> = HashMap::new();
        for def in doc.image_definitions.iter() {
            if let Some(h) = def.handle() {
                image_def_by_handle.insert(h.to_ascii_uppercase(), def.name().to_string());
            }
        }

        let mut underlay_def_by_handle: HashMap<String, String> = HashMap::new();
        for def in doc.underlay_pdf_definitions.iter() {
            if let Some(h) = def.handle() {
                underlay_def_by_handle.insert(h.to_ascii_uppercase(), def.name().to_string());
            }
        }
        for def in doc.underlay_dwf_definitions.iter() {
            if let Some(h) = def.handle() {
                underlay_def_by_handle.insert(h.to_ascii_uppercase(), def.name().to_string());
            }
        }
        for def in doc.underlay_dgn_definitions.iter() {
            if let Some(h) = def.handle() {
                underlay_def_by_handle.insert(h.to_ascii_uppercase(), def.name().to_string());
            }
        }

        // Deferred unordered-section resolution: Layout associated_block_handle -> associated_block_name
        for layout in doc.layouts.iter_mut() {
            if let Some(ref brh) = layout.associated_block_handle {
                if let Some(bname) = block_by_handle.get(&brh.to_ascii_uppercase()) {
                    layout.associated_block_name = bname.clone();
                }
            }
        }

        // Deferred unordered-section resolution: re-home entities whose owner_handle maps to *Paper_Space*
        let mut to_rehome: Vec<(String, EntityObject)> = Vec::new();
        let mut keep_model: Vec<EntityObject> = Vec::with_capacity(doc.entities.len());
        for ent in doc.entities.all_mut().drain(..) {
            let owner_paper = ent
                .common()
                .object
                .owner_handle
                .as_deref()
                .and_then(|h| block_by_handle.get(&h.to_ascii_uppercase()))
                .filter(|b| b.to_ascii_uppercase().starts_with("*PAPER_SPACE"))
                .cloned();
            if let Some(pb_name) = owner_paper {
                to_rehome.push((pb_name, ent));
            } else {
                keep_model.push(ent);
            }
        }
        *doc.entities.all_mut() = keep_model;
        for (pb_name, ent) in to_rehome {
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
        }

        // Load ACAD_LAYERSTATES from LAYER table's extension dictionary (or any dictionary holding ACAD_LAYERSTATES)
        Self::load_layer_states_from_database(doc);

        // Resolve Linetype complex segment style handles -> style names
        for lt in doc.linetypes.iter_mut() {
            for seg in &mut lt.segments {
                match seg {
                    LinetypeSegment::Text { style, .. } | LinetypeSegment::Shape { style, .. } => {
                        if let Some(name) = style_by_handle.get(&style.to_ascii_uppercase()) {
                            *style = name.clone();
                        }
                    }
                    LinetypeSegment::Simple { .. } => {}
                }
            }
        }

        let block_names: std::collections::HashSet<String> = doc
            .blocks
            .iter()
            .map(|b| b.name().to_ascii_uppercase())
            .collect();
        let resolve_arrow_ref = |opt: &mut Option<String>| {
            if let Some(ref h) = opt {
                let trimmed = h.trim();
                if trimmed.is_empty() || trimmed == "0" || trimmed == "." {
                    *opt = None;
                } else {
                    let key = trimmed.to_ascii_uppercase();
                    if !block_names.contains(&key) {
                        if let Some(name) = block_by_handle.get(&key) {
                            *opt = Some(name.clone());
                        }
                    }
                }
            }
        };

        // Resolve DimensionStyle handles -> names
        for ds in doc.dimension_styles.iter_mut() {
            if let Some(name) = style_by_handle.get(&ds.text_style.to_ascii_uppercase()) {
                ds.text_style = name.clone();
            }
            resolve_arrow_ref(&mut ds.leader_arrow);
            resolve_arrow_ref(&mut ds.dim_arrow1);
            resolve_arrow_ref(&mut ds.dim_arrow2);
            if let Some(name) = ltype_by_handle.get(&ds.dim_line_linetype.to_ascii_uppercase()) {
                ds.dim_line_linetype = name.clone();
            }
            if let Some(name) = ltype_by_handle.get(&ds.ext_line1_linetype.to_ascii_uppercase()) {
                ds.ext_line1_linetype = name.clone();
            }
            if let Some(name) = ltype_by_handle.get(&ds.ext_line2_linetype.to_ascii_uppercase()) {
                ds.ext_line2_linetype = name.clone();
            }
        }

        // Resolve MLeaderStyle handles -> names
        for ms in doc.mleader_styles.iter_mut() {
            if let Some(ref h) = ms.leader_linetype_handle {
                if let Some(name) = ltype_by_handle.get(&h.to_ascii_uppercase()) {
                    ms.leader_linetype = name.clone();
                }
            }
            if let Some(ref h) = ms.text_style_handle {
                if let Some(name) = style_by_handle.get(&h.to_ascii_uppercase()) {
                    ms.text_style = name.clone();
                }
            }
        }

        // Resolve UCS / View / VPort UCS handles -> names
        for ucs in doc.ucss.iter_mut() {
            if let Some(ref h) = ucs.base_ucs {
                if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                    ucs.base_ucs = Some(name.clone());
                }
            }
        }
        for view in doc.views.iter_mut() {
            if let Some(ref h) = view.ucs_name {
                if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                    view.ucs_name = Some(name.clone());
                }
            }
            if let Some(ref mut vu) = view.view_ucs {
                if let Some(ref h) = vu.named_ucs {
                    if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                        vu.named_ucs = Some(name.clone());
                    }
                }
                if let Some(ref h) = vu.base_ucs {
                    if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                        vu.base_ucs = Some(name.clone());
                    }
                }
            }
        }
        for vp in doc.vports.iter_mut() {
            if let Some(ref h) = vp.named_ucs_handle {
                if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                    vp.named_ucs_handle = Some(name.clone());
                }
            }
            if let Some(ref h) = vp.base_ucs {
                if let Some(name) = ucs_by_handle.get(&h.to_ascii_uppercase()) {
                    vp.base_ucs = Some(name.clone());
                }
            }
        }

        let resolve_dstyle_overrides = |overrides: &mut Vec<DimensionStyleOverride>| {
            for ov in overrides {
                match (&ov.override_type, &mut ov.value) {
                    (
                        DimensionStyleOverrideType::TextStyle,
                        DimensionStyleOverrideValue::String(s),
                    ) => {
                        if let Some(name) = style_by_handle.get(&s.to_ascii_uppercase()) {
                            *s = name.clone();
                        }
                    }
                    (
                        DimensionStyleOverrideType::DimLineLinetype
                        | DimensionStyleOverrideType::ExtLine1Linetype
                        | DimensionStyleOverrideType::ExtLine2Linetype,
                        DimensionStyleOverrideValue::String(s),
                    ) => {
                        if let Some(name) = ltype_by_handle.get(&s.to_ascii_uppercase()) {
                            *s = name.clone();
                        }
                    }
                    (
                        DimensionStyleOverrideType::DimArrow1
                        | DimensionStyleOverrideType::DimArrow2
                        | DimensionStyleOverrideType::LeaderArrow,
                        DimensionStyleOverrideValue::OptionalString(opt),
                    ) => {
                        resolve_arrow_ref(opt);
                    }
                    _ => {}
                }
            }
        };

        // Resolve entity references (Image, Underlay, Dimension/Leader DSTYLE, Viewport frozen_layers, MultiLeader)
        let resolve_entity = |ent: &mut EntityObject| {
            match ent {
                EntityObject::MLine(ml) => {
                    if ml.style.trim().is_empty() {
                        if let Some(ref h) = ml.style_handle {
                            if let Some(name) = mline_style_by_handle.get(&h.to_ascii_uppercase()) {
                                ml.style = name.clone();
                            }
                        }
                        if ml.style.trim().is_empty() {
                            ml.style = MLineStyle::DEFAULT_NAME.to_string();
                        }
                    }
                }
                EntityObject::Image(img) => {
                    if img.definition_name.is_empty() {
                        if let Some(ref h) = img.definition_handle {
                            if let Some(name) = image_def_by_handle.get(&h.to_ascii_uppercase()) {
                                img.definition_name = name.clone();
                            }
                        }
                    }
                    if img.reactor_handle.is_none() {
                        if let Some(ih) = img.common.object.handle.as_deref() {
                            if let Some(rh) = image_reactor_by_image.get(&ih.to_ascii_uppercase()) {
                                img.reactor_handle = Some(rh.clone());
                            }
                        }
                    }
                }
                EntityObject::Table(tbl) => {
                    if let Some(name) =
                        table_style_by_handle.get(&tbl.table_style.trim().to_ascii_uppercase())
                    {
                        tbl.table_style = name.clone();
                    }
                    for cell in &mut tbl.cells {
                        if let Some(ref bh) = cell.block_name {
                            if let Some(name) =
                                block_by_handle.get(&bh.trim().to_ascii_uppercase())
                            {
                                cell.block_name = Some(name.clone());
                            }
                        }
                    }
                }
                EntityObject::Underlay(u) => {
                    if u.definition_name.is_empty() {
                        if let Some(ref h) = u.definition_handle {
                            if let Some(name) = underlay_def_by_handle.get(&h.to_ascii_uppercase()) {
                                u.definition_name = name.clone();
                            }
                        }
                    }
                }
                EntityObject::Dimension(d) => {
                    resolve_dstyle_overrides(&mut d.style_overrides_list);
                }
                EntityObject::Leader(l) => {
                    resolve_dstyle_overrides(&mut l.style_overrides_list);
                }
                EntityObject::Tolerance(tol) => {
                    resolve_dstyle_overrides(&mut tol.style_overrides);
                }
                EntityObject::Viewport(vp) => {
                    for fl in &mut vp.frozen_layers {
                        if let Some(layer_name) = layer_by_handle.get(&fl.trim().to_ascii_uppercase()) {
                            *fl = layer_name.clone();
                        }
                    }
                }
                EntityObject::MultiLeader(ml) => {
                    if let Some(ref sh) = ml.style_handle {
                        if let Some(name) = mleader_style_by_handle.get(&sh.to_ascii_uppercase()) {
                            ml.style_name = name.clone();
                        }
                    }
                    if let Some(ref tsh) = ml.text_style_handle {
                        if let Some(name) = style_by_handle.get(&tsh.to_ascii_uppercase()) {
                            ml.text_style = name.clone();
                        }
                    }
                    if let Some(ref bh) = ml.block_handle {
                        if let Some(name) = block_by_handle.get(&bh.to_ascii_uppercase()) {
                            ml.block_name = Some(name.clone());
                        }
                    }
                }
                _ => {}
            }
        };

        for ent in doc.entities.all_mut() {
            resolve_entity(ent);
        }
        for blk in doc.blocks.iter_mut() {
            for ent in &mut blk.entities {
                resolve_entity(ent);
            }
        }
    }

    fn load_layer_states_from_database(doc: &mut DxfDocument) {
        let states_dict_handle: Option<String> = doc
            .layer_table_object
            .extension_dictionary_handle
            .as_deref()
            .and_then(|xdict_h| doc.object_database.get(xdict_h))
            .and_then(|rec| match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    d.try_get_value("ACAD_LAYERSTATES").map(str::to_string)
                }
                _ => None,
            })
            .or_else(|| {
                doc.object_database.items().into_iter().find_map(|rec| {
                    if let DxfDatabaseObjectPayload::Dictionary(d) = &rec.payload {
                        d.try_get_value("ACAD_LAYERSTATES").map(str::to_string)
                    } else {
                        None
                    }
                })
            });

        let Some(sd_h) = states_dict_handle else {
            return;
        };
        let entries: Vec<(String, String)> = match doc.object_database.get(&sd_h) {
            Some(rec) => match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => d
                    .entries
                    .iter()
                    .map(|e| (e.name.clone(), e.target_handle.clone()))
                    .collect(),
                _ => return,
            },
            None => return,
        };

        let mut layer_by_handle: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for layer in doc.layers.iter() {
            if let Some(h) = layer.table.object.handle.as_deref() {
                let k = h.trim().to_ascii_uppercase();
                if !k.is_empty() {
                    layer_by_handle.insert(k, layer.name().to_string());
                }
            }
        }
        let mut linetype_by_handle: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for lt in doc.linetypes.iter() {
            if let Some(h) = lt.table.object.handle.as_deref() {
                let k = h.trim().to_ascii_uppercase();
                if !k.is_empty() {
                    linetype_by_handle.insert(k, lt.name().to_string());
                }
            }
        }

        for (dict_key, xrec_h) in entries {
            let Some(rec) = doc.object_database.get(&xrec_h) else {
                continue;
            };
            let DxfDatabaseObjectPayload::XRecord(xr) = &rec.payload else {
                continue;
            };
            let mut state_name = dict_key.clone();
            let mut description = String::new();
            let mut current_layer = Layer::DEFAULT_NAME.to_string();
            let mut paper_space = false;
            let mut restore_mask = 0x1FFF_i32;
            let mut properties = indexmap::IndexMap::new();
            let mut current_prop: Option<LayerStateProperties> = None;
            let mut in_layer_section = false;
            let mut saw_header_90 = false;

            let new_prop = |name: String| LayerStateProperties {
                name,
                is_visible: true,
                is_frozen: false,
                is_locked: false,
                plot: true,
                color: AciColor::DEFAULT,
                linetype: Linetype::CONTINUOUS_NAME.to_string(),
                lineweight: Lineweight::Default,
                transparency: Transparency::from_cad_index(0),
            };

            for tag in &xr.entries {
                let val = tag.value.trim();
                match tag.code {
                    1 => {
                        if !in_layer_section && !val.is_empty() {
                            state_name = val.to_string();
                        }
                    }
                    301 => description = tag.value.clone(),
                    302 => current_layer = val.to_string(),
                    90 => {
                        if let Ok(m) = val.parse::<i32>() {
                            if let Some(prop) = current_prop.as_mut() {
                                let flags = crate::objects::LayerPropertiesFlags::from_bits_truncate(m);
                                prop.is_visible = !flags.contains(crate::objects::LayerPropertiesFlags::HIDDEN);
                                prop.is_frozen = flags.contains(crate::objects::LayerPropertiesFlags::FROZEN);
                                prop.is_locked = flags.contains(crate::objects::LayerPropertiesFlags::LOCKED);
                                prop.plot = flags.contains(crate::objects::LayerPropertiesFlags::PLOT);
                            } else if !in_layer_section {
                                saw_header_90 = true;
                                restore_mask = m;
                            }
                        }
                    }
                    91 => {
                        if !in_layer_section {
                            if let Ok(v) = val.parse::<i32>() {
                                if saw_header_90 {
                                    paper_space = v != 0;
                                } else {
                                    restore_mask = v;
                                }
                            }
                        }
                    }
                    330 => {
                        if let Some(prop) = current_prop.take() {
                            if properties.len() < LayerState::MAXIMUM_LAS_LAYERS {
                                properties.insert(prop.name.clone(), prop);
                            }
                        }
                        in_layer_section = true;
                        let key = val.to_ascii_uppercase();
                        if let Some(layer_name) = layer_by_handle.get(&key) {
                            current_prop = Some(new_prop(layer_name.clone()));
                        } else {
                            current_prop = None;
                        }
                    }
                    8 => {
                        if let Some(prop) = current_prop.take() {
                            if properties.len() < LayerState::MAXIMUM_LAS_LAYERS {
                                properties.insert(prop.name.clone(), prop);
                            }
                        }
                        in_layer_section = true;
                        current_prop = Some(new_prop(val.to_string()));
                    }
                    62 => {
                        if let (Some(prop), Ok(ci)) = (current_prop.as_mut(), val.parse::<i16>()) {
                            if ci < 0 {
                                prop.is_visible = false;
                            }
                            if !prop.color.use_true_color {
                                prop.color = AciColor::from_cad_index(ci.abs());
                            }
                        }
                    }
                    92 | 420 => {
                        if let (Some(prop), Ok(tc)) = (current_prop.as_mut(), val.parse::<i32>()) {
                            prop.color = AciColor::from_true_color(tc);
                        }
                    }
                    331 => {
                        if let Some(prop) = current_prop.as_mut() {
                            let key = val.to_ascii_uppercase();
                            prop.linetype = linetype_by_handle
                                .get(&key)
                                .cloned()
                                .unwrap_or_else(|| Linetype::CONTINUOUS_NAME.to_string());
                        }
                    }
                    6 => {
                        if let Some(prop) = current_prop.as_mut() {
                            prop.linetype = val.to_string();
                        }
                    }
                    70 => {
                        if let (Some(prop), Ok(flags)) = (current_prop.as_mut(), val.parse::<i16>())
                        {
                            prop.is_frozen = (flags & 1) != 0;
                            prop.is_locked = (flags & 4) != 0;
                        }
                    }
                    290 => {
                        let b = val == "1" || val.eq_ignore_ascii_case("true");
                        if let Some(prop) = current_prop.as_mut() {
                            prop.plot = b;
                        } else if !in_layer_section {
                            paper_space = b;
                        }
                    }
                    370 => {
                        if let (Some(prop), Ok(lw)) = (current_prop.as_mut(), val.parse::<i16>()) {
                            prop.lineweight = Lineweight::from_i16(lw).unwrap_or(Lineweight::Default);
                        }
                    }
                    440 => {
                        if let (Some(prop), Ok(raw)) = (current_prop.as_mut(), val.parse::<i32>()) {
                            prop.transparency = if raw == 0 {
                                Transparency::from_layer_state_alpha_value(0)
                            } else {
                                Transparency::from_dxf_alpha_value(raw)
                            };
                        }
                    }
                    _ => {}
                }
            }
            if let Some(prop) = current_prop {
                if properties.len() < LayerState::MAXIMUM_LAS_LAYERS {
                    properties.insert(prop.name.clone(), prop);
                }
            }
            if let Ok(mut ls) = LayerState::new(state_name) {
                ls.table.object.handle = Some(xrec_h);
                ls.table.object.owner_handle = rec.owner_handle.clone();
                ls.table.object.persistent_reactors = rec.persistent_reactors.clone();
                ls.table.object.extension_dictionary_handle = rec.extension_dictionary.clone();
                ls.table.object.x_data = xr.object.x_data.clone();
                ls.description = description;
                ls.current_layer = current_layer;
                ls.paper_space = paper_space;
                ls.restore_mask = restore_mask;
                ls.properties = properties;
                doc.layer_states.insert(ls);
            }
        }
    }
}

/// Isolates private/unknown `100` subclasses and nested `102` control groups
/// on `VIEW`, `VPORT`, and `VIEWPORT` records so private tags never overwrite public fields.
struct SunOwnerContext {
    base_marker: &'static str,
    primary_marker: &'static str,
    public_subclass: bool,
    controls: usize,
}

impl SunOwnerContext {
    fn new(base_marker: &'static str, primary_marker: &'static str) -> Self {
        Self {
            base_marker,
            primary_marker,
            public_subclass: true,
            controls: 0,
        }
    }

    fn observe_subclass(&mut self, marker: &str) {
        if self.controls == 0 {
            self.public_subclass = marker.eq_ignore_ascii_case(self.base_marker)
                || marker.eq_ignore_ascii_case(self.primary_marker);
        }
    }

    fn observe_control(&mut self, value: &str) {
        if value.starts_with('{') {
            self.controls += 1;
        } else if value == "}" && self.controls > 0 {
            self.controls -= 1;
        }
    }

    #[inline]
    fn is_public(&self) -> bool {
        self.public_subclass && self.controls == 0
    }
}

/// Accumulator for R2007+ multiline attribute (`AcDbMText`) embedded trailers on `ATTRIB`/`ATTDEF`.
struct AttributeMTextAcc {
    mt: AttributeMText,
    text_buf: String,
    x_axis_dir: Vector3,
    use_x_axis_dir: bool,
    has_bg: bool,
    bg_flags: i32,
    bg_scale: f64,
    bg_color: AciColor,
    bg_color_name: Option<String>,
    bg_transparency: Transparency,
}

impl AttributeMTextAcc {
    fn from_defaults(height: f64, style: &str, normal: Vector3) -> Self {
        let mt = AttributeMText {
            height: if height > f64::EPSILON { height } else { 1.0 },
            style: if !style.is_empty() {
                style.to_string()
            } else {
                "Standard".to_string()
            },
            normal,
            ..Default::default()
        };
        Self {
            mt,
            text_buf: String::new(),
            x_axis_dir: Vector3::ZERO,
            use_x_axis_dir: false,
            has_bg: false,
            bg_flags: 0,
            bg_scale: 1.5,
            bg_color: AciColor::DEFAULT,
            bg_color_name: None,
            bg_transparency: Transparency::BY_LAYER,
        }
    }

    fn apply_code(&mut self, reader: &dyn ICodeValueReader) {
        match reader.code() {
            3 | 1 => self.text_buf.push_str(reader.value().as_str()),
            7 => self.mt.style = reader.value().as_str().to_string(),
            10 => self.mt.position.x = reader.value().as_f64(),
            20 => self.mt.position.y = reader.value().as_f64(),
            30 => self.mt.position.z = reader.value().as_f64(),
            11 => {
                self.x_axis_dir.x = reader.value().as_f64();
                self.use_x_axis_dir = true;
            }
            21 => {
                self.x_axis_dir.y = reader.value().as_f64();
                self.use_x_axis_dir = true;
            }
            31 => {
                self.x_axis_dir.z = reader.value().as_f64();
                self.use_x_axis_dir = true;
            }
            40 => self.mt.height = reader.value().as_f64().abs().max(f64::EPSILON),
            41 => self.mt.rectangle_width = reader.value().as_f64(),
            44 => self.mt.line_spacing_factor = reader.value().as_f64(),
            45 => {
                self.bg_scale = reader.value().as_f64();
                self.has_bg = true;
            }
            50 => self.mt.rotation = reader.value().as_f64(),
            63 => {
                if !self.bg_color.use_true_color {
                    self.bg_color = AciColor::from_cad_index(reader.value().as_i16());
                }
                self.has_bg = true;
            }
            71 => {
                if let Some(ap) = MTextAttachmentPoint::from_i16(reader.value().as_i16()) {
                    self.mt.attachment_point = ap;
                }
            }
            72 => {
                if let Some(dd) = MTextDrawingDirection::from_i16(reader.value().as_i16()) {
                    self.mt.drawing_direction = dd;
                }
            }
            73 => {
                if let Some(ls) = MTextLineSpacingStyle::from_i16(reader.value().as_i16()) {
                    self.mt.line_spacing_style = ls;
                }
            }
            90 => {
                self.bg_flags = reader.value().as_i32();
                if self.bg_flags != 0 {
                    self.has_bg = true;
                }
            }
            210 => self.mt.normal.x = reader.value().as_f64(),
            220 => self.mt.normal.y = reader.value().as_f64(),
            230 => self.mt.normal.z = reader.value().as_f64(),
            421..=429 => {
                self.bg_color = AciColor::from_true_color(reader.value().as_i32());
                self.has_bg = true;
            }
            431..=439 => {
                let s = reader.value().as_str().to_string();
                if !s.is_empty() {
                    self.bg_color_name = Some(s);
                    self.has_bg = true;
                }
            }
            441 => {
                self.bg_transparency = Transparency::from_dxf_alpha_value(reader.value().as_i32());
                self.has_bg = true;
            }
            _ => {}
        }
    }

    fn finish(mut self) -> AttributeMText {
        if self.use_x_axis_dir && self.x_axis_dir.modulus() > f64::EPSILON {
            let (dir_ocs, _) = MathHelper::transform_wcs_to_ocs(self.x_axis_dir, self.mt.normal);
            if dir_ocs.modulus() > f64::EPSILON {
                self.mt.rotation =
                    MathHelper::normalize_angle(Vector2::angle(dir_ocs) * MathHelper::RAD_TO_DEG);
            }
        }
        self.mt.value = self.text_buf.replace("^I", "\t").replace("^J", "\\P");
        if self.has_bg {
            self.mt.background_fill = Some(MTextBackgroundFill {
                flags: MTextBackgroundFillFlags::from_bits_truncate(self.bg_flags),
                scale_factor: self.bg_scale,
                color: Some(self.bg_color),
                color_name: self.bg_color_name,
                transparency: Some(self.bg_transparency),
            });
        }
        self.mt
    }
}
