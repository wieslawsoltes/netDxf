use std::io::Write;

use crate::blocks::Block;
use crate::coordinate_system::CoordinateSystem;
use crate::dxf_document::DxfDocument;
use crate::dxf_object::DxfObject;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::*;
use crate::error::Result;
use crate::header::{DxfVersion, HeaderVariableCode, HeaderVariableValue};
use crate::io::binary_code_value_writer::BinaryCodeValueWriter;
use crate::io::code_value_reader::CodeValue;
use crate::io::code_value_writer::ICodeValueWriter;
use crate::io::dxf_mtext_columns::DxfMTextColumns;
use crate::io::text_code_value_writer::TextCodeValueWriter;
use crate::lineweight::Lineweight;
use crate::math_helper::MathHelper;
use crate::objects::DxfDatabaseObjectPayload;
use crate::subclass_marker::SubclassMarker;
use crate::tables::*;
use crate::units::DrawingTime;
use crate::x_data_code::XDataCode;
use crate::x_data_record::XDataValue;

/// High-performance DXF file writer supporting ASCII and Binary formats (`netDxf.IO.DxfWriter`).
pub struct DxfWriter;

impl DxfWriter {
    pub fn write<W: Write>(doc: &DxfDocument, mut writer: W, is_binary: bool) -> Result<()> {
        let ver = doc.drawing_variables.acad_ver;
        if ver == DxfVersion::AutoCad12 {
            return crate::io::DxfR12Codec::write_stream(doc, writer, is_binary);
        }
        let use_utf8 = ver.uses_utf8();
        let cp = &doc.drawing_variables.dwg_code_page;
        let legacy = ver != DxfVersion::Unknown && ver <= DxfVersion::AutoCad13;

        // Compute the highest existing handle in the document so synthesized handles never
        // collide and $HANDSEED is guaranteed strictly greater than every emitted handle.
        let max_doc_handle = Self::max_handle_in_doc(doc);
        let mut handle_seed = max_doc_handle.max(0x100).saturating_add(1);

        // Pre-render body sections into a buffer so we know the exact final handle_seed
        // before emitting HEADER's $HANDSEED.
        let mut body_buf = Vec::with_capacity(16 * 1024);
        if is_binary {
            let mut bw = BinaryCodeValueWriter::with_code_page(&mut body_buf, legacy, cp, use_utf8)?;
            Self::write_body_sections(doc, &mut handle_seed, &mut bw)?;
            bw.flush()?;
        } else {
            let mut tw = TextCodeValueWriter::with_code_page(&mut body_buf, cp, use_utf8);
            Self::write_body_sections(doc, &mut handle_seed, &mut tw)?;
            tw.flush()?;
        }

        let final_handseed = handle_seed.max(max_doc_handle.saturating_add(1));
        let handseed_hex = format!("{final_handseed:X}");

        if is_binary {
            let mut bw = BinaryCodeValueWriter::with_code_page(&mut writer, legacy, cp, use_utf8)?;
            Self::write_header(doc, &handseed_hex, &mut bw)?;
            bw.flush()?;
            let sentinel_len = crate::io::binary_code_value_reader::BINARY_DXF_SENTINEL.len();
            if body_buf.len() > sentinel_len {
                writer.write_all(&body_buf[sentinel_len..])?;
            }
            writer.flush()?;
            Ok(())
        } else {
            let mut tw = TextCodeValueWriter::with_code_page(&mut writer, cp, use_utf8);
            for comment in &doc.comments {
                tw.write_str(999, comment)?;
            }
            Self::write_header(doc, &handseed_hex, &mut tw)?;
            tw.flush()?;
            writer.write_all(&body_buf)?;
            writer.flush()?;
            Ok(())
        }
    }

    fn max_handle_in_doc(doc: &DxfDocument) -> u64 {
        fn observe_handle(max_h: &mut u64, h: Option<&str>) {
            if let Some(s) = h {
                if let Ok(v) = u64::from_str_radix(s.trim(), 16) {
                    if v > *max_h {
                        *max_h = v;
                    }
                }
            }
        }
        fn observe_entity(max_h: &mut u64, e: &EntityObject) {
            observe_handle(max_h, e.common().object.handle.as_deref());
            observe_handle(max_h, e.common().object.extension_dictionary_handle.as_deref());
            match e {
                EntityObject::Insert(ins) => {
                    for a in &ins.attributes {
                        observe_handle(max_h, a.object.handle.as_deref());
                        observe_handle(max_h, a.object.extension_dictionary_handle.as_deref());
                    }
                    observe_handle(max_h, ins.attribute_sequence_end_handle.as_deref());
                }
                EntityObject::Polyline2D(pl) => {
                    observe_handle(max_h, pl.end_sequence_handle.as_deref());
                }
                EntityObject::Polyline3D(pl) => {
                    observe_handle(max_h, pl.end_sequence_handle.as_deref());
                }
                EntityObject::PolyfaceMesh(pf) => {
                    observe_handle(max_h, pf.end_sequence_handle.as_deref());
                }
                EntityObject::PolygonMesh(pm) => {
                    observe_handle(max_h, pm.end_sequence_handle.as_deref());
                }
                EntityObject::Image(img) => {
                    observe_handle(max_h, img.reactor_handle.as_deref());
                }
                _ => {}
            }
        }

        let mut max_h = doc.num_handles;
        observe_handle(&mut max_h, Some(&doc.drawing_variables.handle_seed));
        observe_handle(&mut max_h, doc.layer_table_object.handle.as_deref());
        observe_handle(
            &mut max_h,
            doc.layer_table_object.extension_dictionary_handle.as_deref(),
        );
        macro_rules! scan_table {
            ($table:expr) => {
                for item in $table.iter() {
                    observe_handle(&mut max_h, item.table_data().object.handle.as_deref());
                    observe_handle(
                        &mut max_h,
                        item.table_data().object.extension_dictionary_handle.as_deref(),
                    );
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
            observe_handle(&mut max_h, blk.record.object.handle.as_deref());
            observe_handle(
                &mut max_h,
                blk.record.object.extension_dictionary_handle.as_deref(),
            );
            observe_handle(&mut max_h, blk.table.object.handle.as_deref());
            observe_handle(
                &mut max_h,
                blk.table.object.extension_dictionary_handle.as_deref(),
            );
            observe_handle(&mut max_h, blk.end.object.handle.as_deref());
            observe_handle(
                &mut max_h,
                blk.end.object.extension_dictionary_handle.as_deref(),
            );
            for e in &blk.entities {
                observe_entity(&mut max_h, e);
            }
            for ad in blk.attribute_definitions.values() {
                observe_handle(&mut max_h, ad.object.handle.as_deref());
                observe_handle(&mut max_h, ad.object.extension_dictionary_handle.as_deref());
            }
        }
        for e in doc.entities.all() {
            observe_entity(&mut max_h, e);
        }
        observe_handle(&mut max_h, doc.raster_variables.object.handle.as_deref());
        observe_handle(
            &mut max_h,
            doc.raster_variables.object.extension_dictionary_handle.as_deref(),
        );
        if let Some(ref wv) = doc.wipeout_variables {
            observe_handle(&mut max_h, wv.object.handle.as_deref());
            observe_handle(&mut max_h, wv.object.extension_dictionary_handle.as_deref());
        }
        if let Some(ref geo) = doc.geo_data {
            observe_handle(&mut max_h, geo.object.handle.as_deref());
            observe_handle(&mut max_h, geo.object.extension_dictionary_handle.as_deref());
        }
        if let Some(ref sun) = doc.sun {
            observe_handle(&mut max_h, sun.object.handle.as_deref());
            observe_handle(&mut max_h, sun.object.extension_dictionary_handle.as_deref());
        }
        for ss in &doc.sun_studies {
            observe_handle(&mut max_h, ss.object.handle.as_deref());
            observe_handle(&mut max_h, ss.object.extension_dictionary_handle.as_deref());
        }
        for rec in doc.object_database.items() {
            observe_handle(&mut max_h, Some(&rec.handle));
            observe_handle(&mut max_h, rec.extension_dictionary.as_deref());
        }
        max_h
    }

    fn collect_used_handles(doc: &DxfDocument) -> std::collections::HashSet<String> {
        use std::collections::HashSet;

        fn observe(set: &mut HashSet<String>, h: Option<&str>) {
            if let Some(s) = h {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    let stripped = trimmed.trim_start_matches('0');
                    let norm = if stripped.is_empty() {
                        "0".to_string()
                    } else {
                        stripped.to_ascii_uppercase()
                    };
                    set.insert(norm);
                }
            }
        }
        fn observe_entity(set: &mut HashSet<String>, e: &EntityObject) {
            observe(set, e.common().object.handle.as_deref());
            observe(set, e.common().object.extension_dictionary_handle.as_deref());
            match e {
                EntityObject::Insert(ins) => {
                    for a in &ins.attributes {
                        observe(set, a.object.handle.as_deref());
                        observe(set, a.object.extension_dictionary_handle.as_deref());
                    }
                    observe(set, ins.attribute_sequence_end_handle.as_deref());
                }
                EntityObject::Polyline2D(pl) => {
                    observe(set, pl.end_sequence_handle.as_deref());
                }
                EntityObject::Polyline3D(pl) => {
                    observe(set, pl.end_sequence_handle.as_deref());
                }
                EntityObject::PolyfaceMesh(pf) => {
                    observe(set, pf.end_sequence_handle.as_deref());
                }
                EntityObject::PolygonMesh(pm) => {
                    observe(set, pm.end_sequence_handle.as_deref());
                }
                EntityObject::Image(img) => {
                    observe(set, img.reactor_handle.as_deref());
                }
                _ => {}
            }
        }

        let mut used: HashSet<String> = HashSet::new();
        observe(&mut used, doc.layer_table_object.handle.as_deref());
        observe(
            &mut used,
            doc.layer_table_object.extension_dictionary_handle.as_deref(),
        );
        macro_rules! scan_table {
            ($table:expr) => {
                for item in $table.iter() {
                    observe(&mut used, item.table_data().object.handle.as_deref());
                    observe(
                        &mut used,
                        item.table_data().object.extension_dictionary_handle.as_deref(),
                    );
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
            observe(&mut used, blk.record.object.handle.as_deref());
            observe(
                &mut used,
                blk.record.object.extension_dictionary_handle.as_deref(),
            );
            observe(&mut used, blk.table.object.handle.as_deref());
            observe(
                &mut used,
                blk.table.object.extension_dictionary_handle.as_deref(),
            );
            observe(&mut used, blk.end.object.handle.as_deref());
            observe(
                &mut used,
                blk.end.object.extension_dictionary_handle.as_deref(),
            );
            for e in &blk.entities {
                observe_entity(&mut used, e);
            }
            for ad in blk.attribute_definitions.values() {
                observe(&mut used, ad.object.handle.as_deref());
                observe(&mut used, ad.object.extension_dictionary_handle.as_deref());
            }
        }
        for e in doc.entities.all() {
            observe_entity(&mut used, e);
        }
        observe(&mut used, doc.raster_variables.object.handle.as_deref());
        observe(
            &mut used,
            doc.raster_variables.object.extension_dictionary_handle.as_deref(),
        );
        if let Some(ref wv) = doc.wipeout_variables {
            observe(&mut used, wv.object.handle.as_deref());
            observe(&mut used, wv.object.extension_dictionary_handle.as_deref());
        }
        if let Some(ref geo) = doc.geo_data {
            observe(&mut used, geo.object.handle.as_deref());
            observe(&mut used, geo.object.extension_dictionary_handle.as_deref());
        }
        if let Some(ref sun) = doc.sun {
            observe(&mut used, sun.object.handle.as_deref());
            observe(&mut used, sun.object.extension_dictionary_handle.as_deref());
        }
        for ss in &doc.sun_studies {
            observe(&mut used, ss.object.handle.as_deref());
            observe(&mut used, ss.object.extension_dictionary_handle.as_deref());
        }
        for rec in doc.object_database.items() {
            observe(&mut used, Some(&rec.handle));
            observe(&mut used, rec.extension_dictionary.as_deref());
        }
        used
    }

    fn collect_missing_app_ids(doc: &DxfDocument) -> Vec<String> {
        use std::collections::HashSet;

        fn register_app(seen: &mut HashSet<String>, extra: &mut Vec<String>, name: &str) {
            let trimmed = name.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_uppercase()) {
                extra.push(trimmed.to_string());
            }
        }
        fn scan_obj(seen: &mut HashSet<String>, extra: &mut Vec<String>, obj: &DxfObject) {
            for xd in obj.x_data.values() {
                register_app(seen, extra, &xd.application_registry);
            }
        }
        fn scan_entity(seen: &mut HashSet<String>, extra: &mut Vec<String>, e: &EntityObject) {
            scan_obj(seen, extra, &e.common().object);
            match e {
                EntityObject::Insert(ins) => {
                    for a in &ins.attributes {
                        scan_obj(seen, extra, &a.object);
                    }
                }
                EntityObject::Dimension(d) => {
                    if !d.style_overrides_list.is_empty() {
                        register_app(seen, extra, "ACAD");
                    }
                }
                EntityObject::Leader(l) => {
                    if !l.style_overrides_list.is_empty() {
                        register_app(seen, extra, "ACAD");
                    }
                }
                EntityObject::Tolerance(t) => {
                    if !t.style_overrides.is_empty() || t.text_height > 0.0 {
                        register_app(seen, extra, "ACAD");
                    }
                }
                EntityObject::MText(mt) if mt.columns.is_some() => {
                    register_app(seen, extra, "ACAD");
                }
                _ => {}
            }
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut extra: Vec<String> = Vec::new();
        for app in doc.application_registries.iter() {
            seen.insert(app.name().trim().to_ascii_uppercase());
        }
        scan_obj(&mut seen, &mut extra, &doc.layer_table_object);
        macro_rules! scan_table_xd {
            ($table:expr) => {
                for item in $table.iter() {
                    scan_obj(&mut seen, &mut extra, &item.table_data().object);
                }
            };
        }
        scan_table_xd!(doc.application_registries);
        scan_table_xd!(doc.vports);
        scan_table_xd!(doc.linetypes);
        scan_table_xd!(doc.layers);
        for layer in doc.layers.iter() {
            if !layer.description.is_empty() {
                register_app(&mut seen, &mut extra, "AcAecLayerStandard");
            }
            if !layer.transparency.is_by_layer() && layer.transparency.value() != 0 {
                register_app(&mut seen, &mut extra, "AcCmTransparency");
            }
        }
        scan_table_xd!(doc.text_styles);
        for ts in doc.text_styles.iter() {
            if !ts.font_family_name.is_empty() {
                register_app(&mut seen, &mut extra, "ACAD");
            }
        }
        scan_table_xd!(doc.shape_styles);
        scan_table_xd!(doc.views);
        scan_table_xd!(doc.ucss);
        scan_table_xd!(doc.dimension_styles);
        scan_table_xd!(doc.mline_styles);
        scan_table_xd!(doc.mleader_styles);
        scan_table_xd!(doc.table_styles);
        scan_table_xd!(doc.groups);
        scan_table_xd!(doc.layouts);
        scan_table_xd!(doc.layer_states);
        scan_table_xd!(doc.image_definitions);
        scan_table_xd!(doc.underlay_dgn_definitions);
        scan_table_xd!(doc.underlay_dwf_definitions);
        scan_table_xd!(doc.underlay_pdf_definitions);
        for blk in doc.blocks.iter() {
            scan_obj(&mut seen, &mut extra, &blk.record.object);
            scan_obj(&mut seen, &mut extra, &blk.table.object);
            scan_obj(&mut seen, &mut extra, &blk.end.object);
            for ad in blk.attribute_definitions.values() {
                scan_obj(&mut seen, &mut extra, &ad.object);
            }
            for e in &blk.entities {
                scan_entity(&mut seen, &mut extra, e);
            }
        }
        for e in doc.entities.all() {
            scan_entity(&mut seen, &mut extra, e);
        }
        scan_obj(&mut seen, &mut extra, &doc.raster_variables.object);
        if let Some(ref wv) = doc.wipeout_variables {
            scan_obj(&mut seen, &mut extra, &wv.object);
        }
        if let Some(ref geo) = doc.geo_data {
            scan_obj(&mut seen, &mut extra, &geo.object);
        }
        if let Some(ref sun) = doc.sun {
            scan_obj(&mut seen, &mut extra, &sun.object);
        }
        for ss in &doc.sun_studies {
            scan_obj(&mut seen, &mut extra, &ss.object);
        }
        for rec in doc.object_database.items() {
            scan_obj(&mut seen, &mut extra, rec.payload.dxf_object());
            if let DxfDatabaseObjectPayload::SpatialFilter(sf) = &rec.payload {
                if sf.is_inverted {
                    register_app(&mut seen, &mut extra, "ACAD_XREC_ROUNDTRIP");
                }
            }
        }
        extra
    }

    fn write_body_sections(
        doc: &DxfDocument,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        use std::collections::HashMap;

        let layer_table_xdict_handles: Option<(String, String)> = if !doc.layer_states.is_empty() {
            let xdict_h = doc
                .layer_table_object
                .extension_dictionary_handle
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
            let states_dict_h = doc
                .object_database
                .get(&xdict_h)
                .and_then(|rec| match &rec.payload {
                    DxfDatabaseObjectPayload::Dictionary(d) => d
                        .try_get_value("ACAD_LAYERSTATES")
                        .map(str::to_string),
                    _ => None,
                })
                .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
            Some((xdict_h, states_dict_h))
        } else {
            None
        };

        // Precompute 3-way Image <-> IMAGEDEF_REACTOR <-> IMAGEDEF wiring so every Image
        // references a valid reactor handle and every IMAGEDEF lists those reactors.
        let mut image_reactor_map: HashMap<String, String> = HashMap::new();
        let mut imagedef_reactors: HashMap<String, Vec<String>> = HashMap::new();
        let mut collect_image_wiring = |ent: &EntityObject, seed: &mut u64| {
            if let EntityObject::Image(img) = ent {
                let rh = img
                    .reactor_handle
                    .as_deref()
                    .filter(|h| !h.trim().is_empty())
                    .map(|h| h.trim().to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(seed));
                if let Some(ih) = img.common.handle() {
                    image_reactor_map.insert(ih.trim().to_ascii_uppercase(), rh.clone());
                }
                let def_h = img
                    .definition_handle
                    .as_deref()
                    .filter(|h| !h.trim().is_empty())
                    .or_else(|| {
                        doc.image_definitions
                            .get(&img.definition_name)
                            .and_then(|d| d.table.object.handle.as_deref())
                    });
                if let Some(dh) = def_h {
                    let list = imagedef_reactors
                        .entry(dh.trim().to_ascii_uppercase())
                        .or_default();
                    if !list.iter().any(|existing| existing.eq_ignore_ascii_case(&rh)) {
                        list.push(rh);
                    }
                }
            }
        };
        for ent in doc.entities.all() {
            collect_image_wiring(ent, handle_seed);
        }
        for blk in doc.blocks.iter() {
            for ent in &blk.entities {
                collect_image_wiring(ent, handle_seed);
            }
        }

        let plot_style_handles: Option<(String, String)> =
            if doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2000 {
                let dict_h = doc
                    .object_database
                    .root()
                    .try_get_value("ACAD_PLOTSTYLENAME")
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                let normal_h = doc
                    .object_database
                    .get(&dict_h)
                    .and_then(|rec| match &rec.payload {
                        DxfDatabaseObjectPayload::DictionaryWithDefault(d) => d
                            .dictionary
                            .try_get_value("Normal")
                            .or(d.default_entry_handle.as_deref())
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string),
                        DxfDatabaseObjectPayload::Dictionary(d) => d
                            .try_get_value("Normal")
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string),
                        _ => None,
                    })
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                Some((dict_h, normal_h))
            } else {
                None
            };

        Self::write_classes(doc, w)?;
        Self::write_tables(
            doc,
            layer_table_xdict_handles.as_ref().map(|(x, _)| x.as_str()),
            plot_style_handles.as_ref().map(|(_, n)| n.as_str()),
            handle_seed,
            w,
        )?;
        Self::write_blocks(doc, &image_reactor_map, handle_seed, w)?;
        Self::write_entities(doc, &image_reactor_map, handle_seed, w)?;
        Self::write_objects(
            doc,
            layer_table_xdict_handles.as_ref(),
            plot_style_handles.as_ref(),
            &image_reactor_map,
            &imagedef_reactors,
            handle_seed,
            w,
        )?;
        if !doc.thumbnail_image.is_empty() {
            Self::write_thumbnail(doc, w)?;
        }
        if doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2013
            && !doc.acds_data_tags.is_empty()
        {
            Self::write_acds_data(doc, w)?;
        }

        w.write_str(0, DxfObjectCode::END_OF_FILE)?;
        Ok(())
    }

    fn write_acds_data(doc: &DxfDocument, w: &mut dyn ICodeValueWriter) -> Result<()> {
        Self::begin_section(w, DxfObjectCode::ACDS_DATA_SECTION)?;
        Self::write_io_tags(&doc.acds_data_tags, w)?;
        Self::end_section(w)
    }

    fn begin_section(w: &mut dyn ICodeValueWriter, name: &str) -> Result<()> {
        w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
        w.write_str(2, name)
    }

    fn end_section(w: &mut dyn ICodeValueWriter) -> Result<()> {
        w.write_str(0, DxfObjectCode::END_SECTION)
    }

    fn write_header(
        doc: &DxfDocument,
        handseed: &str,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let hv = &doc.drawing_variables;
        Self::begin_section(w, DxfObjectCode::HEADER_SECTION)?;

        w.write_str(9, HeaderVariableCode::ACAD_VER)?;
        w.write_str(1, hv.acad_ver.as_code())?;

        w.write_str(9, HeaderVariableCode::DWG_CODE_PAGE)?;
        w.write_str(3, &hv.dwg_code_page)?;

        if hv.acad_ver >= DxfVersion::AutoCad2004 {
            w.write_str(9, HeaderVariableCode::LAST_SAVED_BY)?;
            w.write_str(1, &hv.last_saved_by)?;
        }

        w.write_str(9, HeaderVariableCode::HANDLE_SEED)?;
        w.write_str(5, handseed)?;

        w.write_str(9, HeaderVariableCode::ANGBASE)?;
        w.write_f64(50, hv.angbase)?;

        w.write_str(9, HeaderVariableCode::ANGDIR)?;
        w.write_i16(70, hv.angdir as i16)?;

        w.write_str(9, HeaderVariableCode::ATT_MODE)?;
        w.write_i16(70, hv.att_mode as i16)?;

        w.write_str(9, HeaderVariableCode::A_UNITS)?;
        w.write_i16(70, hv.a_units as i16)?;

        w.write_str(9, HeaderVariableCode::A_UPREC)?;
        w.write_i16(70, hv.a_uprec)?;

        w.write_str(9, HeaderVariableCode::CE_COLOR)?;
        w.write_i16(62, hv.ce_color.index)?;

        w.write_str(9, HeaderVariableCode::CE_LT_SCALE)?;
        w.write_f64(40, hv.ce_lt_scale)?;

        w.write_str(9, HeaderVariableCode::CE_LTYPE)?;
        w.write_str(6, &hv.ce_ltype)?;

        w.write_str(9, HeaderVariableCode::CE_LWEIGHT)?;
        w.write_i16(370, hv.ce_lweight.as_i16())?;

        w.write_str(9, HeaderVariableCode::C_LAYER)?;
        w.write_str(8, &hv.c_layer)?;

        w.write_str(9, HeaderVariableCode::CML_JUST)?;
        w.write_i16(70, hv.cml_just as i16)?;

        w.write_str(9, HeaderVariableCode::CML_SCALE)?;
        w.write_f64(40, hv.cml_scale)?;

        w.write_str(9, HeaderVariableCode::CML_STYLE)?;
        w.write_str(2, &hv.cml_style)?;

        w.write_str(9, HeaderVariableCode::DIM_STYLE)?;
        w.write_str(2, &hv.dim_style)?;

        w.write_str(9, HeaderVariableCode::TEXT_SIZE)?;
        w.write_f64(40, hv.text_size)?;

        w.write_str(9, HeaderVariableCode::TEXT_STYLE)?;
        w.write_str(7, &hv.text_style)?;

        w.write_str(9, HeaderVariableCode::L_UNITS)?;
        w.write_i16(70, hv.l_units as i16)?;

        w.write_str(9, HeaderVariableCode::L_UPREC)?;
        w.write_i16(70, hv.l_uprec)?;

        w.write_str(9, HeaderVariableCode::MIRR_TEXT)?;
        w.write_i16(70, i16::from(hv.mirr_text))?;

        w.write_str(9, HeaderVariableCode::EXTNAMES)?;
        w.write_bool(290, hv.extnames)?;

        w.write_str(9, HeaderVariableCode::INS_BASE)?;
        w.write_f64(10, hv.ins_base.x)?;
        w.write_f64(20, hv.ins_base.y)?;
        w.write_f64(30, hv.ins_base.z)?;

        w.write_str(9, HeaderVariableCode::INS_UNITS)?;
        w.write_i16(70, hv.ins_units as i16)?;

        w.write_str(9, HeaderVariableCode::LT_SCALE)?;
        w.write_f64(40, hv.lt_scale)?;

        w.write_str(9, HeaderVariableCode::LW_DISPLAY)?;
        w.write_bool(290, hv.lw_display)?;

        w.write_str(9, HeaderVariableCode::PD_MODE)?;
        w.write_i16(70, hv.pd_mode as i16)?;

        w.write_str(9, HeaderVariableCode::PD_SIZE)?;
        w.write_f64(40, hv.pd_size)?;

        w.write_str(9, HeaderVariableCode::P_LINE_GEN)?;
        w.write_i16(70, hv.p_line_gen)?;

        w.write_str(9, HeaderVariableCode::PS_LT_SCALE)?;
        w.write_i16(70, hv.ps_lt_scale)?;

        w.write_str(9, HeaderVariableCode::SPLINE_SEGS)?;
        w.write_i16(70, hv.spline_segs)?;

        w.write_str(9, HeaderVariableCode::SURF_U)?;
        w.write_i16(70, hv.surf_u)?;

        w.write_str(9, HeaderVariableCode::SURF_V)?;
        w.write_i16(70, hv.surf_v)?;

        w.write_str(9, HeaderVariableCode::TD_CREATE)?;
        w.write_f64(40, DrawingTime::to_julian_calendar(hv.td_create))?;

        w.write_str(9, HeaderVariableCode::TDU_CREATE)?;
        w.write_f64(40, DrawingTime::to_julian_calendar(hv.tdu_create))?;

        w.write_str(9, HeaderVariableCode::TD_UPDATE)?;
        w.write_f64(40, DrawingTime::to_julian_calendar(hv.td_update))?;

        w.write_str(9, HeaderVariableCode::TDU_UPDATE)?;
        w.write_f64(40, DrawingTime::to_julian_calendar(hv.tdu_update))?;

        w.write_str(9, HeaderVariableCode::TDIN_DWG)?;
        w.write_f64(40, DrawingTime::to_elapsed_days(hv.tdin_dwg))?;

        w.write_str(9, HeaderVariableCode::UCS_ORG)?;
        w.write_f64(10, hv.ucs_org.x)?;
        w.write_f64(20, hv.ucs_org.y)?;
        w.write_f64(30, hv.ucs_org.z)?;

        w.write_str(9, HeaderVariableCode::UCS_X_DIR)?;
        w.write_f64(10, hv.ucs_x_dir.x)?;
        w.write_f64(20, hv.ucs_x_dir.y)?;
        w.write_f64(30, hv.ucs_x_dir.z)?;

        w.write_str(9, HeaderVariableCode::UCS_Y_DIR)?;
        w.write_f64(10, hv.ucs_y_dir.x)?;
        w.write_f64(20, hv.ucs_y_dir.y)?;
        w.write_f64(30, hv.ucs_y_dir.z)?;

        // Emit standard $DIM* header variables authoritatively from active DimensionStyle
        // so loaded $DIM* entries in custom_variables never shadow or duplicate live edits.
        let mut emitted_dim_vars: std::collections::HashSet<&'static str> =
            std::collections::HashSet::new();
        if let Some(ds) = doc
            .dimension_styles
            .get(&hv.dim_style)
            .or_else(|| doc.dimension_styles.get(DimensionStyle::DEFAULT_NAME))
        {
            macro_rules! emit_f64 {
                ($name:expr, $code:expr, $val:expr) => {
                    emitted_dim_vars.insert($name);
                    w.write_str(9, $name)?;
                    w.write_f64($code, $val)?;
                };
            }
            macro_rules! emit_i16 {
                ($name:expr, $code:expr, $val:expr) => {
                    emitted_dim_vars.insert($name);
                    w.write_str(9, $name)?;
                    w.write_i16($code, $val)?;
                };
            }
            macro_rules! emit_str {
                ($name:expr, $code:expr, $val:expr) => {
                    emitted_dim_vars.insert($name);
                    w.write_str(9, $name)?;
                    w.write_str($code, $val)?;
                };
            }

            let dimgap = if ds.tolerances.display_method
                == DimensionStyleTolerancesDisplayMethod::Basic
            {
                -ds.text_offset.abs()
            } else {
                ds.text_offset
            };
            let dimpost = if ds.dim_prefix.is_empty() && ds.dim_suffix.is_empty() {
                String::new()
            } else {
                format!("{}<>{}", ds.dim_prefix, ds.dim_suffix)
            };
            let dimapost = if ds.alternate_units.prefix.is_empty()
                && ds.alternate_units.suffix.is_empty()
            {
                String::new()
            } else {
                format!("{}[]{}", ds.alternate_units.prefix, ds.alternate_units.suffix)
            };
            let dimtol = i16::from(matches!(
                ds.tolerances.display_method,
                DimensionStyleTolerancesDisplayMethod::Symmetrical
                    | DimensionStyleTolerancesDisplayMethod::Deviation
            ));
            let dimlim = i16::from(
                ds.tolerances.display_method == DimensionStyleTolerancesDisplayMethod::Limits,
            );
            let dimzin = Self::encode_dimzin_bits(
                ds.suppress_zero_feet,
                ds.suppress_zero_inches,
                ds.suppress_linear_leading_zeros,
                ds.suppress_linear_trailing_zeros,
            );
            let dimtzin = Self::encode_dimzin_bits(
                ds.tolerances.suppress_zero_feet,
                ds.tolerances.suppress_zero_inches,
                ds.tolerances.suppress_linear_leading_zeros,
                ds.tolerances.suppress_linear_trailing_zeros,
            );
            let dimaltz = Self::encode_dimzin_bits(
                ds.alternate_units.suppress_zero_feet,
                ds.alternate_units.suppress_zero_inches,
                ds.alternate_units.suppress_linear_leading_zeros,
                ds.alternate_units.suppress_linear_trailing_zeros,
            );
            let dimalttz = Self::encode_dimzin_bits(
                ds.tolerances.alternate_suppress_zero_feet,
                ds.tolerances.alternate_suppress_zero_inches,
                ds.tolerances.alternate_suppress_linear_leading_zeros,
                ds.tolerances.alternate_suppress_linear_trailing_zeros,
            );
            let dimaltu = if ds.alternate_units.stacked_units {
                match ds.alternate_units.length_units {
                    crate::units::LinearUnitType::Architectural => 7,
                    crate::units::LinearUnitType::Fractional => 8,
                    other => other as i16,
                }
            } else {
                ds.alternate_units.length_units as i16
            };
            let dimazin = i16::from(ds.suppress_angular_leading_zeros)
                | (i16::from(ds.suppress_angular_trailing_zeros) << 1);

            emit_f64!("$DIMSCALE", 40, ds.dim_scale_overall);
            emit_f64!("$DIMASZ", 40, ds.arrow_size);
            emit_f64!("$DIMEXO", 40, ds.ext_line_offset);
            emit_f64!("$DIMDLI", 40, ds.dim_baseline_spacing);
            emit_f64!("$DIMEXE", 40, ds.ext_line_extend);
            emit_f64!("$DIMTXT", 40, ds.text_height);
            emit_f64!("$DIMCEN", 40, ds.center_mark_size);
            emit_f64!("$DIMTSZ", 40, ds.tick_size_value);
            emit_f64!("$DIMLFAC", 40, ds.dim_scale_linear);
            emit_f64!("$DIMTVP", 40, ds.dim_tvp);
            emit_f64!("$DIMTFAC", 40, ds.text_fraction_height_scale);
            emit_f64!("$DIMGAP", 40, dimgap);
            emit_f64!("$DIMRND", 40, ds.dim_roundoff);
            emit_f64!("$DIMDLE", 40, ds.dim_line_extend);
            emit_f64!("$DIMTP", 40, ds.tolerances.upper_limit);
            emit_f64!("$DIMTM", 40, ds.tolerances.lower_limit);
            emit_f64!("$DIMALTRND", 40, ds.alternate_units.roundoff);
            emit_str!("$DIMPOST", 1, &dimpost);
            emit_str!("$DIMAPOST", 1, &dimapost);
            emit_i16!("$DIMALT", 70, i16::from(ds.alternate_units.enabled));
            emit_i16!("$DIMALTD", 70, ds.alternate_units.length_precision);
            emit_f64!("$DIMALTF", 40, ds.alternate_units.multiplier);
            emit_i16!("$DIMTOL", 70, dimtol);
            emit_i16!("$DIMLIM", 70, dimlim);
            emit_i16!("$DIMTIH", 70, i16::from(ds.text_inside_horizontal));
            emit_i16!("$DIMTOH", 70, i16::from(ds.text_outside_horizontal));
            emit_i16!("$DIMSE1", 70, i16::from(ds.ext_line1_off));
            emit_i16!("$DIMSE2", 70, i16::from(ds.ext_line2_off));
            emit_i16!("$DIMTAD", 70, ds.text_vertical_placement as i16);
            emit_i16!("$DIMZIN", 70, dimzin);
            emit_i16!("$DIMDEC", 70, ds.length_precision);
            emit_i16!("$DIMTDEC", 70, ds.tolerances.precision);
            emit_i16!("$DIMALTU", 70, dimaltu);
            emit_i16!("$DIMALTTD", 70, ds.tolerances.alternate_precision);
            emit_i16!("$DIMAUNIT", 70, ds.dim_angular_units as i16);
            emit_i16!("$DIMJUST", 70, ds.text_horizontal_placement as i16);
            emit_i16!("$DIMSD1", 70, i16::from(ds.dim_line1_off));
            emit_i16!("$DIMSD2", 70, i16::from(ds.dim_line2_off));
            emit_i16!("$DIMTOLJ", 70, ds.tolerances.vertical_placement as i16);
            emit_i16!("$DIMTZIN", 70, dimtzin);
            emit_i16!("$DIMALTZ", 70, dimaltz);
            emit_i16!("$DIMALTTZ", 70, dimalttz);
            emit_i16!("$DIMUPT", 70, i16::from(ds.user_positioned_text_flag));
            emit_i16!("$DIMTOFL", 70, i16::from(ds.fit_dim_line_force));
            emit_i16!("$DIMTIX", 70, i16::from(ds.fit_text_inside));
            emit_i16!("$DIMSOXD", 70, i16::from(ds.fit_dim_line_inside));
            emit_i16!("$DIMCLRD", 70, ds.dim_line_color.index);
            emit_i16!("$DIMCLRE", 70, ds.ext_line_color.index);
            emit_i16!("$DIMCLRT", 70, ds.text_color.index);
            emit_i16!("$DIMADEC", 70, ds.angular_precision);
            emit_i16!("$DIMLUNIT", 70, ds.dim_length_units as i16);
            emit_i16!("$DIMDSEP", 70, ds.decimal_separator as i16);
            emit_i16!("$DIMTMOVE", 70, ds.fit_text_move as i16);
            emit_i16!("$DIMLWD", 70, ds.dim_line_lineweight.as_i16());
            emit_i16!("$DIMLWE", 70, ds.ext_line_lineweight.as_i16());
            emit_str!("$DIMTXSTY", 7, &ds.text_style);
            emit_i16!("$DIMSAH", 70, i16::from(ds.dim_arrow1 != ds.dim_arrow2));
            emit_i16!("$DIMATFIT", 70, ds.fit_options as i16);
            emit_i16!("$DIMAZIN", 70, dimazin);
            emit_i16!("$DIMFRAC", 70, ds.fractional_type as i16);
        }

        for var in hv.custom_variables.values() {
            if emitted_dim_vars.contains(var.name.to_ascii_uppercase().as_str()) {
                continue;
            }
            w.write_str(9, &var.name)?;
            match &var.value {
                HeaderVariableValue::Vector3(v) => {
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    if var.group_code != 20 {
                        w.write_f64(30, v.z)?;
                    }
                }
                _ => match crate::io::dxf_group_code::DxfGroupCode::try_get_value_type(var.group_code) {
                    Some(crate::io::dxf_group_code::DxfTagValueType::Double) => {
                        let f = match &var.value {
                            HeaderVariableValue::Float(v) => *v,
                            HeaderVariableValue::Int16(v) => f64::from(*v),
                            HeaderVariableValue::Int32(v) => f64::from(*v),
                            HeaderVariableValue::Int64(v) => *v as f64,
                            HeaderVariableValue::Bool(v) => f64::from(u8::from(*v)),
                            HeaderVariableValue::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
                            HeaderVariableValue::Vector3(v) => v.x,
                        };
                        w.write_f64(var.group_code, f)?;
                    }
                    Some(crate::io::dxf_group_code::DxfTagValueType::Int16) => {
                        let n = match &var.value {
                            HeaderVariableValue::Int16(v) => *v,
                            HeaderVariableValue::Int32(v) => *v as i16,
                            HeaderVariableValue::Int64(v) => *v as i16,
                            HeaderVariableValue::Bool(v) => i16::from(*v),
                            HeaderVariableValue::Float(v) => *v as i16,
                            HeaderVariableValue::String(s) => s.trim().parse::<i16>().unwrap_or(0),
                            HeaderVariableValue::Vector3(_) => 0,
                        };
                        w.write_i16(var.group_code, n)?;
                    }
                    Some(crate::io::dxf_group_code::DxfTagValueType::Int32) => {
                        let n = match &var.value {
                            HeaderVariableValue::Int32(v) => *v,
                            HeaderVariableValue::Int16(v) => i32::from(*v),
                            HeaderVariableValue::Int64(v) => *v as i32,
                            HeaderVariableValue::Bool(v) => i32::from(*v),
                            HeaderVariableValue::Float(v) => *v as i32,
                            HeaderVariableValue::String(s) => s.trim().parse::<i32>().unwrap_or(0),
                            HeaderVariableValue::Vector3(_) => 0,
                        };
                        w.write_i32(var.group_code, n)?;
                    }
                    Some(crate::io::dxf_group_code::DxfTagValueType::Int64) => {
                        let n = match &var.value {
                            HeaderVariableValue::Int64(v) => *v,
                            HeaderVariableValue::Int32(v) => i64::from(*v),
                            HeaderVariableValue::Int16(v) => i64::from(*v),
                            HeaderVariableValue::Bool(v) => i64::from(*v),
                            HeaderVariableValue::Float(v) => *v as i64,
                            HeaderVariableValue::String(s) => s.trim().parse::<i64>().unwrap_or(0),
                            HeaderVariableValue::Vector3(_) => 0,
                        };
                        w.write_i64(var.group_code, n)?;
                    }
                    Some(crate::io::dxf_group_code::DxfTagValueType::Boolean) => {
                        let b = match &var.value {
                            HeaderVariableValue::Bool(v) => *v,
                            HeaderVariableValue::Int16(v) => *v != 0,
                            HeaderVariableValue::Int32(v) => *v != 0,
                            HeaderVariableValue::Int64(v) => *v != 0,
                            HeaderVariableValue::Float(v) => *v != 0.0,
                            HeaderVariableValue::String(s) => {
                                let t = s.trim();
                                t == "1" || t.eq_ignore_ascii_case("true")
                            }
                            HeaderVariableValue::Vector3(_) => false,
                        };
                        w.write_bool(var.group_code, b)?;
                    }
                    _ => {
                        let s = match &var.value {
                            HeaderVariableValue::String(s) => s.clone(),
                            HeaderVariableValue::Int16(v) => v.to_string(),
                            HeaderVariableValue::Int32(v) => v.to_string(),
                            HeaderVariableValue::Int64(v) => v.to_string(),
                            HeaderVariableValue::Float(v) => v.to_string(),
                            HeaderVariableValue::Bool(v) => u8::from(*v).to_string(),
                            HeaderVariableValue::Vector3(_) => String::new(),
                        };
                        w.write_str(var.group_code, &s)?;
                    }
                },
            }
        }

        Self::end_section(w)
    }

    fn encode_dimzin_bits(
        suppress_zero_feet: bool,
        suppress_zero_inches: bool,
        suppress_leading: bool,
        suppress_trailing: bool,
    ) -> i16 {
        let base = match (suppress_zero_feet, suppress_zero_inches) {
            (true, true) => 0,
            (false, false) => 1,
            (false, true) => 2,
            (true, false) => 3,
        };
        base | if suppress_leading { 4 } else { 0 } | if suppress_trailing { 8 } else { 0 }
    }

    fn encode_ac_cm_entity_color(color: crate::aci_color::AciColor) -> i32 {
        if color.is_by_layer() {
            0xC000_0000_u32 as i32
        } else if color.is_by_block() {
            0xC100_0000_u32 as i32
        } else if color.use_true_color {
            (0xC200_0000_u32 | (color.to_true_color() as u32 & 0x00FF_FFFF)) as i32
        } else {
            (0xC300_0000_u32 | (color.index.clamp(0, 255) as u32)) as i32
        }
    }

    fn write_classes(doc: &DxfDocument, w: &mut dyn ICodeValueWriter) -> Result<()> {
        use std::collections::HashSet;

        Self::begin_section(w, DxfObjectCode::CLASSES_SECTION)?;
        let write_instance_count = doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2004;

        let mut classes: Vec<crate::dxf_class::DxfClass> = doc.classes.clone();
        let mut seen: HashSet<String> = classes
            .iter()
            .map(|c| c.dxf_name.to_ascii_uppercase())
            .collect();

        let mut counts: std::collections::HashMap<&'static str, i32> =
            std::collections::HashMap::new();
        let mut bump = |name: &'static str| {
            *counts.entry(name).or_insert(0) += 1;
        };

        let mut scan_entity = |ent: &EntityObject| match ent {
            EntityObject::Hatch(_) => bump("HATCH"),
            EntityObject::Polyline2D(pl) if !pl.uses_heavyweight_format() => bump("LWPOLYLINE"),
            EntityObject::Image(_) => {
                bump("IMAGE");
                bump("IMAGEDEF_REACTOR");
            }
            EntityObject::Wipeout(_) => bump("WIPEOUT"),
            EntityObject::Dimension(d) if d.dimension_type == DimensionType::ArcLength => {
                bump("ARC_DIMENSION");
            }
            EntityObject::Underlay(u) => match u.underlay_type {
                UnderlayType::PDF => bump("PDFUNDERLAY"),
                UnderlayType::DWF => bump("DWFUNDERLAY"),
                UnderlayType::DGN => bump("DGNUNDERLAY"),
            },
            EntityObject::Mesh(_) => bump("MESH"),
            EntityObject::Helix(_) => bump("HELIX"),
            EntityObject::MultiLeader(_) => bump("MULTILEADER"),
            EntityObject::Table(_) => bump("ACAD_TABLE"),
            EntityObject::Light(_) => bump("LIGHT"),
            EntityObject::Section(_) => bump("SECTION"),
            EntityObject::Ole2Frame(_) => bump("OLE2FRAME"),
            EntityObject::Opaque(o) => match o.entity_name.to_ascii_uppercase().as_str() {
                "OLE2FRAME" => bump("OLE2FRAME"),
                "ACAD_PROXY_ENTITY" => bump("ACAD_PROXY_ENTITY"),
                "SURFACE" => bump("SURFACE"),
                "PLANESURFACE" => bump("PLANESURFACE"),
                _ => {}
            },
            _ => {}
        };

        for ent in doc.entities.all() {
            scan_entity(ent);
        }
        for blk in doc.blocks.iter() {
            for ent in &blk.entities {
                scan_entity(ent);
            }
        }
        for _ in 0..doc.image_definitions.len() {
            bump("IMAGEDEF");
        }
        bump("RASTERVARIABLES");
        if doc.wipeout_variables.is_some() {
            bump("WIPEOUTVARIABLES");
        }
        for _ in 0..doc.underlay_pdf_definitions.len() {
            bump("PDFDEFINITION");
        }
        for _ in 0..doc.underlay_dwf_definitions.len() {
            bump("DWFDEFINITION");
        }
        for _ in 0..doc.underlay_dgn_definitions.len() {
            bump("DGNDEFINITION");
        }
        for _ in 0..doc.mleader_styles.len() {
            bump("MLEADERSTYLE");
        }
        for _ in 0..doc.table_styles.len() {
            bump("TABLESTYLE");
        }
        if doc.geo_data.is_some() {
            bump("GEODATA");
        }
        if doc.sun.is_some() {
            bump("SUN");
        }
        for _ in 0..doc.sun_studies.len() {
            bump("SUNSTUDY");
        }
        for _ in 0..doc.layouts.len() {
            bump("LAYOUT");
        }
        for _ in 0..doc.layer_states.len() {
            bump("XRECORD");
        }
        for rec in doc.object_database.items() {
            match &rec.payload {
                DxfDatabaseObjectPayload::DictionaryWithDefault(_) => bump("ACDBDICTIONARYWDFLT"),
                DxfDatabaseObjectPayload::DictionaryVariable(_) => bump("DICTIONARYVAR"),
                DxfDatabaseObjectPayload::Placeholder(_) => bump("ACDBPLACEHOLDER"),
                DxfDatabaseObjectPayload::XRecord(_) => bump("XRECORD"),
                DxfDatabaseObjectPayload::IdBuffer(_) => bump("IDBUFFER"),
                DxfDatabaseObjectPayload::SpatialFilter(_) => bump("SPATIAL_FILTER"),
                DxfDatabaseObjectPayload::SpatialIndex(_) => bump("SPATIAL_INDEX"),
                DxfDatabaseObjectPayload::LayerIndex(_) => bump("LAYER_INDEX"),
                DxfDatabaseObjectPayload::LayerFilter(_) => bump("LAYER_FILTER"),
                DxfDatabaseObjectPayload::ObjectPtr(_) => bump("OBJECT_PTR"),
                DxfDatabaseObjectPayload::CellStyleMap(_) => bump("CELLSTYLEMAP"),
                DxfDatabaseObjectPayload::TableContent(_) => bump("TABLECONTENT"),
                DxfDatabaseObjectPayload::TableGeometry(_) => bump("TABLEGEOMETRY"),
                DxfDatabaseObjectPayload::FieldList(_) => bump("FIELDLIST"),
                DxfDatabaseObjectPayload::Scale(_) => bump("SCALE"),
                DxfDatabaseObjectPayload::Material(_) => bump("MATERIAL"),
                DxfDatabaseObjectPayload::VisualStyle(_) => bump("VISUALSTYLE"),
                DxfDatabaseObjectPayload::LightList(_) => bump("LIGHTLIST"),
                DxfDatabaseObjectPayload::SortentsTable(_) => bump("SORTENTSTABLE"),
                DxfDatabaseObjectPayload::SectionSettings(_) => bump("SECTIONSETTINGS"),
                DxfDatabaseObjectPayload::SectionManager(_) => bump("SECTIONMANAGER"),
                DxfDatabaseObjectPayload::DataTable(_) => bump("DATATABLE"),
                DxfDatabaseObjectPayload::VbaProject(_) => bump("VBA_PROJECT"),
                DxfDatabaseObjectPayload::DimAssoc(_) => bump("DIMASSOC"),
                DxfDatabaseObjectPayload::Field(_) => bump("FIELD"),
                DxfDatabaseObjectPayload::WipeoutVariables(_) => bump("WIPEOUTVARIABLES"),
                DxfDatabaseObjectPayload::TableStyle(_) => bump("TABLESTYLE"),
                DxfDatabaseObjectPayload::MLeaderStyle(_) => bump("MLEADERSTYLE"),
                DxfDatabaseObjectPayload::GeoData(_) => bump("GEODATA"),
                DxfDatabaseObjectPayload::Sun(_) => bump("SUN"),
                DxfDatabaseObjectPayload::SunStudy(_) => bump("SUNSTUDY"),
                DxfDatabaseObjectPayload::Opaque(o) => {
                    match o.object.code_name.to_ascii_uppercase().as_str() {
                        "FIELDLIST" => bump("FIELDLIST"),
                        "SCALE" => bump("SCALE"),
                        "MATERIAL" => bump("MATERIAL"),
                        "VISUALSTYLE" => bump("VISUALSTYLE"),
                        "DBCOLOR" => bump("DBCOLOR"),
                        "ACAD_PROXY_OBJECT" => bump("ACAD_PROXY_OBJECT"),
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        if doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2000 {
            counts.entry("ACDBDICTIONARYWDFLT").or_insert(1);
            counts.entry("ACDBPLACEHOLDER").or_insert(1);
        }

        let catalog: &[(&'static str, &'static str, &'static str, i32, bool)] = &[
            ("HATCH", "AcDbHatch", "ObjectDBX Classes", 0, true),
            ("LWPOLYLINE", "AcDbPolyline", "ObjectDBX Classes", 0, true),
            ("IMAGE", "AcDbRasterImage", "ISM", 127, true),
            ("IMAGEDEF", "AcDbRasterImageDef", "ISM", 0, false),
            ("IMAGEDEF_REACTOR", "AcDbRasterImageDefReactor", "ISM", 1, false),
            ("RASTERVARIABLES", "AcDbRasterVariables", "ISM", 0, false),
            ("WIPEOUT", "AcDbWipeout", "WipeOut", 127, true),
            ("WIPEOUTVARIABLES", "AcDbWipeoutVariables", "WipeOut", 0, false),
            ("ARC_DIMENSION", "AcDbArcDimension", "ObjectDBX Classes", 0, true),
            ("PDFUNDERLAY", "AcDbPdfReference", "ObjectDBX Classes", 4095, true),
            ("PDFDEFINITION", "AcDbPdfDefinition", "ObjectDBX Classes", 0, false),
            ("DWFUNDERLAY", "AcDbDwfReference", "ObjectDBX Classes", 4095, true),
            ("DWFDEFINITION", "AcDbDwfDefinition", "ObjectDBX Classes", 0, false),
            ("DGNUNDERLAY", "AcDbDgnReference", "ObjectDBX Classes", 4095, true),
            ("DGNDEFINITION", "AcDbDgnDefinition", "ObjectDBX Classes", 0, false),
            ("MESH", "AcDbSubDMesh", "ObjectDBX Classes", 0, true),
            ("HELIX", "AcDbHelix", "ObjectDBX Classes", 4095, true),
            ("MULTILEADER", "AcDbMLeader", "ACDB_MLEADER_CLASS", 1025, true),
            ("MLEADERSTYLE", "AcDbMLeaderStyle", "ACDB_MLEADERSTYLE_CLASS", 4095, false),
            ("ACAD_TABLE", "AcDbTable", "ObjectDBX Classes", 1025, true),
            ("TABLESTYLE", "AcDbTableStyle", "ObjectDBX Classes", 4095, false),
            ("ACDBDICTIONARYWDFLT", "AcDbDictionaryWithDefault", "ObjectDBX Classes", 0, false),
            ("DICTIONARYVAR", "AcDbDictionaryVar", "ObjectDBX Classes", 0, false),
            ("ACDBPLACEHOLDER", "AcDbPlaceHolder", "ObjectDBX Classes", 0, false),
            ("XRECORD", "AcDbXrecord", "ObjectDBX Classes", 0, false),
            ("IDBUFFER", "AcDbIdBuffer", "ObjectDBX Classes", 0, false),
            ("SPATIAL_FILTER", "AcDbSpatialFilter", "ObjectDBX Classes", 0, false),
            ("SPATIAL_INDEX", "AcDbSpatialIndex", "ObjectDBX Classes", 0, false),
            ("LAYER_INDEX", "AcDbLayerIndex", "ObjectDBX Classes", 0, false),
            ("LAYER_FILTER", "AcDbLayerFilter", "ObjectDBX Classes", 0, false),
            ("OBJECT_PTR", "CAseDLPNTableRecord", "ASE", 0, false),
            ("CELLSTYLEMAP", "AcDbCellStyleMap", "ObjectDBX Classes", 4095, false),
            ("TABLECONTENT", "AcDbTableContent", "ObjectDBX Classes", 4095, false),
            ("TABLEGEOMETRY", "AcDbTableGeometry", "ObjectDBX Classes", 4095, false),
            ("LIGHTLIST", "AcDbLightList", "SCENEOE", 0, false),
            ("SORTENTSTABLE", "AcDbSortentsTable", "ObjectDBX Classes", 0, false),
            ("SECTIONSETTINGS", "AcDbSectionSettings", "ObjectDBX Classes", 0, false),
            ("SECTIONMANAGER", "AcDbSectionManager", "ObjectDBX Classes", 0, false),
            ("DATATABLE", "AcDbDataTable", "ObjectDBX Classes", 0, false),
            ("VBA_PROJECT", "AcDbVbaProject", "ObjectDBX Classes", 0, false),
            ("DIMASSOC", "AcDbDimAssoc", "ObjectDBX Classes", 0, false),
            ("FIELD", "AcDbField", "ObjectDBX Classes", 0, false),
            ("LAYOUT", "AcDbLayout", "ObjectDBX Classes", 0, false),
            ("LIGHT", "AcDbLight", "SCENEOE", 1025, true),
            ("SECTION", "AcDbSection", "ObjectDBX Classes", 1025, true),
            ("GEODATA", "AcDbGeoData", "ObjectDBX Classes", 4095, false),
            ("SUN", "AcDbSun", "SCENEOE", 1153, false),
            ("SUNSTUDY", "AcDbSunStudy", "SCENEOE", 1153, false),
            ("FIELDLIST", "AcDbFieldList", "ObjectDBX Classes", 0, false),
            ("SCALE", "AcDbScale", "ObjectDBX Classes", 0, false),
            ("MATERIAL", "AcDbMaterial", "ObjectDBX Classes", 1153, false),
            ("VISUALSTYLE", "AcDbVisualStyle", "ObjectDBX Classes", 4095, false),
            ("DBCOLOR", "AcDbColor", "ObjectDBX Classes", 0, false),
            ("OLE2FRAME", "AcDbOle2Frame", "ObjectDBX Classes", 0, true),
            ("ACAD_PROXY_ENTITY", "AcDbZombieEntity", "ObjectDBX Classes", 0, true),
            ("ACAD_PROXY_OBJECT", "AcDbZombieObject", "ObjectDBX Classes", 0, false),
            ("SURFACE", "AcDbSurface", "ObjectDBX Classes", 4095, true),
            ("PLANESURFACE", "AcDbPlaneSurface", "ObjectDBX Classes", 4095, true),
        ];

        // Refresh instance counts on existing classes from live document counts.
        for cls in &mut classes {
            let key = cls.dxf_name.to_ascii_uppercase();
            if let Some(&cnt) = counts.get(key.as_str()) {
                cls.instance_count = cnt;
            }
        }

        for &(dxf_name, cpp_name, app_name, proxy_caps, is_entity) in catalog {
            if let Some(&cnt) = counts.get(dxf_name) {
                if cnt > 0 && seen.insert(dxf_name.to_string()) {
                    let mut cls = crate::dxf_class::DxfClass::new(dxf_name, cpp_name, app_name);
                    cls.proxy_capabilities = proxy_caps;
                    cls.instance_count = cnt;
                    cls.was_a_proxy = false;
                    cls.is_an_entity = is_entity;
                    classes.push(cls);
                }
            }
        }

        for cls in &classes {
            w.write_str(0, DxfObjectCode::CLASS)?;
            w.write_str(1, &cls.dxf_name)?;
            w.write_str(2, &cls.cpp_class_name)?;
            w.write_str(3, &cls.application_name)?;
            w.write_i32(90, cls.proxy_capabilities)?;
            if write_instance_count {
                w.write_i32(91, cls.instance_count)?;
            }
            w.write_i16(280, i16::from(cls.was_a_proxy))?;
            w.write_i16(281, i16::from(cls.is_an_entity))?;
        }
        Self::end_section(w)
    }

    fn begin_table(w: &mut dyn ICodeValueWriter, name: &str, handle: &str, count: usize) -> Result<()> {
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, name)?;
        w.write_str(5, handle)?;
        w.write_str(330, "0")?;
        w.write_str(100, SubclassMarker::TABLE)?;
        w.write_i16(70, count as i16)
    }

    fn end_table(w: &mut dyn ICodeValueWriter) -> Result<()> {
        w.write_str(0, DxfObjectCode::END_TABLE)
    }

    fn write_tables(
        doc: &DxfDocument,
        layer_table_xdict_handle: Option<&str>,
        default_plot_style_handle: Option<&str>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let ver = doc.drawing_variables.acad_ver;
        Self::begin_section(w, DxfObjectCode::TABLES_SECTION)?;

        // VPORT
        Self::begin_table(w, DxfObjectCode::VPORT_TABLE, "8", doc.vports.len())?;
        for vp in doc.vports.iter() {
            w.write_str(0, DxfObjectCode::VPORT)?;
            if let Some(h) = vp.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&vp.table.object, &[], w)?;
            w.write_str(330, "8")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::VPORT)?;
            w.write_str(2, vp.name())?;
            w.write_i16(70, vp.flags)?;
            w.write_f64(10, vp.lower_left_corner.x)?;
            w.write_f64(20, vp.lower_left_corner.y)?;
            w.write_f64(11, vp.upper_right_corner.x)?;
            w.write_f64(21, vp.upper_right_corner.y)?;
            w.write_f64(12, vp.view_center.x)?;
            w.write_f64(22, vp.view_center.y)?;
            w.write_f64(13, vp.snap_base_point.x)?;
            w.write_f64(23, vp.snap_base_point.y)?;
            w.write_f64(14, vp.snap_spacing.x)?;
            w.write_f64(24, vp.snap_spacing.y)?;
            w.write_f64(15, vp.grid_spacing.x)?;
            w.write_f64(25, vp.grid_spacing.y)?;
            w.write_f64(16, vp.direction.x)?;
            w.write_f64(26, vp.direction.y)?;
            w.write_f64(36, vp.direction.z)?;
            w.write_f64(17, vp.target.x)?;
            w.write_f64(27, vp.target.y)?;
            w.write_f64(37, vp.target.z)?;
            w.write_f64(40, vp.view_height)?;
            w.write_f64(41, vp.view_aspect_ratio)?;
            w.write_f64(42, vp.lens_length)?;
            w.write_f64(43, vp.front_clipping_plane)?;
            w.write_f64(44, vp.back_clipping_plane)?;
            w.write_f64(50, vp.snap_rotation_angle)?;
            w.write_f64(51, vp.view_twist_angle)?;
            w.write_i16(71, vp.view_mode_flags)?;
            w.write_i16(72, vp.circle_sides)?;
            w.write_i16(73, i16::from(vp.fast_zoom))?;
            w.write_i16(74, vp.ucs_icon)?;
            w.write_i16(75, i16::from(vp.snap_mode))?;
            w.write_i16(76, i16::from(vp.show_grid))?;
            w.write_i16(77, vp.snap_style_value)?;
            w.write_i16(78, vp.snap_isopair)?;
            if vp.render_mode_value != 0 {
                w.write_i16(281, vp.render_mode_value)?;
            }
            w.write_i16(65, i16::from(vp.ucs_per_viewport_flag))?;
            w.write_f64(110, vp.ucs_origin.x)?;
            w.write_f64(120, vp.ucs_origin.y)?;
            w.write_f64(130, vp.ucs_origin.z)?;
            w.write_f64(111, vp.ucs_x_axis.x)?;
            w.write_f64(121, vp.ucs_x_axis.y)?;
            w.write_f64(131, vp.ucs_x_axis.z)?;
            w.write_f64(112, vp.ucs_y_axis.x)?;
            w.write_f64(122, vp.ucs_y_axis.y)?;
            w.write_f64(132, vp.ucs_y_axis.z)?;
            w.write_i16(79, vp.ucs_orthographic_type_value)?;
            if !MathHelper::is_zero(vp.ucs_elevation_value) {
                w.write_f64(146, vp.ucs_elevation_value)?;
            }
            if let Some(ref ucs_ref) = vp.named_ucs_handle {
                if let Some(h) = doc.ucss.get(ucs_ref).and_then(|u| u.handle()) {
                    w.write_str(345, h)?;
                } else if !ucs_ref.is_empty()
                    && ucs_ref.chars().all(|c| c.is_ascii_hexdigit())
                {
                    w.write_str(345, ucs_ref)?;
                }
            }
            if let Some(ref ucs_ref) = vp.base_ucs {
                if let Some(h) = doc.ucss.get(ucs_ref).and_then(|u| u.handle()) {
                    w.write_str(346, h)?;
                } else if !ucs_ref.is_empty()
                    && ucs_ref.chars().all(|c| c.is_ascii_hexdigit())
                {
                    w.write_str(346, ucs_ref)?;
                }
            }
            if let Some(gb) = vp.grid_behavior {
                w.write_i16(60, gb)?;
            }
            if let Some(mg) = vp.major_grid_lines {
                w.write_i16(61, mg)?;
            }
            if ver >= DxfVersion::AutoCad2007 {
                if let Some(ref bg_h) = vp.background_handle {
                    if !bg_h.is_empty() {
                        w.write_str(332, bg_h)?;
                    }
                }
                if let Some(ref sp_h) = vp.shade_plot_handle {
                    if !sp_h.is_empty() {
                        w.write_str(333, sp_h)?;
                    }
                }
                if let Some(ref vs_h) = vp.visual_style_handle {
                    if !vs_h.is_empty() {
                        w.write_str(348, vs_h)?;
                    }
                }
                if let Some(dl_on) = vp.default_lighting_on {
                    w.write_bool(292, dl_on)?;
                }
                if let Some(dl_type) = vp.default_lighting_type {
                    w.write_i16(282, dl_type)?;
                }
                if let Some(b) = vp.brightness {
                    w.write_f64(141, b)?;
                }
                if let Some(c) = vp.contrast {
                    w.write_f64(142, c)?;
                }
                if let Some(ambient) = vp.ambient_light_color {
                    w.write_i16(63, ambient.index)?;
                    if ambient.use_true_color {
                        w.write_i32(421, ambient.to_true_color())?;
                    }
                }
                if let Some(ref cname) = vp.ambient_light_color_name {
                    if !cname.is_empty() {
                        w.write_str(431, cname)?;
                    }
                }
                if let Some(ref sun_h) = vp.sun_handle {
                    if !sun_h.is_empty() {
                        w.write_str(361, sun_h)?;
                    }
                }
            }
            Self::write_xdata(&vp.table.object, w)?;
        }
        Self::end_table(w)?;

        // LTYPE
        Self::begin_table(w, DxfObjectCode::LINETYPE_TABLE, "5", doc.linetypes.len())?;
        for lt in doc.linetypes.iter() {
            w.write_str(0, DxfObjectCode::LINETYPE)?;
            if let Some(h) = lt.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&lt.table.object, &[], w)?;
            w.write_str(330, "5")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::LINETYPE)?;
            w.write_str(2, lt.name())?;
            w.write_i16(70, 0)?;
            w.write_str(3, &lt.description)?;
            w.write_i16(72, 65)?;
            w.write_i16(73, lt.segments.len() as i16)?;
            w.write_f64(40, lt.length())?;
            for seg in &lt.segments {
                match seg {
                    LinetypeSegment::Simple { length } => {
                        w.write_f64(49, *length)?;
                        w.write_i16(74, 0)?;
                    }
                    LinetypeSegment::Text {
                        length,
                        text,
                        style,
                        offset,
                        rotation_type,
                        rotation,
                        scale,
                    } => {
                        w.write_f64(49, *length)?;
                        let flag74 = match rotation_type {
                            LinetypeSegmentRotationType::Absolute => 3,
                            LinetypeSegmentRotationType::Upright => 10,
                            LinetypeSegmentRotationType::Relative => 2,
                        };
                        w.write_i16(74, flag74)?;
                        w.write_i16(75, 0)?;
                        let style_h = doc
                            .text_styles
                            .get(style)
                            .and_then(|s| s.handle())
                            .or_else(|| {
                                doc.text_styles
                                    .get(TextStyle::DEFAULT_NAME)
                                    .and_then(|s| s.handle())
                            });
                        if let Some(h) = style_h {
                            w.write_str(340, h)?;
                        }
                        w.write_f64(46, *scale)?;
                        w.write_f64(50, *rotation)?;
                        w.write_f64(44, offset.x)?;
                        w.write_f64(45, offset.y)?;
                        w.write_str(9, text)?;
                    }
                    LinetypeSegment::Shape {
                        length,
                        shape_number,
                        style,
                        offset,
                        rotation_type,
                        rotation,
                        scale,
                        ..
                    } => {
                        w.write_f64(49, *length)?;
                        let flag74 = match rotation_type {
                            LinetypeSegmentRotationType::Absolute => 5,
                            LinetypeSegmentRotationType::Upright => 12,
                            LinetypeSegmentRotationType::Relative => 4,
                        };
                        w.write_i16(74, flag74)?;
                        w.write_i16(75, *shape_number)?;
                        let style_h = doc
                            .shape_styles
                            .get(style)
                            .and_then(|s| s.handle())
                            .or_else(|| doc.text_styles.get(style).and_then(|s| s.handle()))
                            .or_else(|| {
                                if !style.is_empty() && style.chars().all(|c| c.is_ascii_hexdigit()) {
                                    Some(style.as_str())
                                } else {
                                    None
                                }
                            });
                        if let Some(h) = style_h {
                            w.write_str(340, h)?;
                        }
                        w.write_f64(46, *scale)?;
                        w.write_f64(50, *rotation)?;
                        w.write_f64(44, offset.x)?;
                        w.write_f64(45, offset.y)?;
                    }
                }
            }
            Self::write_xdata(&lt.table.object, w)?;
        }
        Self::end_table(w)?;

        // LAYER
        let layer_table_handle = doc.layer_table_object.handle.as_deref().unwrap_or("2");
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::LAYER_TABLE)?;
        w.write_str(5, layer_table_handle)?;
        Self::write_object_reactors_and_xdict_opt(
            &doc.layer_table_object,
            &[],
            layer_table_xdict_handle,
            w,
        )?;
        w.write_str(330, "0")?;
        w.write_str(100, SubclassMarker::TABLE)?;
        w.write_i16(70, doc.layers.len() as i16)?;
        Self::write_xdata(&doc.layer_table_object, w)?;
        for layer in doc.layers.iter() {
            w.write_str(0, DxfObjectCode::LAYER)?;
            if let Some(h) = layer.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&layer.table.object, &[], w)?;
            w.write_str(330, layer_table_handle)?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::LAYER)?;
            w.write_str(2, layer.name())?;
            w.write_i16(70, layer.flags().bits())?;
            let color_idx = if layer.is_visible {
                layer.color.index.abs()
            } else {
                -layer.color.index.abs()
            };
            w.write_i16(62, color_idx)?;
            if layer.color.use_true_color && ver >= DxfVersion::AutoCad2004 {
                w.write_i32(420, layer.color.to_true_color())?;
            }
            if !layer.color_name.is_empty() && ver >= DxfVersion::AutoCad2004 {
                w.write_str(430, &layer.color_name)?;
            }
            w.write_str(6, &layer.linetype)?;
            w.write_bool(290, layer.plot)?;
            w.write_i16(370, layer.lineweight.as_i16())?;
            let plot_style_h = layer
                .plot_style_handle
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(default_plot_style_handle);
            if let Some(psh) = plot_style_h {
                w.write_str(390, psh)?;
            }
            if ver >= DxfVersion::AutoCad2007 {
                if let Some(ref mh) = layer.material_handle {
                    if !mh.is_empty() {
                        w.write_str(347, mh)?;
                    }
                }
            }
            let emit_layer_desc = !layer.description.is_empty();
            let emit_layer_trans =
                !layer.transparency.is_by_layer() && layer.transparency.value() != 0;
            Self::write_xdata_excluding(
                &layer.table.object,
                &["AcAecLayerStandard", "AcCmTransparency"],
                w,
            )?;
            if emit_layer_desc {
                w.write_str(1001, "AcAecLayerStandard")?;
                w.write_str(1000, "")?;
                w.write_str(1000, &layer.description)?;
            }
            if emit_layer_trans {
                w.write_str(1001, "AcCmTransparency")?;
                w.write_i32(1071, layer.transparency.to_alpha_value())?;
            }
        }
        Self::end_table(w)?;

        // STYLE
        Self::begin_table(
            w,
            DxfObjectCode::TEXT_STYLE_TABLE,
            "3",
            doc.text_styles.len() + doc.shape_styles.len(),
        )?;
        for ts in doc.text_styles.iter() {
            w.write_str(0, DxfObjectCode::TEXT_STYLE)?;
            if let Some(h) = ts.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&ts.table.object, &[], w)?;
            w.write_str(330, "3")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::TEXT_STYLE)?;
            w.write_str(2, ts.name())?;
            let style_flags = ts.flags.bits() | if ts.is_vertical { 4 } else { 0 };
            w.write_i16(70, style_flags)?;
            w.write_f64(40, ts.height)?;
            w.write_f64(41, ts.width_factor)?;
            w.write_f64(50, ts.oblique_angle)?;
            let gen = (if ts.is_backward { 2 } else { 0 }) | (if ts.is_upside_down { 4 } else { 0 });
            w.write_i16(71, gen)?;
            w.write_f64(42, ts.last_height.max(ts.height))?;
            w.write_str(3, &ts.font_file)?;
            w.write_str(4, &ts.big_font)?;
            if !ts.font_family_name.is_empty() {
                Self::write_xdata_excluding(&ts.table.object, &["ACAD"], w)?;
                w.write_str(1001, "ACAD")?;
                w.write_str(1000, &ts.font_family_name)?;
                let mut font_bits: i32 = 0;
                if ts.font_style.contains(FontStyle::ITALIC) {
                    font_bits |= 0x0100_0000;
                }
                if ts.font_style.contains(FontStyle::BOLD) {
                    font_bits |= 0x0200_0000;
                }
                w.write_i32(1071, font_bits)?;
                if let Some(acad) = ts
                    .table
                    .object
                    .x_data
                    .values()
                    .find(|x| x.application_registry.eq_ignore_ascii_case("ACAD"))
                {
                    let extra = Self::strip_text_style_ttf_records(&acad.x_data_record);
                    Self::write_xdata_records(&extra, w)?;
                }
            } else {
                Self::write_xdata(&ts.table.object, w)?;
            }
        }
        for ss in doc.shape_styles.iter() {
            w.write_str(0, DxfObjectCode::TEXT_STYLE)?;
            if let Some(h) = ss.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&ss.table.object, &[], w)?;
            w.write_str(330, "3")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::TEXT_STYLE)?;
            w.write_str(2, if ss.is_unnamed { "" } else { ss.name() })?;
            w.write_i16(70, ss.flags | 1)?;
            w.write_f64(40, ss.size)?;
            w.write_f64(41, ss.width_factor)?;
            w.write_f64(50, ss.oblique_angle)?;
            w.write_i16(71, ss.text_generation)?;
            w.write_f64(42, ss.last_height.max(ss.size))?;
            w.write_str(3, &ss.file)?;
            w.write_str(4, "")?;
            Self::write_xdata(&ss.table.object, w)?;
        }
        Self::end_table(w)?;

        // VIEW
        Self::begin_table(w, DxfObjectCode::VIEW_TABLE, "6", doc.views.len())?;
        for view in doc.views.iter() {
            w.write_str(0, DxfObjectCode::VIEW)?;
            if let Some(h) = view.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&view.table.object, &[], w)?;
            w.write_str(330, "6")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::VIEW)?;
            w.write_str(2, view.name())?;
            let view_flags = view.flags | if view.is_paper_space { 1 } else { 0 };
            w.write_i16(70, view_flags)?;
            w.write_f64(40, view.height)?;
            w.write_f64(10, view.view_center_dcs.x)?;
            w.write_f64(20, view.view_center_dcs.y)?;
            w.write_f64(41, view.width)?;
            w.write_f64(11, view.camera.x)?;
            w.write_f64(21, view.camera.y)?;
            w.write_f64(31, view.camera.z)?;
            w.write_f64(12, view.target.x)?;
            w.write_f64(22, view.target.y)?;
            w.write_f64(32, view.target.z)?;
            w.write_f64(42, view.lens_length)?;
            w.write_f64(43, view.front_clipping_plane)?;
            w.write_f64(44, view.back_clipping_plane)?;
            w.write_f64(50, view.rotation)?;
            w.write_i16(71, view.view_mode_flags)?;
            if view.render_mode_value != 0 {
                w.write_i16(281, view.render_mode_value)?;
            }
            if let Some(ref vu) = view.view_ucs {
                w.write_i16(72, 1)?;
                w.write_f64(110, vu.origin.x)?;
                w.write_f64(120, vu.origin.y)?;
                w.write_f64(130, vu.origin.z)?;
                w.write_f64(111, vu.x_axis.x)?;
                w.write_f64(121, vu.x_axis.y)?;
                w.write_f64(131, vu.x_axis.z)?;
                w.write_f64(112, vu.y_axis.x)?;
                w.write_f64(122, vu.y_axis.y)?;
                w.write_f64(132, vu.y_axis.z)?;
                w.write_i16(79, vu.orthographic_type)?;
                w.write_f64(146, vu.elevation)?;
                if let Some(ref named) = vu.named_ucs {
                    if let Some(h) = doc.ucss.get(named).and_then(|u| u.handle()) {
                        w.write_str(345, h)?;
                    } else if !named.is_empty() && named.chars().all(|c| c.is_ascii_hexdigit()) {
                        w.write_str(345, named)?;
                    }
                }
                if let Some(ref base) = vu.base_ucs {
                    if let Some(h) = doc.ucss.get(base).and_then(|u| u.handle()) {
                        w.write_str(346, h)?;
                    } else if !base.is_empty() && base.chars().all(|c| c.is_ascii_hexdigit()) {
                        w.write_str(346, base)?;
                    }
                }
            } else {
                w.write_i16(72, 0)?;
            }
            if ver >= DxfVersion::AutoCad2007 {
                if view.is_camera_plottable {
                    w.write_i16(73, 1)?;
                }
                if let Some(ref ls) = view.live_section {
                    if !ls.is_empty() {
                        w.write_str(334, ls)?;
                    }
                }
            }
            if view.view_ucs.is_none() {
                if let Some(ref ucs_ref) = view.ucs_name {
                    if let Some(h) = doc.ucss.get(ucs_ref).and_then(|u| u.handle()) {
                        w.write_str(345, h)?;
                    } else if !ucs_ref.is_empty()
                        && ucs_ref.chars().all(|c| c.is_ascii_hexdigit())
                    {
                        w.write_str(345, ucs_ref)?;
                    }
                }
            }
            if ver >= DxfVersion::AutoCad2007 {
                if let Some(ref bg_h) = view.background_handle {
                    if !bg_h.is_empty() {
                        w.write_str(332, bg_h)?;
                    }
                }
                if let Some(ref sp_h) = view.shade_plot_handle {
                    if !sp_h.is_empty() {
                        w.write_str(333, sp_h)?;
                    }
                }
                if let Some(ref vs_h) = view.visual_style_handle {
                    if !vs_h.is_empty() {
                        w.write_str(348, vs_h)?;
                    }
                }
                if let Some(dl_on) = view.default_lighting_on {
                    w.write_bool(292, dl_on)?;
                }
                if let Some(dl_type) = view.default_lighting_type {
                    w.write_i16(282, dl_type)?;
                }
                if let Some(b) = view.brightness {
                    w.write_f64(141, b)?;
                }
                if let Some(c) = view.contrast {
                    w.write_f64(142, c)?;
                }
                if let Some(ambient) = view.ambient_light_color {
                    w.write_i16(63, ambient.index)?;
                    if ambient.use_true_color {
                        w.write_i32(421, ambient.to_true_color())?;
                    }
                }
                if let Some(ref cname) = view.ambient_light_color_name {
                    if !cname.is_empty() {
                        w.write_str(431, cname)?;
                    }
                }
                if let Some(ref sun_h) = view.sun_handle {
                    if !sun_h.is_empty() {
                        w.write_str(361, sun_h)?;
                    }
                }
            }
            Self::write_xdata(&view.table.object, w)?;
        }
        Self::end_table(w)?;

        // UCS
        Self::begin_table(w, DxfObjectCode::UCS_TABLE, "7", doc.ucss.len())?;
        for ucs in doc.ucss.iter() {
            w.write_str(0, DxfObjectCode::UCS)?;
            if let Some(h) = ucs.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&ucs.table.object, &[], w)?;
            w.write_str(330, "7")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::UCS)?;
            w.write_str(2, ucs.name())?;
            w.write_i16(70, ucs.flags)?;
            w.write_f64(10, ucs.origin.x)?;
            w.write_f64(20, ucs.origin.y)?;
            w.write_f64(30, ucs.origin.z)?;
            w.write_f64(11, ucs.x_axis.x)?;
            w.write_f64(21, ucs.x_axis.y)?;
            w.write_f64(31, ucs.x_axis.z)?;
            w.write_f64(12, ucs.y_axis.x)?;
            w.write_f64(22, ucs.y_axis.y)?;
            w.write_f64(32, ucs.y_axis.z)?;
            w.write_i16(79, ucs.orthographic_view_type.map_or(0, |t| t as i16))?;
            w.write_f64(146, ucs.elevation)?;
            if let Some(ref base) = ucs.base_ucs {
                if let Some(h) = doc.ucss.get(base).and_then(|u| u.handle()) {
                    w.write_str(346, h)?;
                } else if !base.is_empty() && base.chars().all(|c| c.is_ascii_hexdigit()) {
                    w.write_str(346, base)?;
                }
            }
            if !ucs.orthographic_origins.is_empty() {
                let mut entries: Vec<(UcsOrthographicType, crate::vector3::Vector3)> = ucs
                    .orthographic_origins
                    .iter()
                    .map(|(&k, &v)| (k, v))
                    .collect();
                entries.sort_by_key(|(k, _)| *k as i16);
                for (ortho_type, pt) in entries {
                    w.write_i16(71, ortho_type as i16)?;
                    w.write_f64(13, pt.x)?;
                    w.write_f64(23, pt.y)?;
                    w.write_f64(33, pt.z)?;
                }
            }
            Self::write_xdata(&ucs.table.object, w)?;
        }
        Self::end_table(w)?;

        // APPID (auto-register any referenced XData app IDs missing from the table)
        let extra_app_ids = Self::collect_missing_app_ids(doc);
        Self::begin_table(
            w,
            DxfObjectCode::APPLICATION_ID_TABLE,
            "9",
            doc.application_registries.len() + extra_app_ids.len(),
        )?;
        for app in doc.application_registries.iter() {
            w.write_str(0, DxfObjectCode::APP_ID)?;
            if let Some(h) = app.handle() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&app.table.object, &[], w)?;
            w.write_str(330, "9")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::APPLICATION_ID)?;
            w.write_str(2, app.name())?;
            w.write_i16(70, 0)?;
            Self::write_xdata(&app.table.object, w)?;
        }
        for app_name in &extra_app_ids {
            let h = Self::next_synth_handle(handle_seed);
            w.write_str(0, DxfObjectCode::APP_ID)?;
            w.write_str(5, &h)?;
            w.write_str(330, "9")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::APPLICATION_ID)?;
            w.write_str(2, app_name)?;
            w.write_i16(70, 0)?;
        }
        Self::end_table(w)?;

        // DIMSTYLE
        Self::begin_table(
            w,
            DxfObjectCode::DIMENSION_STYLE_TABLE,
            "A",
            doc.dimension_styles.len(),
        )?;
        w.write_str(100, SubclassMarker::DIMENSION_STYLE_TABLE)?;
        for ds in doc.dimension_styles.iter() {
            w.write_str(0, DxfObjectCode::DIM_STYLE)?;
            if let Some(h) = ds.handle() { w.write_str(105, h)?; }
            Self::write_object_reactors_and_xdict(&ds.table.object, &[], w)?;
            w.write_str(330, "A")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::DIMENSION_STYLE)?;
            w.write_str(2, ds.name())?;
            w.write_i16(70, 0)?;
            if !ds.dim_prefix.is_empty() || !ds.dim_suffix.is_empty() {
                w.write_str(3, &format!("{}<>{}", ds.dim_prefix, ds.dim_suffix))?;
            }
            if !ds.alternate_units.prefix.is_empty() || !ds.alternate_units.suffix.is_empty() {
                w.write_str(
                    4,
                    &format!("{}[]{}", ds.alternate_units.prefix, ds.alternate_units.suffix),
                )?;
            }
            w.write_f64(40, ds.dim_scale_overall)?;
            w.write_f64(41, ds.arrow_size)?;
            w.write_f64(42, ds.ext_line_offset)?;
            w.write_f64(43, ds.dim_baseline_spacing)?;
            w.write_f64(44, ds.ext_line_extend)?;
            w.write_f64(45, ds.dim_roundoff)?;
            w.write_f64(46, ds.dim_line_extend)?;
            w.write_f64(47, ds.tolerances.upper_limit)?;
            w.write_f64(48, ds.tolerances.lower_limit)?;
            if ver >= DxfVersion::AutoCad2007 {
                w.write_f64(49, ds.ext_line_fixed_length)?;
                if !MathHelper::is_zero(ds.jog_angle) {
                    w.write_f64(50, ds.jog_angle)?;
                }
                match ds.text_fill_color {
                    None => {}
                    Some(c) if c.is_by_layer() => {
                        w.write_i16(69, 1)?;
                    }
                    Some(c) => {
                        w.write_i16(69, 2)?;
                        w.write_i16(70, c.index)?;
                    }
                }
            }
            match ds.tolerances.display_method {
                DimensionStyleTolerancesDisplayMethod::None => {
                    w.write_i16(71, 0)?;
                    w.write_i16(72, 0)?;
                }
                DimensionStyleTolerancesDisplayMethod::Symmetrical
                | DimensionStyleTolerancesDisplayMethod::Deviation => {
                    w.write_i16(71, 1)?;
                    w.write_i16(72, 0)?;
                }
                DimensionStyleTolerancesDisplayMethod::Limits => {
                    w.write_i16(71, 0)?;
                    w.write_i16(72, 1)?;
                }
                DimensionStyleTolerancesDisplayMethod::Basic => {
                    w.write_i16(71, 0)?;
                    w.write_i16(72, 0)?;
                }
            }
            w.write_i16(73, i16::from(ds.text_inside_horizontal))?;
            w.write_i16(74, i16::from(ds.text_outside_horizontal))?;
            w.write_i16(75, i16::from(ds.ext_line1_off))?;
            w.write_i16(76, i16::from(ds.ext_line2_off))?;
            w.write_i16(77, ds.text_vertical_placement as i16)?;
            w.write_i16(
                78,
                Self::encode_dimzin_bits(
                    ds.suppress_zero_feet,
                    ds.suppress_zero_inches,
                    ds.suppress_linear_leading_zeros,
                    ds.suppress_linear_trailing_zeros,
                ),
            )?;
            let dimazin = i16::from(ds.suppress_angular_leading_zeros)
                | (i16::from(ds.suppress_angular_trailing_zeros) << 1);
            w.write_i16(79, dimazin)?;
            if ver >= DxfVersion::AutoCad2007 && ds.arc_length_symbol != 0 {
                w.write_i32(90, i32::from(ds.arc_length_symbol))?;
            }
            w.write_f64(140, ds.text_height)?;
            w.write_f64(141, ds.center_mark_size)?;
            w.write_f64(142, ds.tick_size_value)?;
            w.write_f64(143, ds.alternate_units.multiplier)?;
            w.write_f64(144, ds.dim_scale_linear)?;
            if !MathHelper::is_zero(ds.dim_tvp) {
                w.write_f64(145, ds.dim_tvp)?;
            }
            w.write_f64(146, ds.text_fraction_height_scale)?;
            let dimgap = if ds.tolerances.display_method
                == DimensionStyleTolerancesDisplayMethod::Basic
            {
                -ds.text_offset.abs()
            } else {
                ds.text_offset
            };
            w.write_f64(147, dimgap)?;
            w.write_f64(148, ds.alternate_units.roundoff)?;
            w.write_i16(170, i16::from(ds.alternate_units.enabled))?;
            w.write_i16(171, ds.alternate_units.length_precision)?;
            w.write_i16(172, i16::from(ds.fit_dim_line_force))?;
            let separate_arrows = ds.dim_arrow1 != ds.dim_arrow2;
            w.write_i16(173, i16::from(separate_arrows))?;
            w.write_i16(174, i16::from(ds.fit_text_inside))?;
            w.write_i16(175, i16::from(ds.fit_dim_line_inside))?;
            w.write_i16(176, ds.dim_line_color.index)?;
            w.write_i16(177, ds.ext_line_color.index)?;
            w.write_i16(178, ds.text_color.index)?;
            w.write_i16(179, ds.angular_precision)?;
            if let Some(dim_unit) = ds.dim_unit_legacy {
                w.write_i16(270, dim_unit)?;
            }
            w.write_i16(271, ds.length_precision)?;
            w.write_i16(272, ds.tolerances.precision)?;
            let dimaltu = if ds.alternate_units.stacked_units {
                match ds.alternate_units.length_units {
                    crate::units::LinearUnitType::Architectural => 7,
                    crate::units::LinearUnitType::Fractional => 8,
                    other => other as i16,
                }
            } else {
                ds.alternate_units.length_units as i16
            };
            w.write_i16(273, dimaltu)?;
            w.write_i16(274, ds.tolerances.alternate_precision)?;
            w.write_i16(275, ds.dim_angular_units as i16)?;
            w.write_i16(276, ds.fractional_type as i16)?;
            w.write_i16(277, ds.dim_length_units as i16)?;
            w.write_i16(278, ds.decimal_separator as i16)?;
            w.write_i16(279, ds.fit_text_move as i16)?;
            w.write_i16(280, ds.text_horizontal_placement as i16)?;
            w.write_i16(281, i16::from(ds.dim_line1_off))?;
            w.write_i16(282, i16::from(ds.dim_line2_off))?;
            w.write_i16(283, ds.tolerances.vertical_placement as i16)?;
            w.write_i16(
                284,
                Self::encode_dimzin_bits(
                    ds.tolerances.suppress_zero_feet,
                    ds.tolerances.suppress_zero_inches,
                    ds.tolerances.suppress_linear_leading_zeros,
                    ds.tolerances.suppress_linear_trailing_zeros,
                ),
            )?;
            w.write_i16(
                285,
                Self::encode_dimzin_bits(
                    ds.alternate_units.suppress_zero_feet,
                    ds.alternate_units.suppress_zero_inches,
                    ds.alternate_units.suppress_linear_leading_zeros,
                    ds.alternate_units.suppress_linear_trailing_zeros,
                ),
            )?;
            w.write_i16(
                286,
                Self::encode_dimzin_bits(
                    ds.tolerances.alternate_suppress_zero_feet,
                    ds.tolerances.alternate_suppress_zero_inches,
                    ds.tolerances.alternate_suppress_linear_leading_zeros,
                    ds.tolerances.alternate_suppress_linear_trailing_zeros,
                ),
            )?;
            if let Some(dim_fit) = ds.dim_fit_legacy {
                w.write_i16(287, dim_fit)?;
            }
            w.write_i16(288, i16::from(ds.user_positioned_text_flag))?;
            w.write_i16(289, ds.fit_options as i16)?;
            if ver >= DxfVersion::AutoCad2007 {
                w.write_bool(290, ds.ext_line_fixed)?;
            }
            if ver >= DxfVersion::AutoCad2010 && ds.text_direction == DimensionStyleTextDirection::RightToLeft {
                w.write_bool(294, true)?;
            }
            if let Some(h) = doc.text_styles.get(&ds.text_style).and_then(|s| s.handle()) {
                w.write_str(340, h)?;
            }
            if let Some(ref la) = ds.leader_arrow {
                if let Some(h) = doc
                    .blocks
                    .get(la)
                    .and_then(|b| b.record.object.handle.as_deref())
                {
                    w.write_str(341, h)?;
                }
            }
            if separate_arrows {
                if let Some(ref a1) = ds.dim_arrow1 {
                    if let Some(h) = doc
                        .blocks
                        .get(a1)
                        .and_then(|b| b.record.object.handle.as_deref())
                    {
                        w.write_str(343, h)?;
                    }
                }
                if let Some(ref a2) = ds.dim_arrow2 {
                    if let Some(h) = doc
                        .blocks
                        .get(a2)
                        .and_then(|b| b.record.object.handle.as_deref())
                    {
                        w.write_str(344, h)?;
                    }
                }
            } else if let Some(ref a1) = ds.dim_arrow1 {
                if let Some(h) = doc
                    .blocks
                    .get(a1)
                    .and_then(|b| b.record.object.handle.as_deref())
                {
                    w.write_str(342, h)?;
                }
            }
            if ver >= DxfVersion::AutoCad2007 {
                if let Some(h) = doc
                    .linetypes
                    .get(&ds.dim_line_linetype)
                    .and_then(|l| l.handle())
                {
                    w.write_str(345, h)?;
                }
                if let Some(h) = doc
                    .linetypes
                    .get(&ds.ext_line1_linetype)
                    .and_then(|l| l.handle())
                {
                    w.write_str(346, h)?;
                }
                if let Some(h) = doc
                    .linetypes
                    .get(&ds.ext_line2_linetype)
                    .and_then(|l| l.handle())
                {
                    w.write_str(347, h)?;
                }
            }
            w.write_i16(371, ds.dim_line_lineweight.as_i16())?;
            w.write_i16(372, ds.ext_line_lineweight.as_i16())?;
            Self::write_xdata(&ds.table.object, w)?;
        }
        Self::end_table(w)?;

        // BLOCK_RECORD
        Self::begin_table(w, DxfObjectCode::BLOCK_RECORD_TABLE, "1", doc.blocks.len())?;
        for blk in doc.blocks.iter() {
            w.write_str(0, DxfObjectCode::BLOCK_RECORD)?;
            if let Some(h) = blk.record.object.handle.as_deref() {
                w.write_str(5, h)?;
            }
            Self::write_object_reactors_and_xdict(&blk.record.object, &[], w)?;
            w.write_str(330, "1")?;
            w.write_str(100, SubclassMarker::TABLE_RECORD)?;
            w.write_str(100, SubclassMarker::BLOCK_RECORD)?;
            w.write_str(2, blk.name())?;
            let layout_h = blk.record.layout_handle.as_deref().or_else(|| {
                doc.layouts
                    .iter()
                    .find(|l| l.associated_block_name.eq_ignore_ascii_case(blk.name()))
                    .and_then(|l| l.handle())
            });
            if let Some(lh) = layout_h {
                if !lh.is_empty() {
                    w.write_str(340, lh)?;
                }
            }
            if ver >= DxfVersion::AutoCad2007 {
                w.write_i16(70, blk.record.units as i16)?;
                w.write_i16(280, i16::from(blk.record.allow_exploding))?;
                w.write_i16(281, i16::from(blk.record.scale_uniformly))?;
            }
            if !blk.record.preview_icon.is_empty() {
                for chunk in blk.record.preview_icon.chunks(127) {
                    w.write_bytes(310, chunk)?;
                }
            }
            Self::write_xdata(&blk.record.object, w)?;
        }
        Self::end_table(w)?;

        Self::end_section(w)
    }

    fn next_synth_handle(seed: &mut u64) -> String {
        let h = format!("{:X}", *seed);
        *seed = seed.saturating_add(1);
        h
    }

    fn write_object_reactors_and_xdict(
        obj: &DxfObject,
        extra_reactors: &[String],
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        Self::write_object_reactors_and_xdict_opt(obj, extra_reactors, None, w)
    }

    fn write_object_reactors_and_xdict_opt(
        obj: &DxfObject,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let mut combined: Vec<&str> = Vec::new();
        for r in &obj.persistent_reactors {
            let trimmed = r.trim();
            if !trimmed.is_empty()
                && !combined.iter().any(|e| e.eq_ignore_ascii_case(trimmed))
            {
                combined.push(trimmed);
            }
        }
        for r in extra_reactors {
            let trimmed = r.trim();
            if !trimmed.is_empty()
                && !combined.iter().any(|e| e.eq_ignore_ascii_case(trimmed))
            {
                combined.push(trimmed);
            }
        }
        if !combined.is_empty() {
            w.write_str(102, "{ACAD_REACTORS")?;
            for r in combined {
                w.write_str(330, r)?;
            }
            w.write_str(102, "}")?;
        }
        let xdict = obj
            .extension_dictionary_handle
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| extra_xdict.filter(|s| !s.trim().is_empty()));
        if let Some(xd) = xdict {
            w.write_str(102, "{ACAD_XDICTIONARY")?;
            w.write_str(360, xd.trim())?;
            w.write_str(102, "}")?;
        }
        Ok(())
    }

    fn write_blocks(
        doc: &DxfDocument,
        image_reactor_map: &std::collections::HashMap<String, String>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        Self::begin_section(w, DxfObjectCode::BLOCKS_SECTION)?;
        for blk in doc.blocks.iter() {
            Self::write_block(doc, blk, image_reactor_map, handle_seed, w)?;
        }
        Self::end_section(w)
    }

    fn write_block(
        doc: &DxfDocument,
        blk: &Block,
        image_reactor_map: &std::collections::HashMap<String, String>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let version = doc.drawing_variables.acad_ver;
        let owner = blk.record.object.handle.as_deref().unwrap_or("0");
        w.write_str(0, DxfObjectCode::BEGIN_BLOCK)?;
        if let Some(h) = blk.handle() { w.write_str(5, h)?; }
        Self::write_object_reactors_and_xdict(&blk.table.object, &[], w)?;
        w.write_str(330, owner)?;
        w.write_str(100, SubclassMarker::ENTITY)?;
        w.write_str(8, &blk.layer)?;
        w.write_str(100, SubclassMarker::BLOCK_BEGIN)?;
        w.write_str(2, blk.name())?;
        w.write_i16(70, blk.flags.bits())?;
        w.write_f64(10, blk.origin.x)?;
        w.write_f64(20, blk.origin.y)?;
        w.write_f64(30, blk.origin.z)?;
        w.write_str(3, blk.name())?;
        w.write_str(1, &blk.xref_file)?;
        if !blk.description.is_empty() {
            w.write_str(4, &blk.description)?;
        }
        Self::write_xdata(&blk.table.object, w)?;

        // Per DXF spec, *Model_Space and active *Paper_Space entities live in ENTITIES,
        // while secondary layouts (*Paper_Space0, *Paper_Space1, ...) live in BLOCKS.
        let is_active_space_block = blk.name().eq_ignore_ascii_case(Block::MODEL_SPACE_NAME)
            || blk.name().eq_ignore_ascii_case(Block::PAPER_SPACE_NAME);
        if !is_active_space_block {
            for ent in &blk.entities {
                Self::write_entity(doc, ent, owner, false, image_reactor_map, handle_seed, w)?;
            }
        }

        for ad in blk.attribute_definitions.values() {
            w.write_str(0, DxfObjectCode::ATTRIBUTE_DEFINITION)?;
            if let Some(h) = ad.object.handle.as_deref() { w.write_str(5, h)?; }
            Self::write_object_reactors_and_xdict(&ad.object, &[], w)?;
            w.write_str(330, owner)?;
            w.write_str(100, SubclassMarker::ENTITY)?;
            if ad.is_paper_space {
                w.write_i16(67, 1)?;
            }
            w.write_str(8, &ad.layer)?;
            if !ad.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) {
                w.write_str(6, &ad.linetype)?;
            }
            if !ad.color.is_by_layer() {
                w.write_i16(62, ad.color.index)?;
            }
            if ad.color.use_true_color && version >= DxfVersion::AutoCad2004 {
                w.write_i32(420, ad.color.to_true_color())?;
            }
            if !ad.color_name.is_empty() && version >= DxfVersion::AutoCad2004 {
                w.write_str(430, &ad.color_name)?;
            }
            if !MathHelper::is_one(ad.linetype_scale_value) {
                w.write_f64(48, ad.linetype_scale_value)?;
            }
            if !ad.is_entity_visible {
                w.write_i16(60, 1)?;
            }
            if let Some(ref psh) = ad.plot_style_handle {
                if !psh.is_empty() {
                    w.write_str(390, psh)?;
                }
            }
            if version >= DxfVersion::AutoCad2007 {
                if let Some(ref mh) = ad.material_handle {
                    if !mh.is_empty() {
                        w.write_str(347, mh)?;
                    }
                }
            }
            if ad.lineweight != Lineweight::ByLayer {
                w.write_i16(370, ad.lineweight.as_i16())?;
            }
            if !ad.transparency.is_by_layer() {
                w.write_i32(440, ad.transparency.to_alpha_value())?;
            }
            if ad.shadow_mode_value != EntityShadowMode::CastAndReceive
                && version >= DxfVersion::AutoCad2007
            {
                w.write_i16(284, ad.shadow_mode_value as i16)?;
            }
            if let Some(ref pg) = ad.proxy_graphics_data {
                if !pg.is_empty() {
                    w.write_i32(92, pg.len() as i32)?;
                    for chunk in pg.chunks(127) {
                        w.write_bytes(310, chunk)?;
                    }
                }
            }
            w.write_str(100, SubclassMarker::TEXT)?;
            if !MathHelper::is_zero(ad.thickness) {
                w.write_f64(39, ad.thickness)?;
            }
            let ocs = MathHelper::transform_3d(
                ad.position,
                ad.normal,
                CoordinateSystem::World,
                CoordinateSystem::Object,
            );
            w.write_f64(10, ocs.x)?;
            w.write_f64(20, ocs.y)?;
            w.write_f64(30, ocs.z)?;
            w.write_f64(40, ad.height)?;
            w.write_str(1, &ad.value)?;
            if !MathHelper::is_zero(ad.rotation) { w.write_f64(50, ad.rotation)?; }
            if !MathHelper::is_one(ad.width_factor) { w.write_f64(41, ad.width_factor)?; }
            if !MathHelper::is_zero(ad.oblique_angle) { w.write_f64(51, ad.oblique_angle)?; }
            w.write_str(7, &ad.style)?;
            let gen_flags = (if ad.is_backward { 2 } else { 0 }) | (if ad.is_upside_down { 4 } else { 0 });
            if gen_flags != 0 { w.write_i16(71, gen_flags)?; }
            let (h_al, v_al) = ad.alignment.to_dxf_codes();
            if h_al != 0 { w.write_i16(72, h_al)?; }
            if h_al != 0 || v_al != 0 {
                let align2 = ad
                    .second_alignment_point
                    .unwrap_or(crate::vector2::Vector2::new(ocs.x, ocs.y));
                w.write_f64(11, align2.x)?;
                w.write_f64(21, align2.y)?;
                w.write_f64(31, ocs.z)?;
            }
            Self::write_normal(ad.normal, w)?;
            w.write_str(100, SubclassMarker::ATTRIBUTE_DEFINITION)?;
            w.write_str(3, &ad.prompt)?;
            w.write_str(2, &ad.tag)?;
            w.write_i16(70, ad.flags.bits())?;
            if ad.field_length != 0 {
                w.write_i16(73, ad.field_length)?;
            }
            if v_al != 0 { w.write_i16(74, v_al)?; }
            if version >= DxfVersion::AutoCad2007 {
                if let Some(ref mt) = ad.mtext {
                    w.write_i16(280, i16::from(ad.is_position_locked))?;
                    Self::write_attribute_mtext(doc, mt, version, w)?;
                } else if ad.is_position_locked {
                    w.write_i16(280, 1)?;
                }
            }
            Self::write_xdata(&ad.object, w)?;
        }

        w.write_str(0, DxfObjectCode::END_BLOCK)?;
        if let Some(h) = blk.end.object.handle.as_deref() { w.write_str(5, h)?; }
        Self::write_object_reactors_and_xdict(&blk.end.object, &[], w)?;
        w.write_str(330, owner)?;
        w.write_str(100, SubclassMarker::ENTITY)?;
        w.write_str(8, &blk.end.layer)?;
        w.write_str(100, SubclassMarker::BLOCK_END)?;
        Self::write_xdata(&blk.end.object, w)?;
        Ok(())
    }

    fn write_entities(
        doc: &DxfDocument,
        image_reactor_map: &std::collections::HashMap<String, String>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        Self::begin_section(w, DxfObjectCode::ENTITIES_SECTION)?;
        let ms_owner = doc
            .blocks
            .get(Block::MODEL_SPACE_NAME)
            .and_then(|b| b.record.object.handle.as_deref())
            .unwrap_or("1F");
        for ent in doc.entities.iter() {
            Self::write_entity(doc, ent, ms_owner, false, image_reactor_map, handle_seed, w)?;
        }
        // Active *Paper_Space entities belong in ENTITIES with group 67 = 1.
        if let Some(ps_blk) = doc.blocks.get(Block::PAPER_SPACE_NAME) {
            let ps_owner = ps_blk.record.object.handle.as_deref().unwrap_or("1B");
            for ent in &ps_blk.entities {
                Self::write_entity(doc, ent, ps_owner, true, image_reactor_map, handle_seed, w)?;
            }
        }
        Self::end_section(w)
    }

    fn write_entity_common(
        c: &EntityCommon,
        owner: &str,
        force_paper_space: bool,
        version: DxfVersion,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        if let Some(h) = c.handle() {
            w.write_str(5, h)?;
        }
        Self::write_object_reactors_and_xdict(&c.object, &c.reactors, w)?;
        w.write_str(330, owner)?;
        w.write_str(100, SubclassMarker::ENTITY)?;
        if c.is_paper_space || force_paper_space {
            w.write_i16(67, 1)?;
        }
        w.write_str(8, &c.layer)?;
        if !c.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) {
            w.write_str(6, &c.linetype)?;
        }
        if !c.color.is_by_layer() {
            w.write_i16(62, c.color.index)?;
        }
        if c.color.use_true_color && version >= DxfVersion::AutoCad2004 {
            w.write_i32(420, c.color.to_true_color())?;
        }
        if !c.color_name.is_empty() && version >= DxfVersion::AutoCad2004 {
            w.write_str(430, &c.color_name)?;
        }
        if !MathHelper::is_one(c.linetype_scale) {
            w.write_f64(48, c.linetype_scale)?;
        }
        if !c.is_visible {
            w.write_i16(60, 1)?;
        }
        if let Some(ref ps) = c.plot_style_handle {
            if !ps.is_empty() {
                w.write_str(390, ps)?;
            }
        }
        if let Some(ref mat) = c.material_handle {
            if !mat.is_empty() && version >= DxfVersion::AutoCad2007 {
                w.write_str(347, mat)?;
            }
        }
        if c.lineweight != Lineweight::ByLayer {
            w.write_i16(370, c.lineweight.as_i16())?;
        }
        if !c.transparency.is_by_layer() {
            w.write_i32(440, c.transparency.to_alpha_value())?;
        }
        if c.shadow_mode != EntityShadowMode::CastAndReceive && version >= DxfVersion::AutoCad2007 {
            w.write_i16(284, c.shadow_mode as i16)?;
        }
        if let Some(ref pg) = c.proxy_graphics {
            if !pg.is_empty() {
                w.write_i32(92, pg.len() as i32)?;
                for chunk in pg.chunks(127) {
                    w.write_bytes(310, chunk)?;
                }
            }
        }
        Ok(())
    }

    fn write_normal(normal: crate::vector3::Vector3, w: &mut dyn ICodeValueWriter) -> Result<()> {
        if normal != crate::vector3::Vector3::UNIT_Z {
            w.write_f64(210, normal.x)?;
            w.write_f64(220, normal.y)?;
            w.write_f64(230, normal.z)?;
        }
        Ok(())
    }

    fn write_xdata_records(
        records: &[crate::x_data_record::XDataRecord],
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        for rec in records {
            let code = rec.code.as_i16();
            match &rec.value {
                XDataValue::String(s) => w.write_str(code, s)?,
                XDataValue::Binary(b) => {
                    if b.is_empty() {
                        w.write_bytes(code, &[])?;
                    } else {
                        for chunk in b.chunks(127) {
                            w.write_bytes(code, chunk)?;
                        }
                    }
                }
                XDataValue::Real(v) => w.write_f64(code, *v)?,
                XDataValue::Int16(v) => w.write_i16(code, *v)?,
                XDataValue::Int32(v) => w.write_i32(code, *v)?,
            }
        }
        Ok(())
    }

    fn write_xdata(obj: &DxfObject, w: &mut dyn ICodeValueWriter) -> Result<()> {
        for xd in obj.x_data.values() {
            w.write_str(XDataCode::AppReg.as_i16(), &xd.application_registry)?;
            Self::write_xdata_records(&xd.x_data_record, w)?;
        }
        Ok(())
    }

    fn write_xdata_excluding(
        obj: &DxfObject,
        exclude_apps: &[&str],
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        for xd in obj.x_data.values() {
            if exclude_apps
                .iter()
                .any(|app| xd.application_registry.eq_ignore_ascii_case(app))
            {
                continue;
            }
            w.write_str(XDataCode::AppReg.as_i16(), &xd.application_registry)?;
            Self::write_xdata_records(&xd.x_data_record, w)?;
        }
        Ok(())
    }

    fn strip_dstyle_records(
        records: &[crate::x_data_record::XDataRecord],
    ) -> Vec<crate::x_data_record::XDataRecord> {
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

    fn strip_text_style_ttf_records(
        records: &[crate::x_data_record::XDataRecord],
    ) -> Vec<crate::x_data_record::XDataRecord> {
        let mut out = Vec::with_capacity(records.len());
        let mut i = 0;
        let mut stripped = false;
        while i < records.len() {
            if !stripped
                && i + 1 < records.len()
                && records[i].code == XDataCode::String
                && matches!(&records[i].value, XDataValue::String(_))
                && records[i + 1].code == XDataCode::Int32
                && matches!(&records[i + 1].value, XDataValue::Int32(_))
            {
                stripped = true;
                i += 2;
                continue;
            }
            out.push(records[i].clone());
            i += 1;
        }
        out
    }

    fn write_attribute_mtext(
        doc: &DxfDocument,
        mt: &AttributeMText,
        version: DxfVersion,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        // R2007+ multiline attribute trailer header followed by embedded AcDbMText
        w.write_i16(280, 0)?;
        w.write_i16(70, 0)?;
        w.write_i16(71, 4)?;
        w.write_i16(72, 0)?;
        w.write_str(101, "Embedded Object")?;
        w.write_str(100, SubclassMarker::MTEXT)?;
        w.write_f64(10, mt.position.x)?;
        w.write_f64(20, mt.position.y)?;
        w.write_f64(30, mt.position.z)?;
        w.write_f64(40, mt.height)?;
        w.write_f64(41, mt.rectangle_width)?;
        w.write_i16(71, mt.attachment_point as i16)?;
        w.write_i16(72, mt.drawing_direction as i16)?;
        let encoded_mtext: std::borrow::Cow<'_, str> =
            if mt.value.contains('\t') || mt.value.contains('\r') || mt.value.contains('\n') {
                std::borrow::Cow::Owned(
                    mt.value
                        .replace("\r\n", "\\P")
                        .replace(['\r', '\n'], "\\P")
                        .replace('\t', "^I"),
                )
            } else {
                std::borrow::Cow::Borrowed(&mt.value)
            };
        let use_utf8 = version.uses_utf8();
        let cp = &doc.drawing_variables.dwg_code_page;
        let char_encoded_len = |ch: char| -> usize {
            if use_utf8 || ch.is_ascii() {
                ch.len_utf8()
            } else {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                crate::io::dxf_encoding::encode_with_code_page(s, cp, false).len()
            }
        };
        let total_encoded_bytes: usize = if use_utf8 {
            encoded_mtext.len()
        } else {
            encoded_mtext.chars().map(char_encoded_len).sum()
        };
        if total_encoded_bytes <= 250 && encoded_mtext.chars().count() <= 250 {
            w.write_str(1, &encoded_mtext)?;
        } else {
            let mut rest = encoded_mtext.as_ref();
            while !rest.is_empty() {
                let mut cut = 0usize;
                let mut enc_bytes = 0usize;
                for (chars_in_chunk, (byte_idx, ch)) in rest.char_indices().enumerate() {
                    let ch_bytes = char_encoded_len(ch);
                    if (enc_bytes + ch_bytes > 250 || chars_in_chunk >= 250) && cut > 0 {
                        break;
                    }
                    enc_bytes += ch_bytes;
                    cut = byte_idx + ch.len_utf8();
                }
                if cut == 0 {
                    cut = rest.chars().next().map_or(0, char::len_utf8);
                }
                let (chunk, tail) = rest.split_at(cut);
                if tail.is_empty() {
                    w.write_str(1, chunk)?;
                    break;
                }
                w.write_str(3, chunk)?;
                rest = tail;
            }
        }
        w.write_str(7, &mt.style)?;
        Self::write_normal(mt.normal, w)?;
        let rad = mt.rotation * MathHelper::DEG_TO_RAD;
        let dir = MathHelper::transform_3d(
            crate::vector3::Vector3::new(rad.cos(), rad.sin(), 0.0),
            mt.normal,
            CoordinateSystem::Object,
            CoordinateSystem::World,
        );
        w.write_f64(11, dir.x)?;
        w.write_f64(21, dir.y)?;
        w.write_f64(31, dir.z)?;
        w.write_i16(73, mt.line_spacing_style as i16)?;
        w.write_f64(44, mt.line_spacing_factor)?;
        if let Some(ref bg) = mt.background_fill {
            w.write_i32(90, bg.flags.bits())?;
            if let Some(c) = bg.color {
                w.write_i16(63, c.index)?;
                if c.use_true_color {
                    w.write_i32(421, c.to_true_color())?;
                }
            }
            if let Some(ref cname) = bg.color_name {
                if !cname.is_empty() {
                    w.write_str(431, cname)?;
                }
            }
            w.write_f64(45, bg.scale_factor)?;
            if let Some(t) = bg.transparency {
                if t.value() > 0 {
                    w.write_i32(441, t.to_alpha_value())?;
                }
            }
        }
        Ok(())
    }

    fn write_entity(
        doc: &DxfDocument,
        ent: &EntityObject,
        owner: &str,
        force_paper_space: bool,
        image_reactor_map: &std::collections::HashMap<String, String>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let version = doc.drawing_variables.acad_ver;
        match ent {
            EntityObject::Point(p) => {
                w.write_str(0, DxfObjectCode::POINT)?;
                Self::write_entity_common(&p.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::POINT)?;
                w.write_f64(10, p.position.x)?;
                w.write_f64(20, p.position.y)?;
                w.write_f64(30, p.position.z)?;
                if !MathHelper::is_zero(p.thickness) { w.write_f64(39, p.thickness)?; }
                Self::write_normal(p.common.normal, w)?;
                if !MathHelper::is_zero(p.rotation) { w.write_f64(50, p.rotation)?; }
                Self::write_xdata(&p.common.object, w)?;
            }
            EntityObject::Line(l) => {
                w.write_str(0, DxfObjectCode::LINE)?;
                Self::write_entity_common(&l.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::LINE)?;
                w.write_f64(10, l.start_point.x)?;
                w.write_f64(20, l.start_point.y)?;
                w.write_f64(30, l.start_point.z)?;
                w.write_f64(11, l.end_point.x)?;
                w.write_f64(21, l.end_point.y)?;
                w.write_f64(31, l.end_point.z)?;
                if !MathHelper::is_zero(l.thickness) { w.write_f64(39, l.thickness)?; }
                Self::write_normal(l.common.normal, w)?;
                Self::write_xdata(&l.common.object, w)?;
            }
            EntityObject::Ray(r) => {
                w.write_str(0, DxfObjectCode::RAY)?;
                Self::write_entity_common(&r.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::RAY)?;
                w.write_f64(10, r.origin.x)?;
                w.write_f64(20, r.origin.y)?;
                w.write_f64(30, r.origin.z)?;
                w.write_f64(11, r.direction.x)?;
                w.write_f64(21, r.direction.y)?;
                w.write_f64(31, r.direction.z)?;
                Self::write_xdata(&r.common.object, w)?;
            }
            EntityObject::XLine(x) => {
                w.write_str(0, DxfObjectCode::XLINE)?;
                Self::write_entity_common(&x.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::XLINE)?;
                w.write_f64(10, x.origin.x)?;
                w.write_f64(20, x.origin.y)?;
                w.write_f64(30, x.origin.z)?;
                w.write_f64(11, x.direction.x)?;
                w.write_f64(21, x.direction.y)?;
                w.write_f64(31, x.direction.z)?;
                Self::write_xdata(&x.common.object, w)?;
            }
            EntityObject::Circle(c) => {
                w.write_str(0, DxfObjectCode::CIRCLE)?;
                Self::write_entity_common(&c.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::CIRCLE)?;
                let ocs = MathHelper::transform_3d(
                    c.center,
                    c.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, ocs.z)?;
                w.write_f64(40, c.radius)?;
                if !MathHelper::is_zero(c.thickness) { w.write_f64(39, c.thickness)?; }
                Self::write_normal(c.common.normal, w)?;
                Self::write_xdata(&c.common.object, w)?;
            }
            EntityObject::Arc(a) => {
                w.write_str(0, DxfObjectCode::ARC)?;
                Self::write_entity_common(&a.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::CIRCLE)?;
                let ocs = MathHelper::transform_3d(
                    a.center,
                    a.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, ocs.z)?;
                w.write_f64(40, a.radius)?;
                if !MathHelper::is_zero(a.thickness) { w.write_f64(39, a.thickness)?; }
                w.write_str(100, SubclassMarker::ARC)?;
                w.write_f64(50, a.start_angle)?;
                w.write_f64(51, a.end_angle)?;
                Self::write_normal(a.common.normal, w)?;
                Self::write_xdata(&a.common.object, w)?;
            }
            EntityObject::Ellipse(e) => {
                w.write_str(0, DxfObjectCode::ELLIPSE)?;
                Self::write_entity_common(&e.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::ELLIPSE)?;
                w.write_f64(10, e.center.x)?;
                w.write_f64(20, e.center.y)?;
                w.write_f64(30, e.center.z)?;
                let maj = e.major_axis_endpoint_wcs();
                w.write_f64(11, maj.x)?;
                w.write_f64(21, maj.y)?;
                w.write_f64(31, maj.z)?;
                Self::write_normal(e.common.normal, w)?;
                w.write_f64(40, e.minor_to_major_ratio())?;
                if e.is_full_ellipse() {
                    w.write_f64(41, 0.0)?;
                    w.write_f64(42, MathHelper::TWO_PI)?;
                } else {
                    // Convert polar degrees to DXF eccentric (parametric) radians.
                    let a = 0.5 * e.major_axis;
                    let b = 0.5 * e.minor_axis;
                    let s_rad = e.start_angle * MathHelper::DEG_TO_RAD;
                    let e_rad = e.end_angle * MathHelper::DEG_TO_RAD;
                    let start_param =
                        (a * s_rad.sin()).atan2(b * s_rad.cos()).rem_euclid(MathHelper::TWO_PI);
                    let mut end_param =
                        (a * e_rad.sin()).atan2(b * e_rad.cos()).rem_euclid(MathHelper::TWO_PI);
                    if end_param <= start_param + f64::EPSILON {
                        end_param += MathHelper::TWO_PI;
                    }
                    w.write_f64(41, start_param)?;
                    w.write_f64(42, end_param)?;
                }
                Self::write_xdata(&e.common.object, w)?;
            }
            EntityObject::Solid(s) => {
                w.write_str(0, DxfObjectCode::SOLID)?;
                Self::write_entity_common(&s.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::SOLID)?;
                w.write_f64(10, s.first_vertex.x)?;
                w.write_f64(20, s.first_vertex.y)?;
                w.write_f64(30, s.elevation)?;
                w.write_f64(11, s.second_vertex.x)?;
                w.write_f64(21, s.second_vertex.y)?;
                w.write_f64(31, s.elevation)?;
                w.write_f64(12, s.third_vertex.x)?;
                w.write_f64(22, s.third_vertex.y)?;
                w.write_f64(32, s.elevation)?;
                w.write_f64(13, s.fourth_vertex.x)?;
                w.write_f64(23, s.fourth_vertex.y)?;
                w.write_f64(33, s.elevation)?;
                if !MathHelper::is_zero(s.thickness) { w.write_f64(39, s.thickness)?; }
                Self::write_normal(s.common.normal, w)?;
                Self::write_xdata(&s.common.object, w)?;
            }
            EntityObject::Trace(t) => {
                w.write_str(0, DxfObjectCode::TRACE)?;
                Self::write_entity_common(&t.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::TRACE)?;
                w.write_f64(10, t.first_vertex.x)?;
                w.write_f64(20, t.first_vertex.y)?;
                w.write_f64(30, t.elevation)?;
                w.write_f64(11, t.second_vertex.x)?;
                w.write_f64(21, t.second_vertex.y)?;
                w.write_f64(31, t.elevation)?;
                w.write_f64(12, t.third_vertex.x)?;
                w.write_f64(22, t.third_vertex.y)?;
                w.write_f64(32, t.elevation)?;
                w.write_f64(13, t.fourth_vertex.x)?;
                w.write_f64(23, t.fourth_vertex.y)?;
                w.write_f64(33, t.elevation)?;
                if !MathHelper::is_zero(t.thickness) { w.write_f64(39, t.thickness)?; }
                Self::write_normal(t.common.normal, w)?;
                Self::write_xdata(&t.common.object, w)?;
            }
            EntityObject::Face3D(f) => {
                w.write_str(0, DxfObjectCode::FACE_3D)?;
                Self::write_entity_common(&f.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::FACE_3D)?;
                w.write_f64(10, f.first_vertex.x)?;
                w.write_f64(20, f.first_vertex.y)?;
                w.write_f64(30, f.first_vertex.z)?;
                w.write_f64(11, f.second_vertex.x)?;
                w.write_f64(21, f.second_vertex.y)?;
                w.write_f64(31, f.second_vertex.z)?;
                w.write_f64(12, f.third_vertex.x)?;
                w.write_f64(22, f.third_vertex.y)?;
                w.write_f64(32, f.third_vertex.z)?;
                w.write_f64(13, f.fourth_vertex.x)?;
                w.write_f64(23, f.fourth_vertex.y)?;
                w.write_f64(33, f.fourth_vertex.z)?;
                w.write_i16(70, f.edge_flags.bits())?;
                Self::write_xdata(&f.common.object, w)?;
            }
            EntityObject::Text(t) => {
                w.write_str(0, DxfObjectCode::TEXT)?;
                Self::write_entity_common(&t.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::TEXT)?;
                if !MathHelper::is_zero(t.thickness) {
                    w.write_f64(39, t.thickness)?;
                }
                let ocs = MathHelper::transform_3d(
                    t.position,
                    t.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, ocs.z)?;
                w.write_f64(40, t.height)?;
                w.write_str(1, &t.value)?;
                if !MathHelper::is_zero(t.rotation) { w.write_f64(50, t.rotation)?; }
                if !MathHelper::is_one(t.width_factor) { w.write_f64(41, t.width_factor)?; }
                if !MathHelper::is_zero(t.oblique_angle) { w.write_f64(51, t.oblique_angle)?; }
                w.write_str(7, &t.style)?;
                let gen = (if t.is_backward { 2 } else { 0 }) | (if t.is_upside_down { 4 } else { 0 });
                if gen != 0 { w.write_i16(71, gen)?; }
                let (h_align, v_align) = t.alignment.to_dxf_codes();
                if h_align != 0 { w.write_i16(72, h_align)?; }
                if t.alignment != TextAlignment::BaselineLeft {
                    let align2 = t
                        .second_alignment_point
                        .unwrap_or(crate::vector2::Vector2::new(ocs.x, ocs.y));
                    w.write_f64(11, align2.x)?;
                    w.write_f64(21, align2.y)?;
                    w.write_f64(31, ocs.z)?;
                }
                Self::write_normal(t.common.normal, w)?;
                w.write_str(100, SubclassMarker::TEXT)?;
                if v_align != 0 { w.write_i16(73, v_align)?; }
                Self::write_xdata(&t.common.object, w)?;
            }
            EntityObject::MText(mt) => {
                w.write_str(0, DxfObjectCode::MTEXT)?;
                Self::write_entity_common(&mt.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MTEXT)?;
                w.write_f64(10, mt.position.x)?;
                w.write_f64(20, mt.position.y)?;
                w.write_f64(30, mt.position.z)?;
                w.write_f64(40, mt.height)?;
                w.write_f64(41, mt.rectangle_width)?;
                w.write_i16(71, mt.attachment_point as i16)?;
                w.write_i16(72, mt.drawing_direction as i16)?;
                // Encode tabs and raw newlines for DXF MText, then split into code 3 chunks +
                // final code 1 respecting the encoded byte budget (<= 250) and 250-char budget.
                let encoded_mtext: std::borrow::Cow<'_, str> =
                    if mt.value.contains('\t') || mt.value.contains('\r') || mt.value.contains('\n') {
                        std::borrow::Cow::Owned(
                            mt.value
                                .replace("\r\n", "\\P")
                                .replace(['\r', '\n'], "\\P")
                                .replace('\t', "^I"),
                        )
                    } else {
                        std::borrow::Cow::Borrowed(&mt.value)
                    };
                let use_utf8 = version.uses_utf8();
                let cp = &doc.drawing_variables.dwg_code_page;
                let char_encoded_len = |ch: char| -> usize {
                    if use_utf8 || ch.is_ascii() {
                        ch.len_utf8()
                    } else {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        crate::io::dxf_encoding::encode_with_code_page(s, cp, false).len()
                    }
                };
                let total_encoded_bytes: usize = if use_utf8 {
                    encoded_mtext.len()
                } else {
                    encoded_mtext.chars().map(char_encoded_len).sum()
                };
                if total_encoded_bytes <= 250 && encoded_mtext.chars().count() <= 250 {
                    w.write_str(1, &encoded_mtext)?;
                } else {
                    let mut rest = encoded_mtext.as_ref();
                    while !rest.is_empty() {
                        let mut cut = 0usize;
                        let mut enc_bytes = 0usize;
                        for (chars_in_chunk, (byte_idx, ch)) in rest.char_indices().enumerate() {
                            let ch_bytes = char_encoded_len(ch);
                            if (enc_bytes + ch_bytes > 250 || chars_in_chunk >= 250) && cut > 0 {
                                break;
                            }
                            enc_bytes += ch_bytes;
                            cut = byte_idx + ch.len_utf8();
                        }
                        if cut == 0 {
                            cut = rest.chars().next().map_or(0, char::len_utf8);
                        }
                        let (chunk, tail) = rest.split_at(cut);
                        if tail.is_empty() {
                            w.write_str(1, chunk)?;
                            break;
                        }
                        w.write_str(3, chunk)?;
                        rest = tail;
                    }
                }
                w.write_str(7, &mt.style)?;
                Self::write_normal(mt.common.normal, w)?;
                let rad = mt.rotation * MathHelper::DEG_TO_RAD;
                let dir = MathHelper::transform_3d(
                    crate::vector3::Vector3::new(rad.cos(), rad.sin(), 0.0),
                    mt.common.normal,
                    CoordinateSystem::Object,
                    CoordinateSystem::World,
                );
                w.write_f64(11, dir.x)?;
                w.write_f64(21, dir.y)?;
                w.write_f64(31, dir.z)?;
                w.write_i16(73, mt.line_spacing_style as i16)?;
                w.write_f64(44, mt.line_spacing_factor)?;
                if version >= DxfVersion::AutoCad2004 {
                    if let Some(ref bg) = mt.background_fill {
                        w.write_i32(90, bg.flags.bits())?;
                        if let Some(c) = bg.color {
                            w.write_i16(63, c.index)?;
                            if c.use_true_color {
                                w.write_i32(421, c.to_true_color())?;
                            }
                        }
                        if let Some(ref cname) = bg.color_name {
                            if !cname.is_empty() {
                                w.write_str(431, cname)?;
                            }
                        }
                        w.write_f64(45, bg.scale_factor)?;
                        if let Some(t) = bg.transparency {
                            if t.value() > 0 {
                                w.write_i32(441, t.to_alpha_value())?;
                            }
                        }
                    }
                }
                if let Some(ref cols) = mt.columns {
                    if let Ok(col_tags) = DxfMTextColumns::write_column_tags(
                        cols,
                        mt.position,
                        dir,
                        mt.rectangle_width,
                        version,
                    ) {
                        for tag in &col_tags {
                            match &tag.value {
                                CodeValue::String(s) => w.write_str(tag.code, s)?,
                                CodeValue::Double(d) => w.write_f64(tag.code, *d)?,
                                CodeValue::Int16(v) => w.write_i16(tag.code, *v)?,
                                CodeValue::Int32(v) => w.write_i32(tag.code, *v)?,
                                CodeValue::Int64(v) => w.write_i64(tag.code, *v)?,
                                CodeValue::Bool(b) => w.write_bool(tag.code, *b)?,
                                _ => {}
                            }
                        }
                    }
                    let legacy_xd = DxfMTextColumns::write_legacy_xdata(Some(cols), None, version);
                    if !legacy_xd.is_empty() {
                        let mut obj_clone = mt.common.object.clone();
                        let entry = obj_clone
                            .x_data
                            .entry("ACAD".to_string())
                            .or_insert_with(|| crate::x_data::XData::new("ACAD"));
                        entry.x_data_record.extend(legacy_xd);
                        Self::write_xdata(&obj_clone, w)?;
                    } else {
                        Self::write_xdata(&mt.common.object, w)?;
                    }
                } else {
                    if mt.defined_height > 0.0 && version >= DxfVersion::AutoCad2007 {
                        w.write_f64(46, mt.defined_height)?;
                    }
                    Self::write_xdata(&mt.common.object, w)?;
                }
            }
            EntityObject::Polyline2D(pl) => {
                if pl.uses_heavyweight_format() {
                    w.write_str(0, DxfObjectCode::POLYLINE)?;
                    Self::write_entity_common(&pl.common, owner, force_paper_space, version, w)?;
                    w.write_str(100, SubclassMarker::POLYLINE_2D)?;
                    w.write_i16(66, 1)?;
                    w.write_f64(10, 0.0)?;
                    w.write_f64(20, 0.0)?;
                    w.write_f64(30, pl.elevation)?;
                    if !MathHelper::is_zero(pl.thickness) {
                        w.write_f64(39, pl.thickness)?;
                    }
                    if !MathHelper::is_zero(pl.legacy_default_start_width) {
                        w.write_f64(40, pl.legacy_default_start_width)?;
                    }
                    if !MathHelper::is_zero(pl.legacy_default_end_width) {
                        w.write_f64(41, pl.legacy_default_end_width)?;
                    }
                    let mut flags = PolylineTypeFlags::OPEN_POLYLINE;
                    if pl.is_closed {
                        flags |= PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M;
                    }
                    if pl.is_curve_fit {
                        flags |= PolylineTypeFlags::CURVE_FIT;
                    }
                    if pl.is_spline_fit || pl.smooth_type != PolylineSmoothType::NoSmooth {
                        flags |= PolylineTypeFlags::SPLINE_FIT;
                    }
                    if pl.linetype_generation {
                        flags |= PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN;
                    }
                    w.write_i16(70, flags.bits())?;
                    if pl.smooth_type != PolylineSmoothType::NoSmooth {
                        w.write_i16(75, pl.smooth_type as i16)?;
                    }
                    Self::write_normal(pl.common.normal, w)?;
                    Self::write_xdata(&pl.common.object, w)?;
                    let parent = pl.common.handle().unwrap_or(owner);
                    let in_paper_space = pl.common.is_paper_space || force_paper_space;
                    for v in &pl.spline_control_vertexes {
                        let vh = Self::next_synth_handle(handle_seed);
                        w.write_str(0, DxfObjectCode::VERTEX)?;
                        w.write_str(5, &vh)?;
                        w.write_str(330, parent)?;
                        w.write_str(100, SubclassMarker::ENTITY)?;
                        if in_paper_space {
                            w.write_i16(67, 1)?;
                        }
                        w.write_str(8, &pl.common.layer)?;
                        w.write_str(100, SubclassMarker::VERTEX)?;
                        w.write_str(100, SubclassMarker::POLYLINE_2D_VERTEX)?;
                        w.write_f64(10, v.position.x)?;
                        w.write_f64(20, v.position.y)?;
                        w.write_f64(30, pl.elevation)?;
                        if !MathHelper::is_zero(v.start_width) {
                            w.write_f64(40, v.start_width)?;
                        }
                        if !MathHelper::is_zero(v.end_width) {
                            w.write_f64(41, v.end_width)?;
                        }
                        if !MathHelper::is_zero(v.bulge) {
                            w.write_f64(42, v.bulge)?;
                        }
                        w.write_i16(70, VertexTypeFlags::SPLINE_CONTROL_FRAME.bits())?;
                        if v.identifier != 0 && version >= DxfVersion::AutoCad2010 {
                            w.write_i32(91, v.identifier)?;
                        }
                    }
                    for (idx, v) in pl.vertexes.iter().enumerate() {
                        let vh = Self::next_synth_handle(handle_seed);
                        w.write_str(0, DxfObjectCode::VERTEX)?;
                        w.write_str(5, &vh)?;
                        w.write_str(330, parent)?;
                        w.write_str(100, SubclassMarker::ENTITY)?;
                        if in_paper_space {
                            w.write_i16(67, 1)?;
                        }
                        w.write_str(8, &pl.common.layer)?;
                        w.write_str(100, SubclassMarker::VERTEX)?;
                        w.write_str(100, SubclassMarker::POLYLINE_2D_VERTEX)?;
                        w.write_f64(10, v.position.x)?;
                        w.write_f64(20, v.position.y)?;
                        w.write_f64(30, pl.elevation)?;
                        if !MathHelper::is_zero(v.start_width) {
                            w.write_f64(40, v.start_width)?;
                        }
                        if !MathHelper::is_zero(v.end_width) {
                            w.write_f64(41, v.end_width)?;
                        }
                        if !MathHelper::is_zero(v.bulge) {
                            w.write_f64(42, v.bulge)?;
                        }
                        let tangent = pl.vertex_tangents.get(idx).copied().flatten();
                        let mut vf = pl.vertex_flags.get(idx).copied().unwrap_or(0);
                        if tangent.is_some() {
                            vf |= VertexTypeFlags::CURVE_FIT_TANGENT_DEFINED.bits();
                        }
                        if vf != 0 {
                            w.write_i16(70, vf)?;
                        }
                        if let Some(tan) = tangent {
                            w.write_f64(50, tan)?;
                        }
                        if v.identifier != 0 && version >= DxfVersion::AutoCad2010 {
                            w.write_i32(91, v.identifier)?;
                        }
                    }
                    let seq_h = pl
                        .end_sequence_handle
                        .as_deref()
                        .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_string)
                        .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                    w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                    w.write_str(5, &seq_h)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pl.common.layer)?;
                } else {
                    w.write_str(0, DxfObjectCode::LW_POLYLINE)?;
                    Self::write_entity_common(&pl.common, owner, force_paper_space, version, w)?;
                    w.write_str(100, SubclassMarker::POLYLINE)?;
                    w.write_i32(90, pl.vertexes.len() as i32)?;
                    let flags = (if pl.is_closed { 1 } else { 0 })
                        | (if pl.linetype_generation { 128 } else { 0 });
                    w.write_i16(70, flags)?;
                    if !MathHelper::is_zero(pl.elevation) { w.write_f64(38, pl.elevation)?; }
                    if !MathHelper::is_zero(pl.thickness) { w.write_f64(39, pl.thickness)?; }
                    for v in &pl.vertexes {
                        w.write_f64(10, v.position.x)?;
                        w.write_f64(20, v.position.y)?;
                        if v.identifier != 0 && version >= DxfVersion::AutoCad2010 {
                            w.write_i32(91, v.identifier)?;
                        }
                        if !MathHelper::is_zero(v.start_width) { w.write_f64(40, v.start_width)?; }
                        if !MathHelper::is_zero(v.end_width) { w.write_f64(41, v.end_width)?; }
                        if !MathHelper::is_zero(v.bulge) { w.write_f64(42, v.bulge)?; }
                    }
                    Self::write_normal(pl.common.normal, w)?;
                    Self::write_xdata(&pl.common.object, w)?;
                }
            }
            EntityObject::Polyline3D(pl) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_entity_common(&pl.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::POLYLINE_3D)?;
                w.write_i16(66, 1)?;
                w.write_f64(10, 0.0)?;
                w.write_f64(20, 0.0)?;
                w.write_f64(30, 0.0)?;
                let has_spline = pl.is_spline_fit
                    || pl.smooth_type != PolylineSmoothType::NoSmooth
                    || !pl.spline_fit_vertexes.is_empty();
                let mut flags = PolylineTypeFlags::POLYLINE_3D;
                if pl.is_closed {
                    flags |= PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M;
                }
                if has_spline {
                    flags |= PolylineTypeFlags::SPLINE_FIT;
                }
                if pl.linetype_generation {
                    flags |= PolylineTypeFlags::CONTINUOUS_LINETYPE_PATTERN;
                }
                w.write_i16(70, flags.bits())?;
                w.write_i16(75, pl.smooth_type as i16)?;
                Self::write_xdata(&pl.common.object, w)?;
                let parent = pl.common.handle().unwrap_or(owner);
                let in_paper_space = pl.common.is_paper_space || force_paper_space;
                let primary_vflag = if has_spline {
                    (VertexTypeFlags::POLYLINE_3D_VERTEX | VertexTypeFlags::SPLINE_CONTROL_FRAME)
                        .bits()
                } else {
                    VertexTypeFlags::POLYLINE_3D_VERTEX.bits()
                };
                for v in &pl.vertexes {
                    let vh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &vh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pl.common.layer)?;
                    w.write_str(100, SubclassMarker::VERTEX)?;
                    w.write_str(100, SubclassMarker::POLYLINE_3D_VERTEX)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, primary_vflag)?;
                }
                for v in &pl.spline_fit_vertexes {
                    let vh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &vh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pl.common.layer)?;
                    w.write_str(100, SubclassMarker::VERTEX)?;
                    w.write_str(100, SubclassMarker::POLYLINE_3D_VERTEX)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(
                        70,
                        (VertexTypeFlags::POLYLINE_3D_VERTEX
                            | VertexTypeFlags::SPLINE_VERTEX_CREATED)
                            .bits(),
                    )?;
                }
                let seq_h = pl
                    .end_sequence_handle
                    .as_deref()
                    .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_string)
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(5, &seq_h)?;
                w.write_str(330, parent)?;
                w.write_str(100, SubclassMarker::ENTITY)?;
                if in_paper_space {
                    w.write_i16(67, 1)?;
                }
                w.write_str(8, &pl.common.layer)?;
            }
            EntityObject::Spline(s) => {
                w.write_str(0, DxfObjectCode::SPLINE)?;
                Self::write_entity_common(&s.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::SPLINE)?;
                let is_planar =
                    s.has_planar_normal || s.flags.contains(SplineTypeFlags::PLANAR);
                if is_planar {
                    w.write_f64(210, s.common.normal.x)?;
                    w.write_f64(220, s.common.normal.y)?;
                    w.write_f64(230, s.common.normal.z)?;
                }
                let has_non_unit_weight = s.weights.iter().any(|&wt| (wt - 1.0).abs() > 1e-12);
                let is_rational =
                    has_non_unit_weight || s.flags.contains(SplineTypeFlags::RATIONAL);
                let mut out_flags = s.flags;
                if is_planar {
                    out_flags |= SplineTypeFlags::PLANAR;
                } else {
                    out_flags.remove(SplineTypeFlags::PLANAR);
                }
                if is_rational {
                    out_flags |= SplineTypeFlags::RATIONAL;
                } else {
                    out_flags.remove(SplineTypeFlags::RATIONAL);
                }
                if s.creation_method == SplineCreationMethod::FitPoints
                    || (!s.fit_points.is_empty() && s.control_points.is_empty())
                {
                    out_flags |= SplineTypeFlags::FIT_POINT_CREATION_METHOD;
                    out_flags.remove(
                        SplineTypeFlags::FIT_CHORD
                            | SplineTypeFlags::FIT_SQRT_CHORD
                            | SplineTypeFlags::FIT_UNIFORM
                            | SplineTypeFlags::FIT_CUSTOM,
                    );
                    out_flags |= match s.knot_parameterization {
                        SplineKnotParameterization::FitChord => SplineTypeFlags::FIT_CHORD,
                        SplineKnotParameterization::FitSqrtChord => SplineTypeFlags::FIT_SQRT_CHORD,
                        SplineKnotParameterization::FitUniform => SplineTypeFlags::FIT_UNIFORM,
                        SplineKnotParameterization::FitCustom => SplineTypeFlags::FIT_CUSTOM,
                    };
                } else {
                    out_flags.remove(
                        SplineTypeFlags::FIT_POINT_CREATION_METHOD
                            | SplineTypeFlags::FIT_CHORD
                            | SplineTypeFlags::FIT_SQRT_CHORD
                            | SplineTypeFlags::FIT_UNIFORM
                            | SplineTypeFlags::FIT_CUSTOM,
                    );
                }
                w.write_i16(70, out_flags.bits())?;
                w.write_i16(71, s.degree)?;
                let max_i16 = i16::MAX as usize;
                let counts_fit = s.knots.len() <= max_i16
                    && s.control_points.len() <= max_i16
                    && s.fit_points.len() <= max_i16;
                match doc.spline_count_policy {
                    crate::DxfSplineCountPolicy::LegacyOmit => {}
                    crate::DxfSplineCountPolicy::WhenRepresentable => {
                        if counts_fit {
                            w.write_i16(72, s.knots.len() as i16)?;
                            w.write_i16(73, s.control_points.len() as i16)?;
                            w.write_i16(74, s.fit_points.len() as i16)?;
                        }
                    }
                    crate::DxfSplineCountPolicy::RequireRepresentable => {
                        if !counts_fit {
                            return Err(crate::error::DxfError::InvalidValue(
                                "SPLINE knot/control/fit counts exceed DXF 16-bit signed limit."
                                    .to_string(),
                            ));
                        }
                        w.write_i16(72, s.knots.len() as i16)?;
                        w.write_i16(73, s.control_points.len() as i16)?;
                        w.write_i16(74, s.fit_points.len() as i16)?;
                    }
                }
                w.write_f64(42, s.knot_tolerance)?;
                w.write_f64(43, s.control_point_tolerance)?;
                w.write_f64(44, s.fit_tolerance)?;
                if let Some(st) = s.start_tangent {
                    w.write_f64(12, st.x)?;
                    w.write_f64(22, st.y)?;
                    w.write_f64(32, st.z)?;
                }
                if let Some(et) = s.end_tangent {
                    w.write_f64(13, et.x)?;
                    w.write_f64(23, et.y)?;
                    w.write_f64(33, et.z)?;
                }
                for &k in &s.knots {
                    w.write_f64(40, k)?;
                }
                if is_rational {
                    for &wt in &s.weights {
                        w.write_f64(41, wt)?;
                    }
                }
                for p in &s.control_points {
                    w.write_f64(10, p.x)?;
                    w.write_f64(20, p.y)?;
                    w.write_f64(30, p.z)?;
                }
                for p in &s.fit_points {
                    w.write_f64(11, p.x)?;
                    w.write_f64(21, p.y)?;
                    w.write_f64(31, p.z)?;
                }
                Self::write_xdata(&s.common.object, w)?;
            }
            EntityObject::Hatch(h) => {
                w.write_str(0, DxfObjectCode::HATCH)?;
                Self::write_entity_common(&h.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::HATCH)?;
                w.write_f64(10, 0.0)?;
                w.write_f64(20, 0.0)?;
                w.write_f64(30, h.elevation)?;
                Self::write_normal(h.common.normal, w)?;
                w.write_str(2, &h.pattern.name)?;
                let solid_flag = if h.gradient.is_some() {
                    1
                } else {
                    h.pattern.fill as i16
                };
                w.write_i16(70, solid_flag)?;
                w.write_i16(71, i16::from(h.associative))?;
                w.write_i32(91, h.boundary_paths.len() as i32)?;
                for path in &h.boundary_paths {
                    w.write_i32(92, path.path_type_flags.bits())?;
                    if path.path_type_flags.contains(HatchBoundaryPathTypeFlags::POLYLINE) {
                        if let Some(HatchBoundaryPathEdge::Polyline { vertexes, is_closed }) =
                            path.edges.first()
                        {
                            let has_bulge = vertexes.iter().any(|(_, b)| !MathHelper::is_zero(*b));
                            w.write_i16(72, i16::from(has_bulge))?;
                            w.write_i16(73, i16::from(*is_closed))?;
                            w.write_i32(93, vertexes.len() as i32)?;
                            for (pt, bulge) in vertexes {
                                w.write_f64(10, pt.x)?;
                                w.write_f64(20, pt.y)?;
                                if has_bulge {
                                    w.write_f64(42, *bulge)?;
                                }
                            }
                        }
                    } else {
                        w.write_i32(93, path.edges.len() as i32)?;
                        for edge in &path.edges {
                            match edge {
                                HatchBoundaryPathEdge::Line { start, end } => {
                                    w.write_i16(72, 1)?;
                                    w.write_f64(10, start.x)?;
                                    w.write_f64(20, start.y)?;
                                    w.write_f64(11, end.x)?;
                                    w.write_f64(21, end.y)?;
                                }
                                HatchBoundaryPathEdge::Arc {
                                    center,
                                    radius,
                                    start_angle,
                                    end_angle,
                                    is_counter_clockwise,
                                } => {
                                    w.write_i16(72, 2)?;
                                    w.write_f64(10, center.x)?;
                                    w.write_f64(20, center.y)?;
                                    w.write_f64(40, *radius)?;
                                    let (sa, ea) = if *is_counter_clockwise {
                                        (*start_angle, *end_angle)
                                    } else {
                                        (360.0 - *start_angle, 360.0 - *end_angle)
                                    };
                                    w.write_f64(50, sa)?;
                                    w.write_f64(51, ea)?;
                                    w.write_i16(73, i16::from(*is_counter_clockwise))?;
                                }
                                HatchBoundaryPathEdge::Ellipse {
                                    center,
                                    end_major_axis,
                                    minor_ratio,
                                    start_angle,
                                    end_angle,
                                    is_counter_clockwise,
                                } => {
                                    w.write_i16(72, 3)?;
                                    w.write_f64(10, center.x)?;
                                    w.write_f64(20, center.y)?;
                                    w.write_f64(11, end_major_axis.x)?;
                                    w.write_f64(21, end_major_axis.y)?;
                                    w.write_f64(40, *minor_ratio)?;
                                    let (sa, ea) = if *is_counter_clockwise {
                                        (*start_angle, *end_angle)
                                    } else {
                                        (360.0 - *start_angle, 360.0 - *end_angle)
                                    };
                                    w.write_f64(50, sa)?;
                                    w.write_f64(51, ea)?;
                                    w.write_i16(73, i16::from(*is_counter_clockwise))?;
                                }
                                HatchBoundaryPathEdge::Spline {
                                    degree,
                                    is_rational,
                                    is_periodic,
                                    knots,
                                    control_points,
                                    fit_points,
                                    start_tangent,
                                    end_tangent,
                                } => {
                                    w.write_i16(72, 4)?;
                                    w.write_i32(94, *degree)?;
                                    w.write_i16(73, i16::from(*is_rational))?;
                                    w.write_i16(74, i16::from(*is_periodic))?;
                                    w.write_i32(95, knots.len() as i32)?;
                                    w.write_i32(96, control_points.len() as i32)?;
                                    for k in knots {
                                        w.write_f64(40, *k)?;
                                    }
                                    for (cp, weight) in control_points {
                                        w.write_f64(10, cp.x)?;
                                        w.write_f64(20, cp.y)?;
                                        if *is_rational {
                                            w.write_f64(42, *weight)?;
                                        }
                                    }
                                    if version >= DxfVersion::AutoCad2010
                                        || !fit_points.is_empty()
                                        || start_tangent.is_some()
                                        || end_tangent.is_some()
                                    {
                                        w.write_i32(97, fit_points.len() as i32)?;
                                        for fp in fit_points {
                                            w.write_f64(11, fp.x)?;
                                            w.write_f64(21, fp.y)?;
                                        }
                                        if let Some(st) = start_tangent {
                                            w.write_f64(12, st.x)?;
                                            w.write_f64(22, st.y)?;
                                        }
                                        if let Some(et) = end_tangent {
                                            w.write_f64(13, et.x)?;
                                            w.write_f64(23, et.y)?;
                                        }
                                    }
                                }
                                HatchBoundaryPathEdge::Polyline { .. } => {}
                            }
                        }
                    }
                    let sources: &[String] = if !path.source_handles.is_empty() {
                        &path.source_handles
                    } else if h.boundary_paths.len() == 1 && !h.boundary_source_handles.is_empty() {
                        &h.boundary_source_handles
                    } else {
                        &[]
                    };
                    w.write_i32(97, sources.len() as i32)?;
                    for sh in sources {
                        w.write_str(330, sh)?;
                    }
                }
                w.write_i16(75, h.pattern.style as i16)?;
                w.write_i16(76, h.pattern.hatch_type as i16)?;
                if solid_flag == 0 {
                    w.write_f64(52, h.pattern.angle)?;
                    w.write_f64(41, h.pattern.scale)?;
                    w.write_i16(77, i16::from(h.pattern.is_double))?;
                    w.write_i16(78, h.pattern.line_definitions.len() as i16)?;
                    let scale = if h.pattern.scale.abs() > 1e-12 { h.pattern.scale } else { 1.0 };
                    let (sin_o, cos_o) = (h.pattern.angle * MathHelper::DEG_TO_RAD).sin_cos();
                    for def in &h.pattern.line_definitions {
                        let global_angle = MathHelper::normalize_angle(def.angle + h.pattern.angle);
                        let global_origin = crate::Vector2::new(
                            h.pattern.origin.x + (cos_o * def.origin.x - sin_o * def.origin.y) * scale,
                            h.pattern.origin.y + (sin_o * def.origin.x + cos_o * def.origin.y) * scale,
                        );
                        let (sin_d, cos_d) = (global_angle * MathHelper::DEG_TO_RAD).sin_cos();
                        let global_delta = crate::Vector2::new(
                            (cos_d * def.delta.x - sin_d * def.delta.y) * scale,
                            (sin_d * def.delta.x + cos_d * def.delta.y) * scale,
                        );
                        w.write_f64(53, global_angle)?;
                        w.write_f64(43, global_origin.x)?;
                        w.write_f64(44, global_origin.y)?;
                        w.write_f64(45, global_delta.x)?;
                        w.write_f64(46, global_delta.y)?;
                        w.write_i16(79, def.dash_pattern.len() as i16)?;
                        for dash in &def.dash_pattern {
                            w.write_f64(49, *dash * scale)?;
                        }
                    }
                }
                if !MathHelper::is_zero(h.pixel_size) {
                    w.write_f64(47, h.pixel_size)?;
                }
                w.write_i32(98, h.seed_points.len() as i32)?;
                for sp in &h.seed_points {
                    w.write_f64(10, sp.x)?;
                    w.write_f64(20, sp.y)?;
                }
                if let Some(grad) = &h.gradient {
                    if version >= DxfVersion::AutoCad2004 {
                        let stop0 = grad.color_stops.first().copied().unwrap_or(0.0);
                        let stop1 = grad.color_stops.get(1).copied().unwrap_or(1.0);
                        w.write_i32(450, 1)?;
                        w.write_i32(451, 0)?;
                        w.write_f64(460, grad.angle * MathHelper::DEG_TO_RAD)?;
                        w.write_f64(461, grad.shift().clamp(0.0, 1.0))?;
                        w.write_i32(452, i32::from(grad.single_color))?;
                        w.write_f64(462, grad.tint)?;
                        w.write_i32(453, 2)?;
                        w.write_f64(463, stop0)?;
                        w.write_i16(63, grad.color1.index)?;
                        w.write_i32(421, grad.color1.to_true_color())?;
                        if !grad.color_name1.is_empty() {
                            w.write_str(430, &grad.color_name1)?;
                        }
                        w.write_f64(463, stop1)?;
                        w.write_i16(63, grad.color2.index)?;
                        w.write_i32(421, grad.color2.to_true_color())?;
                        if !grad.color_name2.is_empty() {
                            w.write_str(430, &grad.color_name2)?;
                        }
                        w.write_str(470, grad.gradient_type.as_dxf_name())?;
                    }
                }
                Self::write_xdata(&h.common.object, w)?;
            }
            EntityObject::Insert(ins) => {
                w.write_str(0, DxfObjectCode::INSERT)?;
                Self::write_entity_common(&ins.common, owner, force_paper_space, version, w)?;
                let insert_subclass = if ins.column_count > 1 || ins.row_count > 1 {
                    SubclassMarker::MINSERT
                } else {
                    SubclassMarker::INSERT
                };
                w.write_str(100, insert_subclass)?;
                if !ins.attributes.is_empty() {
                    w.write_i16(66, 1)?;
                }
                w.write_str(2, &ins.block_name)?;
                let ocs = MathHelper::transform_3d(
                    ins.position,
                    ins.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, ocs.z)?;
                w.write_f64(41, ins.scale.x)?;
                w.write_f64(42, ins.scale.y)?;
                w.write_f64(43, ins.scale.z)?;
                if !MathHelper::is_zero(ins.rotation) { w.write_f64(50, ins.rotation)?; }
                if ins.column_count > 1 { w.write_i16(70, ins.column_count)?; }
                if ins.row_count > 1 { w.write_i16(71, ins.row_count)?; }
                if !MathHelper::is_zero(ins.column_spacing) { w.write_f64(44, ins.column_spacing)?; }
                if !MathHelper::is_zero(ins.row_spacing) { w.write_f64(45, ins.row_spacing)?; }
                Self::write_normal(ins.common.normal, w)?;
                Self::write_xdata(&ins.common.object, w)?;
                if !ins.attributes.is_empty() {
                    let parent = ins.common.handle().unwrap_or(owner);
                    let ins_paper_space = ins.common.is_paper_space || force_paper_space;
                    for a in &ins.attributes {
                        w.write_str(0, DxfObjectCode::ATTRIBUTE)?;
                        if let Some(h) = a.object.handle.as_deref() {
                            w.write_str(5, h)?;
                        } else {
                            let ah = Self::next_synth_handle(handle_seed);
                            w.write_str(5, &ah)?;
                        }
                        Self::write_object_reactors_and_xdict(&a.object, &[], w)?;
                        w.write_str(330, parent)?;
                        w.write_str(100, SubclassMarker::ENTITY)?;
                        if a.is_paper_space || ins_paper_space {
                            w.write_i16(67, 1)?;
                        }
                        w.write_str(8, &a.layer)?;
                        if !a.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) {
                            w.write_str(6, &a.linetype)?;
                        }
                        if !a.color.is_by_layer() {
                            w.write_i16(62, a.color.index)?;
                        }
                        if a.color.use_true_color && version >= DxfVersion::AutoCad2004 {
                            w.write_i32(420, a.color.to_true_color())?;
                        }
                        if !a.color_name.is_empty() && version >= DxfVersion::AutoCad2004 {
                            w.write_str(430, &a.color_name)?;
                        }
                        if !MathHelper::is_one(a.linetype_scale_value) {
                            w.write_f64(48, a.linetype_scale_value)?;
                        }
                        if !a.is_entity_visible {
                            w.write_i16(60, 1)?;
                        }
                        if let Some(ref psh) = a.plot_style_handle {
                            if !psh.is_empty() {
                                w.write_str(390, psh)?;
                            }
                        }
                        if version >= DxfVersion::AutoCad2007 {
                            if let Some(ref mh) = a.material_handle {
                                if !mh.is_empty() {
                                    w.write_str(347, mh)?;
                                }
                            }
                        }
                        if a.lineweight != Lineweight::ByLayer {
                            w.write_i16(370, a.lineweight.as_i16())?;
                        }
                        if !a.transparency.is_by_layer() {
                            w.write_i32(440, a.transparency.to_alpha_value())?;
                        }
                        if a.shadow_mode_value != EntityShadowMode::CastAndReceive
                            && version >= DxfVersion::AutoCad2007
                        {
                            w.write_i16(284, a.shadow_mode_value as i16)?;
                        }
                        if let Some(ref pg) = a.proxy_graphics_data {
                            if !pg.is_empty() {
                                w.write_i32(92, pg.len() as i32)?;
                                for chunk in pg.chunks(127) {
                                    w.write_bytes(310, chunk)?;
                                }
                            }
                        }
                        w.write_str(100, SubclassMarker::TEXT)?;
                        if !MathHelper::is_zero(a.thickness) {
                            w.write_f64(39, a.thickness)?;
                        }
                        let a_ocs = MathHelper::transform_3d(
                            a.position,
                            a.normal,
                            CoordinateSystem::World,
                            CoordinateSystem::Object,
                        );
                        w.write_f64(10, a_ocs.x)?;
                        w.write_f64(20, a_ocs.y)?;
                        w.write_f64(30, a_ocs.z)?;
                        w.write_f64(40, a.height)?;
                        w.write_str(1, &a.value)?;
                        if !MathHelper::is_zero(a.rotation) { w.write_f64(50, a.rotation)?; }
                        if !MathHelper::is_one(a.width_factor) { w.write_f64(41, a.width_factor)?; }
                        if !MathHelper::is_zero(a.oblique_angle) { w.write_f64(51, a.oblique_angle)?; }
                        w.write_str(7, &a.style)?;
                        let gen_flags = (if a.is_backward { 2 } else { 0 }) | (if a.is_upside_down { 4 } else { 0 });
                        if gen_flags != 0 { w.write_i16(71, gen_flags)?; }
                        let (h_al, v_al) = a.alignment.to_dxf_codes();
                        if h_al != 0 { w.write_i16(72, h_al)?; }
                        if h_al != 0 || v_al != 0 {
                            let align2 = a
                                .second_alignment_point
                                .unwrap_or(crate::vector2::Vector2::new(a_ocs.x, a_ocs.y));
                            w.write_f64(11, align2.x)?;
                            w.write_f64(21, align2.y)?;
                            w.write_f64(31, a_ocs.z)?;
                        }
                        Self::write_normal(a.normal, w)?;
                        w.write_str(100, SubclassMarker::ATTRIBUTE)?;
                        w.write_str(2, &a.tag)?;
                        w.write_i16(70, a.flags.bits())?;
                        if a.field_length != 0 {
                            w.write_i16(73, a.field_length)?;
                        }
                        if v_al != 0 { w.write_i16(74, v_al)?; }
                        if version >= DxfVersion::AutoCad2007 {
                            if let Some(ref mt) = a.mtext {
                                w.write_i16(280, i16::from(a.is_position_locked))?;
                                Self::write_attribute_mtext(doc, mt, version, w)?;
                            } else if a.is_position_locked {
                                w.write_i16(280, 1)?;
                            }
                        }
                        Self::write_xdata(&a.object, w)?;
                    }
                    let seq_h = ins
                        .attribute_sequence_end_handle
                        .as_deref()
                        .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_string)
                        .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                    w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                    w.write_str(5, &seq_h)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if ins_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &ins.common.layer)?;
                }
            }
            EntityObject::Dimension(d) => {
                let code = if d.dimension_type == DimensionType::ArcLength {
                    DxfObjectCode::ARC_DIMENSION
                } else {
                    DxfObjectCode::DIMENSION
                };
                w.write_str(0, code)?;
                Self::write_entity_common(&d.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::DIMENSION)?;
                if !d.block_name.is_empty() { w.write_str(2, &d.block_name)?; }
                w.write_f64(10, d.definition_point.x)?;
                w.write_f64(20, d.definition_point.y)?;
                w.write_f64(30, d.definition_point.z)?;
                let mid_ocs = if d.common.normal != crate::vector3::Vector3::UNIT_Z {
                    MathHelper::transform_3d(
                        crate::vector3::Vector3::new(
                            d.text_reference_point.x,
                            d.text_reference_point.y,
                            d.elevation,
                        ),
                        d.common.normal,
                        CoordinateSystem::World,
                        CoordinateSystem::Object,
                    )
                } else {
                    crate::vector3::Vector3::new(
                        d.text_reference_point.x,
                        d.text_reference_point.y,
                        d.elevation,
                    )
                };
                w.write_f64(11, mid_ocs.x)?;
                w.write_f64(21, mid_ocs.y)?;
                w.write_f64(31, mid_ocs.z)?;
                let base_dim_type = if d.dimension_type == DimensionType::ArcLength {
                    5
                } else {
                    d.dimension_type as i16
                };
                let mut dim_flags = base_dim_type | 32;
                if d.dimension_type == DimensionType::Ordinate
                    && d.ordinate_axis == OrdinateDimensionAxis::X
                {
                    dim_flags |= 64;
                }
                if d.text_position_manually_set_flag {
                    dim_flags |= 128;
                }
                w.write_i16(70, dim_flags)?;
                w.write_i16(71, d.attachment_point as i16)?;
                w.write_i16(72, d.line_spacing_style as i16)?;
                w.write_f64(41, d.line_spacing_factor)?;
                w.write_f64(42, d.measurement)?;
                if let Some(ut) = &d.user_text { w.write_str(1, ut)?; }
                if !MathHelper::is_zero(d.horizontal_direction) {
                    w.write_f64(51, d.horizontal_direction)?;
                }
                w.write_f64(53, d.text_rotation)?;
                w.write_str(3, &d.style)?;
                Self::write_normal(d.common.normal, w)?;
                match d.dimension_type {
                    DimensionType::Linear | DimensionType::Aligned => {
                        w.write_str(100, SubclassMarker::ALIGNED_DIMENSION)?;
                        w.write_f64(13, d.first_reference_point.x)?;
                        w.write_f64(23, d.first_reference_point.y)?;
                        w.write_f64(33, d.first_reference_point.z)?;
                        w.write_f64(14, d.second_reference_point.x)?;
                        w.write_f64(24, d.second_reference_point.y)?;
                        w.write_f64(34, d.second_reference_point.z)?;
                        if d.dimension_type == DimensionType::Linear {
                            w.write_f64(50, d.rotation)?;
                            if !MathHelper::is_zero(d.oblique_angle) {
                                w.write_f64(52, d.oblique_angle)?;
                            }
                            w.write_str(100, SubclassMarker::LINEAR_DIMENSION)?;
                        }
                    }
                    DimensionType::Angular => {
                        w.write_str(100, SubclassMarker::ANGULAR_2_LINE_DIMENSION)?;
                        w.write_f64(13, d.first_reference_point.x)?;
                        w.write_f64(23, d.first_reference_point.y)?;
                        w.write_f64(33, d.first_reference_point.z)?;
                        w.write_f64(14, d.second_reference_point.x)?;
                        w.write_f64(24, d.second_reference_point.y)?;
                        w.write_f64(34, d.second_reference_point.z)?;
                        w.write_f64(15, d.arc_definition_point.x)?;
                        w.write_f64(25, d.arc_definition_point.y)?;
                        w.write_f64(35, d.arc_definition_point.z)?;
                        let arc2_ocs = if d.common.normal != crate::vector3::Vector3::UNIT_Z {
                            MathHelper::transform_3d(
                                d.second_arc_definition_point,
                                d.common.normal,
                                CoordinateSystem::World,
                                CoordinateSystem::Object,
                            )
                        } else {
                            d.second_arc_definition_point
                        };
                        w.write_f64(16, arc2_ocs.x)?;
                        w.write_f64(26, arc2_ocs.y)?;
                        w.write_f64(36, arc2_ocs.z)?;
                    }
                    DimensionType::Angular3Point => {
                        w.write_str(100, SubclassMarker::ANGULAR_3_POINT_DIMENSION)?;
                        w.write_f64(13, d.first_reference_point.x)?;
                        w.write_f64(23, d.first_reference_point.y)?;
                        w.write_f64(33, d.first_reference_point.z)?;
                        w.write_f64(14, d.second_reference_point.x)?;
                        w.write_f64(24, d.second_reference_point.y)?;
                        w.write_f64(34, d.second_reference_point.z)?;
                        w.write_f64(15, d.arc_definition_point.x)?;
                        w.write_f64(25, d.arc_definition_point.y)?;
                        w.write_f64(35, d.arc_definition_point.z)?;
                    }
                    DimensionType::Ordinate => {
                        w.write_str(100, SubclassMarker::ORDINATE_DIMENSION)?;
                        w.write_f64(13, d.first_reference_point.x)?;
                        w.write_f64(23, d.first_reference_point.y)?;
                        w.write_f64(33, d.first_reference_point.z)?;
                        w.write_f64(14, d.second_reference_point.x)?;
                        w.write_f64(24, d.second_reference_point.y)?;
                        w.write_f64(34, d.second_reference_point.z)?;
                    }
                    DimensionType::ArcLength => {
                        w.write_str(100, SubclassMarker::ARC_DIMENSION)?;
                        w.write_f64(13, d.first_reference_point.x)?;
                        w.write_f64(23, d.first_reference_point.y)?;
                        w.write_f64(33, d.first_reference_point.z)?;
                        w.write_f64(14, d.second_reference_point.x)?;
                        w.write_f64(24, d.second_reference_point.y)?;
                        w.write_f64(34, d.second_reference_point.z)?;
                        w.write_f64(15, d.arc_definition_point.x)?;
                        w.write_f64(25, d.arc_definition_point.y)?;
                        w.write_f64(35, d.arc_definition_point.z)?;
                        w.write_f64(41, d.arc_start_parameter)?;
                        w.write_f64(42, d.arc_end_parameter)?;
                        w.write_i16(70, i16::from(d.is_partial))?;
                        if d.has_leader || d.leader_point1.is_some() || d.leader_point2.is_some() {
                            w.write_i16(71, 1)?;
                            if let Some(lp1) = d.leader_point1 {
                                w.write_f64(16, lp1.x)?;
                                w.write_f64(26, lp1.y)?;
                                w.write_f64(36, lp1.z)?;
                            }
                            if let Some(lp2) = d.leader_point2 {
                                w.write_f64(17, lp2.x)?;
                                w.write_f64(27, lp2.y)?;
                                w.write_f64(37, lp2.z)?;
                            }
                        }
                    }
                    DimensionType::Radius => {
                        w.write_str(100, SubclassMarker::RADIAL_DIMENSION)?;
                        w.write_f64(15, d.first_reference_point.x)?;
                        w.write_f64(25, d.first_reference_point.y)?;
                        w.write_f64(35, d.first_reference_point.z)?;
                        w.write_f64(40, d.leader_length)?;
                    }
                    DimensionType::Diameter => {
                        w.write_str(100, SubclassMarker::DIAMETRIC_DIMENSION)?;
                        w.write_f64(15, d.first_reference_point.x)?;
                        w.write_f64(25, d.first_reference_point.y)?;
                        w.write_f64(35, d.first_reference_point.z)?;
                        w.write_f64(40, d.leader_length)?;
                    }
                }
                Self::write_xdata_excluding(&d.common.object, &["ACAD"], w)?;
                Self::write_dimension_style_overrides(
                    doc,
                    &d.common.object,
                    &d.style_overrides_list,
                    w,
                )?;
            }
            EntityObject::Leader(l) => {
                w.write_str(0, DxfObjectCode::LEADER)?;
                Self::write_entity_common(&l.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::LEADER)?;
                w.write_str(3, &l.style)?;
                w.write_i16(71, i16::from(l.show_arrowhead))?;
                w.write_i16(72, l.path_type as i16)?;
                w.write_i16(73, l.annotation_type)?;
                w.write_i16(74, l.hookline_direction)?;
                w.write_i16(75, i16::from(l.has_hookline))?;
                w.write_f64(40, l.annotation_height)?;
                w.write_f64(41, l.annotation_width)?;
                w.write_i16(76, l.vertexes.len() as i16)?;
                for v in &l.vertexes {
                    let wcs = MathHelper::transform_ocs_to_wcs(*v, l.common.normal, l.elevation);
                    w.write_f64(10, wcs.x)?;
                    w.write_f64(20, wcs.y)?;
                    w.write_f64(30, wcs.z)?;
                }
                if !l.line_color.is_by_layer() {
                    w.write_i16(77, l.line_color.index)?;
                }
                if let Some(ah) = &l.annotation_handle {
                    w.write_str(340, ah)?;
                }
                Self::write_normal(l.common.normal, w)?;
                let mut hdir = if l.horizontal_direction != crate::vector3::Vector3::UNIT_X
                    || l.direction == crate::vector2::Vector2::UNIT_X
                {
                    l.horizontal_direction
                } else {
                    crate::vector3::Vector3::new(l.direction.x, l.direction.y, 0.0)
                };
                if crate::vector3::Vector3::normalize_finite_direction(hdir).is_none() {
                    let fallback =
                        crate::vector3::Vector3::new(l.direction.x, l.direction.y, 0.0);
                    hdir = crate::vector3::Vector3::normalize_finite_direction(fallback)
                        .unwrap_or(crate::vector3::Vector3::UNIT_X);
                }
                w.write_f64(211, hdir.x)?;
                w.write_f64(221, hdir.y)?;
                w.write_f64(231, hdir.z)?;
                if l.block_offset != crate::vector3::Vector3::ZERO {
                    w.write_f64(212, l.block_offset.x)?;
                    w.write_f64(222, l.block_offset.y)?;
                    w.write_f64(232, l.block_offset.z)?;
                }
                if l.annotation_offset != crate::vector3::Vector3::ZERO {
                    w.write_f64(213, l.annotation_offset.x)?;
                    w.write_f64(223, l.annotation_offset.y)?;
                    w.write_f64(233, l.annotation_offset.z)?;
                }
                Self::write_xdata_excluding(&l.common.object, &["ACAD"], w)?;
                Self::write_dimension_style_overrides(
                    doc,
                    &l.common.object,
                    &l.style_overrides_list,
                    w,
                )?;
            }
            EntityObject::MLine(ml) => {
                w.write_str(0, DxfObjectCode::MLINE)?;
                Self::write_entity_common(&ml.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MLINE)?;
                w.write_str(2, &ml.style)?;
                let style_handle = ml
                    .style_handle
                    .as_deref()
                    .filter(|h| !h.is_empty())
                    .or_else(|| {
                        doc.mline_styles
                            .get(&ml.style)
                            .and_then(|s| s.table.object.handle.as_deref())
                    });
                if let Some(sh) = style_handle {
                    w.write_str(340, sh)?;
                }
                w.write_f64(40, ml.scale)?;
                w.write_i16(70, ml.justification as i16)?;
                w.write_i16(71, ml.flags.bits())?;
                w.write_i16(72, ml.vertexes.len() as i16)?;
                let elem_count = ml
                    .vertexes
                    .first()
                    .map(|v| v.distances.len())
                    .filter(|&n| n > 0)
                    .unwrap_or(ml.element_count.max(1) as usize);
                w.write_i16(73, elem_count as i16)?;
                let start = ml.start_point.unwrap_or_else(|| {
                    ml.vertexes
                        .first()
                        .map(|v| {
                            MathHelper::transform_ocs_to_wcs(
                                v.position,
                                ml.common.normal,
                                ml.elevation,
                            )
                        })
                        .unwrap_or(crate::vector3::Vector3::ZERO)
                });
                w.write_f64(10, start.x)?;
                w.write_f64(20, start.y)?;
                w.write_f64(30, start.z)?;
                w.write_f64(210, ml.common.normal.x)?;
                w.write_f64(220, ml.common.normal.y)?;
                w.write_f64(230, ml.common.normal.z)?;
                for v in &ml.vertexes {
                    let pos_wcs = MathHelper::transform_ocs_to_wcs(
                        v.position,
                        ml.common.normal,
                        ml.elevation,
                    );
                    let dir_wcs =
                        MathHelper::transform_ocs_to_wcs(v.direction, ml.common.normal, 0.0);
                    let miter_wcs =
                        MathHelper::transform_ocs_to_wcs(v.miter, ml.common.normal, 0.0);
                    w.write_f64(11, pos_wcs.x)?;
                    w.write_f64(21, pos_wcs.y)?;
                    w.write_f64(31, pos_wcs.z)?;
                    w.write_f64(12, dir_wcs.x)?;
                    w.write_f64(22, dir_wcs.y)?;
                    w.write_f64(32, dir_wcs.z)?;
                    w.write_f64(13, miter_wcs.x)?;
                    w.write_f64(23, miter_wcs.y)?;
                    w.write_f64(33, miter_wcs.z)?;
                    for el_idx in 0..elem_count {
                        let dists = v.distances.get(el_idx).map(Vec::as_slice).unwrap_or(&[]);
                        w.write_i16(74, dists.len() as i16)?;
                        for &d in dists {
                            w.write_f64(41, d)?;
                        }
                        let fills = v
                            .area_fill_params
                            .get(el_idx)
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        w.write_i16(75, fills.len() as i16)?;
                        for &fp in fills {
                            w.write_f64(42, fp)?;
                        }
                    }
                }
                Self::write_xdata(&ml.common.object, w)?;
            }
            EntityObject::Mesh(m) => {
                w.write_str(0, DxfObjectCode::MESH)?;
                Self::write_entity_common(&m.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MESH)?;
                w.write_i16(71, 2)?;
                w.write_i16(72, i16::from(m.blend_crease))?;
                w.write_i32(91, i32::from(m.subdivision_level))?;
                w.write_i32(92, m.vertexes.len() as i32)?;
                for v in &m.vertexes {
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                }
                let face_list_len: usize = m.faces.iter().map(|f| f.len() + 1).sum();
                w.write_i32(93, face_list_len as i32)?;
                for f in &m.faces {
                    w.write_i32(90, f.len() as i32)?;
                    for &idx in f {
                        w.write_i32(90, idx)?;
                    }
                }
                w.write_i32(94, m.edges.len() as i32)?;
                for edge in &m.edges {
                    w.write_i32(90, edge.start_vertex_index)?;
                    w.write_i32(90, edge.end_vertex_index)?;
                }
                w.write_i32(95, m.edges.len() as i32)?;
                for edge in &m.edges {
                    w.write_f64(140, edge.crease)?;
                }
                w.write_i32(90, 0)?;
                Self::write_xdata(&m.common.object, w)?;
            }
            EntityObject::PolyfaceMesh(pf) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_entity_common(&pf.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::POLYFACE_MESH)?;
                w.write_i16(66, 1)?;
                w.write_f64(10, 0.0)?;
                w.write_f64(20, 0.0)?;
                w.write_f64(30, 0.0)?;
                w.write_i16(70, PolylineTypeFlags::POLYFACE_MESH.bits())?;
                w.write_i16(71, pf.vertexes.len() as i16)?;
                w.write_i16(72, pf.faces.len() as i16)?;
                Self::write_xdata(&pf.common.object, w)?;
                let parent = pf.common.handle().unwrap_or(owner);
                let in_paper_space = pf.common.is_paper_space || force_paper_space;
                for v in &pf.vertexes {
                    let vh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &vh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pf.common.layer)?;
                    w.write_str(100, SubclassMarker::VERTEX)?;
                    w.write_str(100, SubclassMarker::POLYFACE_MESH_VERTEX)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, 192)?;
                }
                for f in &pf.faces {
                    let fh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &fh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, f.face_layer.as_deref().unwrap_or(&pf.common.layer))?;
                    if let Some(ref flt) = f.face_linetype {
                        if !flt.is_empty() && !flt.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) {
                            w.write_str(6, flt)?;
                        }
                    }
                    if let Some(col) = f.face_color {
                        if !col.is_by_layer() {
                            w.write_i16(62, col.index)?;
                        }
                        if col.use_true_color && version >= DxfVersion::AutoCad2004 {
                            w.write_i32(420, col.to_true_color())?;
                        }
                    }
                    if let Some(ref cname) = f.face_color_name {
                        if !cname.is_empty() && version >= DxfVersion::AutoCad2004 {
                            w.write_str(430, cname)?;
                        }
                    }
                    if let Some(lw) = f.face_lineweight {
                        if lw != Lineweight::ByLayer {
                            w.write_i16(370, lw.as_i16())?;
                        }
                    }
                    if let Some(tr) = f.face_transparency {
                        if !tr.is_by_layer() && version >= DxfVersion::AutoCad2004 {
                            w.write_i32(440, tr.to_alpha_value())?;
                        }
                    }
                    w.write_str(100, SubclassMarker::POLYFACE_MESH_FACE)?;
                    w.write_f64(10, 0.0)?;
                    w.write_f64(20, 0.0)?;
                    w.write_f64(30, 0.0)?;
                    w.write_i16(70, 128)?;
                    for (i, &idx) in f.vertex_indexes.iter().take(4).enumerate() {
                        w.write_i16(71 + i as i16, idx)?;
                    }
                }
                let seq_h = pf
                    .end_sequence_handle
                    .as_deref()
                    .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_string)
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(5, &seq_h)?;
                w.write_str(330, parent)?;
                w.write_str(100, SubclassMarker::ENTITY)?;
                if in_paper_space {
                    w.write_i16(67, 1)?;
                }
                w.write_str(8, &pf.common.layer)?;
            }
            EntityObject::PolygonMesh(pm) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_entity_common(&pm.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::POLYGON_MESH)?;
                w.write_i16(66, 1)?;
                w.write_f64(10, 0.0)?;
                w.write_f64(20, 0.0)?;
                w.write_f64(30, 0.0)?;
                let has_spline = pm.is_spline_fit
                    || pm.smooth_type != PolylineSmoothType::NoSmooth
                    || !pm.spline_fit_vertexes.is_empty();
                let mut flags = PolylineTypeFlags::POLYGON_MESH_3D;
                if pm.is_closed_in_m {
                    flags |= PolylineTypeFlags::CLOSED_POLYLINE_OR_CLOSED_POLYGON_MESH_IN_M;
                }
                if has_spline {
                    flags |= PolylineTypeFlags::SPLINE_FIT;
                }
                if pm.is_closed_in_n {
                    flags |= PolylineTypeFlags::CLOSED_POLYGON_MESH_IN_N;
                }
                w.write_i16(70, flags.bits())?;
                w.write_i16(71, pm.m)?;
                w.write_i16(72, pm.n)?;
                w.write_i16(73, pm.density_m)?;
                w.write_i16(74, pm.density_n)?;
                w.write_i16(75, pm.smooth_type as i16)?;
                Self::write_xdata(&pm.common.object, w)?;
                let parent = pm.common.handle().unwrap_or(owner);
                let in_paper_space = pm.common.is_paper_space || force_paper_space;
                let primary_vflag = if has_spline {
                    (VertexTypeFlags::POLYGON_MESH_VERTEX | VertexTypeFlags::SPLINE_CONTROL_FRAME)
                        .bits()
                } else {
                    VertexTypeFlags::POLYGON_MESH_VERTEX.bits()
                };
                for v in &pm.vertexes {
                    let vh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &vh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pm.common.layer)?;
                    w.write_str(100, SubclassMarker::VERTEX)?;
                    w.write_str(100, SubclassMarker::POLYGON_MESH_VERTEX)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, primary_vflag)?;
                }
                for v in &pm.spline_fit_vertexes {
                    let vh = Self::next_synth_handle(handle_seed);
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(5, &vh)?;
                    w.write_str(330, parent)?;
                    w.write_str(100, SubclassMarker::ENTITY)?;
                    if in_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pm.common.layer)?;
                    w.write_str(100, SubclassMarker::VERTEX)?;
                    w.write_str(100, SubclassMarker::POLYGON_MESH_VERTEX)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(
                        70,
                        (VertexTypeFlags::POLYGON_MESH_VERTEX
                            | VertexTypeFlags::SPLINE_VERTEX_CREATED)
                            .bits(),
                    )?;
                }
                let seq_h = pm
                    .end_sequence_handle
                    .as_deref()
                    .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_string)
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(5, &seq_h)?;
                w.write_str(330, parent)?;
                w.write_str(100, SubclassMarker::ENTITY)?;
                if in_paper_space {
                    w.write_i16(67, 1)?;
                }
                w.write_str(8, &pm.common.layer)?;
            }
            EntityObject::Viewport(vp) => {
                w.write_str(0, DxfObjectCode::VIEWPORT)?;
                Self::write_entity_common(&vp.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::VIEWPORT)?;
                w.write_f64(10, vp.center.x)?;
                w.write_f64(20, vp.center.y)?;
                w.write_f64(30, vp.center.z)?;
                w.write_f64(40, vp.width)?;
                w.write_f64(41, vp.height)?;
                w.write_i16(68, vp.stacking)?;
                w.write_i16(69, vp.id)?;
                w.write_f64(12, vp.view_center.x)?;
                w.write_f64(22, vp.view_center.y)?;
                w.write_f64(13, vp.snap_base_point.x)?;
                w.write_f64(23, vp.snap_base_point.y)?;
                w.write_f64(14, vp.snap_spacing.x)?;
                w.write_f64(24, vp.snap_spacing.y)?;
                w.write_f64(15, vp.grid_spacing.x)?;
                w.write_f64(25, vp.grid_spacing.y)?;
                w.write_f64(16, vp.view_direction.x)?;
                w.write_f64(26, vp.view_direction.y)?;
                w.write_f64(36, vp.view_direction.z)?;
                w.write_f64(17, vp.view_target.x)?;
                w.write_f64(27, vp.view_target.y)?;
                w.write_f64(37, vp.view_target.z)?;
                w.write_f64(42, vp.lens_length)?;
                w.write_f64(43, vp.front_clip_plane)?;
                w.write_f64(44, vp.back_clip_plane)?;
                w.write_f64(45, vp.view_height)?;
                if !MathHelper::is_zero(vp.snap_angle) {
                    w.write_f64(50, vp.snap_angle)?;
                }
                w.write_f64(51, vp.twist_angle)?;
                w.write_i16(72, vp.circle_zoom_percent)?;
                for fl in &vp.frozen_layers {
                    let trimmed = fl.trim();
                    if let Some(layer_h) = doc
                        .layers
                        .get(trimmed)
                        .and_then(|l| l.table.object.handle.as_deref())
                    {
                        w.write_str(331, layer_h)?;
                    } else if !trimmed.is_empty()
                        && trimmed.len() <= 16
                        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        w.write_str(331, trimmed)?;
                    }
                }
                w.write_i32(90, vp.status.bits())?;
                if let Some(cb) = &vp.clipping_boundary {
                    if !cb.is_empty() {
                        w.write_str(340, cb)?;
                    }
                }
                if !vp.plot_style_sheet.is_empty() {
                    w.write_str(1, &vp.plot_style_sheet)?;
                }
                if version >= DxfVersion::AutoCad2000 && vp.render_mode != 0 {
                    w.write_i16(281, vp.render_mode)?;
                }
                if let Some(upv) = vp.ucs_per_viewport {
                    w.write_i16(71, upv)?;
                }
                if let Some(icon) = vp.ucs_icon {
                    w.write_i16(74, icon)?;
                }
                w.write_f64(110, vp.ucs_origin.x)?;
                w.write_f64(120, vp.ucs_origin.y)?;
                w.write_f64(130, vp.ucs_origin.z)?;
                w.write_f64(111, vp.ucs_x_axis_dir.x)?;
                w.write_f64(121, vp.ucs_x_axis_dir.y)?;
                w.write_f64(131, vp.ucs_x_axis_dir.z)?;
                w.write_f64(112, vp.ucs_y_axis_dir.x)?;
                w.write_f64(122, vp.ucs_y_axis_dir.y)?;
                w.write_f64(132, vp.ucs_y_axis_dir.z)?;
                if let Some(ref ucs_ref) = vp.named_ucs_handle {
                    if let Some(h) = doc.ucss.get(ucs_ref).and_then(|u| u.handle()) {
                        w.write_str(345, h)?;
                    } else if !ucs_ref.is_empty()
                        && ucs_ref.chars().all(|c| c.is_ascii_hexdigit())
                    {
                        w.write_str(345, ucs_ref)?;
                    }
                }
                if let Some(ref ucs_ref) = vp.base_ucs_handle {
                    if let Some(h) = doc.ucss.get(ucs_ref).and_then(|u| u.handle()) {
                        w.write_str(346, h)?;
                    } else if !ucs_ref.is_empty()
                        && ucs_ref.chars().all(|c| c.is_ascii_hexdigit())
                    {
                        w.write_str(346, ucs_ref)?;
                    }
                }
                w.write_i16(79, vp.ucs_orthographic_type)?;
                w.write_f64(146, vp.elevation)?;
                if let Some(spm) = vp.shade_plot_mode {
                    w.write_i16(170, spm)?;
                }
                if let Some(mg) = vp.major_grid_lines {
                    w.write_i16(61, mg)?;
                }
                if version >= DxfVersion::AutoCad2007 {
                    if let Some(ref sp_h) = vp.shade_plot_handle {
                        if !sp_h.is_empty() {
                            w.write_str(333, sp_h)?;
                        }
                    }
                    if let Some(ref bg_h) = vp.background_handle {
                        if !bg_h.is_empty() {
                            w.write_str(332, bg_h)?;
                        }
                    }
                    if let Some(ref vs_h) = vp.visual_style_handle {
                        if !vs_h.is_empty() {
                            w.write_str(348, vs_h)?;
                        }
                    }
                    if let Some(dl_on) = vp.default_lighting_on {
                        w.write_bool(292, dl_on)?;
                    }
                    if let Some(dl_type) = vp.default_lighting_type {
                        w.write_i16(282, dl_type)?;
                    }
                    if let Some(b) = vp.brightness {
                        w.write_f64(141, b)?;
                    }
                    if let Some(c) = vp.contrast {
                        w.write_f64(142, c)?;
                    }
                    if let Some(ambient) = vp.ambient_light_color {
                        w.write_i16(63, ambient.index)?;
                        if ambient.use_true_color {
                            w.write_i32(421, ambient.to_true_color())?;
                        }
                    }
                    if let Some(ref cname) = vp.ambient_light_color_name {
                        if !cname.is_empty() {
                            w.write_str(431, cname)?;
                        }
                    }
                    if let Some(ref sun_h) = vp.sun {
                        if !sun_h.is_empty() {
                            w.write_str(361, sun_h)?;
                        }
                    }
                }
                Self::write_xdata(&vp.common.object, w)?;
            }
            EntityObject::Tolerance(t) => {
                w.write_str(0, DxfObjectCode::TOLERANCE)?;
                Self::write_entity_common(&t.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::TOLERANCE)?;
                w.write_str(3, &t.style)?;
                w.write_f64(10, t.position.x)?;
                w.write_f64(20, t.position.y)?;
                w.write_f64(30, t.position.z)?;
                let rep = t.to_string_representation();
                w.write_str(1, &rep)?;
                Self::write_normal(t.common.normal, w)?;
                let rad = t.rotation * MathHelper::DEG_TO_RAD;
                let x_dir = MathHelper::transform_3d(
                    crate::vector3::Vector3::new(rad.cos(), rad.sin(), 0.0),
                    t.common.normal,
                    CoordinateSystem::Object,
                    CoordinateSystem::World,
                );
                w.write_f64(11, x_dir.x)?;
                w.write_f64(21, x_dir.y)?;
                w.write_f64(31, x_dir.z)?;
                let mut effective_overrides = t.style_overrides.clone();
                if t.text_height > 0.0 {
                    if let Some(ov) = effective_overrides
                        .iter_mut()
                        .find(|o| o.override_type == DimensionStyleOverrideType::TextHeight)
                    {
                        ov.value = DimensionStyleOverrideValue::Float64(t.text_height);
                    } else {
                        effective_overrides.push(DimensionStyleOverride {
                            override_type: DimensionStyleOverrideType::TextHeight,
                            value: DimensionStyleOverrideValue::Float64(t.text_height),
                        });
                    }
                }
                Self::write_xdata_excluding(&t.common.object, &["ACAD"], w)?;
                Self::write_dimension_style_overrides(
                    doc,
                    &t.common.object,
                    &effective_overrides,
                    w,
                )?;
            }
            EntityObject::Shape(s) => {
                w.write_str(0, DxfObjectCode::SHAPE)?;
                Self::write_entity_common(&s.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::SHAPE)?;
                if !MathHelper::is_zero(s.thickness) {
                    w.write_f64(39, s.thickness)?;
                }
                let ocs = MathHelper::transform_3d(
                    s.position,
                    s.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, ocs.z)?;
                w.write_f64(40, s.size)?;
                w.write_str(2, &s.name)?;
                w.write_f64(50, s.rotation)?;
                w.write_f64(41, s.width_factor)?;
                w.write_f64(51, s.oblique_angle)?;
                Self::write_normal(s.common.normal, w)?;
                Self::write_xdata(&s.common.object, w)?;
            }
            EntityObject::Image(img) => {
                w.write_str(0, DxfObjectCode::IMAGE)?;
                Self::write_entity_common(&img.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::RASTER_IMAGE)?;
                w.write_i32(90, 0)?;
                w.write_f64(10, img.position.x)?;
                w.write_f64(20, img.position.y)?;
                w.write_f64(30, img.position.z)?;
                let size_x = if img.image_size.x > 1e-9 {
                    img.image_size.x
                } else if img.width > 1e-9 {
                    img.width
                } else {
                    1.0
                };
                let size_y = if img.image_size.y > 1e-9 {
                    img.image_size.y
                } else if img.height > 1e-9 {
                    img.height
                } else {
                    1.0
                };
                let rad = img.rotation * MathHelper::DEG_TO_RAD;
                let u_ocs = crate::vector3::Vector3::new(rad.cos(), rad.sin(), 0.0)
                    * (img.width / size_x);
                let v_ocs = crate::vector3::Vector3::new(-rad.sin(), rad.cos(), 0.0)
                    * (img.height / size_y);
                let u_wcs = MathHelper::transform_3d(
                    u_ocs,
                    img.common.normal,
                    CoordinateSystem::Object,
                    CoordinateSystem::World,
                );
                let v_wcs = MathHelper::transform_3d(
                    v_ocs,
                    img.common.normal,
                    CoordinateSystem::Object,
                    CoordinateSystem::World,
                );
                w.write_f64(11, u_wcs.x)?;
                w.write_f64(21, u_wcs.y)?;
                w.write_f64(31, u_wcs.z)?;
                w.write_f64(12, v_wcs.x)?;
                w.write_f64(22, v_wcs.y)?;
                w.write_f64(32, v_wcs.z)?;
                w.write_f64(13, size_x)?;
                w.write_f64(23, size_y)?;
                let def_h = img
                    .definition_handle
                    .as_deref()
                    .filter(|h| !h.is_empty())
                    .or_else(|| {
                        doc.image_definitions
                            .get(&img.definition_name)
                            .and_then(|d| d.table.object.handle.as_deref())
                    });
                if let Some(h) = def_h {
                    w.write_str(340, h)?;
                }
                w.write_i16(70, img.display_options.bits())?;
                w.write_i16(280, i16::from(img.clipping))?;
                w.write_i16(281, img.brightness)?;
                w.write_i16(282, img.contrast)?;
                w.write_i16(283, img.fade)?;
                let reactor_h = img
                    .common
                    .handle()
                    .and_then(|ih| image_reactor_map.get(&ih.trim().to_ascii_uppercase()))
                    .map(String::as_str)
                    .or_else(|| {
                        img.reactor_handle
                            .as_deref()
                            .filter(|rh| !rh.trim().is_empty())
                    });
                if let Some(rh) = reactor_h {
                    w.write_str(360, rh)?;
                }
                if let Some(ref cb) = img.clipping_boundary {
                    w.write_i16(71, cb.boundary_type as i16)?;
                    let is_poly = cb.boundary_type
                        == crate::clipping_boundary_type::ClippingBoundaryType::Polygonal;
                    let repeat_first = is_poly && cb.vertexes.len() >= 3;
                    let count = cb.vertexes.len() + usize::from(repeat_first);
                    w.write_i32(91, count as i32)?;
                    for pt in &cb.vertexes {
                        w.write_f64(14, pt.x - 0.5)?;
                        w.write_f64(24, size_y - 0.5 - pt.y)?;
                    }
                    if repeat_first {
                        let first = cb.vertexes[0];
                        w.write_f64(14, first.x - 0.5)?;
                        w.write_f64(24, size_y - 0.5 - first.y)?;
                    }
                } else {
                    w.write_i16(71, 1)?;
                    w.write_i32(91, 2)?;
                    w.write_f64(14, -0.5)?;
                    w.write_f64(24, -0.5)?;
                    w.write_f64(14, size_x - 0.5)?;
                    w.write_f64(24, size_y - 0.5)?;
                }
                if version >= DxfVersion::AutoCad2010 || img.clip_mode_inverted {
                    w.write_bool(290, img.clip_mode_inverted)?;
                }
                Self::write_xdata(&img.common.object, w)?;
            }
            EntityObject::Underlay(u) => {
                w.write_str(0, u.underlay_type.entity_code())?;
                Self::write_entity_common(&u.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::UNDERLAY)?;
                let def_h = u
                    .definition_handle
                    .as_deref()
                    .filter(|h| !h.is_empty())
                    .or_else(|| {
                        let table = match u.underlay_type {
                            UnderlayType::DGN => &doc.underlay_dgn_definitions,
                            UnderlayType::DWF => &doc.underlay_dwf_definitions,
                            UnderlayType::PDF => &doc.underlay_pdf_definitions,
                        };
                        table
                            .get(&u.definition_name)
                            .and_then(|d| d.table.object.handle.as_deref())
                    });
                if let Some(h) = def_h {
                    w.write_str(340, h)?;
                }
                let ocs_pos = MathHelper::transform_3d(
                    u.position,
                    u.common.normal,
                    CoordinateSystem::World,
                    CoordinateSystem::Object,
                );
                w.write_f64(10, ocs_pos.x)?;
                w.write_f64(20, ocs_pos.y)?;
                w.write_f64(30, ocs_pos.z)?;
                w.write_f64(41, u.scale.x)?;
                w.write_f64(42, u.scale.y)?;
                w.write_f64(43, u.scale_z_value)?;
                w.write_f64(50, u.rotation)?;
                Self::write_normal(u.common.normal, w)?;
                w.write_i16(280, u.display_options.bits())?;
                w.write_i16(281, u.contrast)?;
                w.write_i16(282, u.fade)?;
                if let Some(ref cb) = u.clipping_boundary {
                    for pt in &cb.vertexes {
                        w.write_f64(11, pt.x)?;
                        w.write_f64(21, pt.y)?;
                    }
                }
                Self::write_xdata(&u.common.object, w)?;
            }
            EntityObject::Wipeout(wp) => {
                w.write_str(0, DxfObjectCode::WIPEOUT)?;
                Self::write_entity_common(&wp.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::WIPEOUT)?;
                w.write_i32(90, 0)?;
                let (min_x, min_y, max_x, max_y) = if wp.clipping_boundary.vertexes.is_empty() {
                    (0.0, 0.0, 1.0, 1.0)
                } else {
                    let mut x0 = f64::INFINITY;
                    let mut y0 = f64::INFINITY;
                    let mut x1 = f64::NEG_INFINITY;
                    let mut y1 = f64::NEG_INFINITY;
                    for pt in &wp.clipping_boundary.vertexes {
                        if pt.x < x0 { x0 = pt.x; }
                        if pt.y < y0 { y0 = pt.y; }
                        if pt.x > x1 { x1 = pt.x; }
                        if pt.y > y1 { y1 = pt.y; }
                    }
                    (x0, y0, x1, y1)
                };
                let span_x = (max_x - min_x).abs().max(1e-6);
                let span_y = (max_y - min_y).abs().max(1e-6);
                let origin_wcs = MathHelper::transform_ocs_to_wcs(
                    crate::vector2::Vector2::new(min_x, min_y),
                    wp.common.normal,
                    wp.elevation,
                );
                let u_wcs = MathHelper::transform_ocs_to_wcs(
                    crate::vector2::Vector2::new(span_x, 0.0),
                    wp.common.normal,
                    0.0,
                );
                let v_wcs = MathHelper::transform_ocs_to_wcs(
                    crate::vector2::Vector2::new(0.0, span_y),
                    wp.common.normal,
                    0.0,
                );
                w.write_f64(10, origin_wcs.x)?;
                w.write_f64(20, origin_wcs.y)?;
                w.write_f64(30, origin_wcs.z)?;
                w.write_f64(11, u_wcs.x)?;
                w.write_f64(21, u_wcs.y)?;
                w.write_f64(31, u_wcs.z)?;
                w.write_f64(12, v_wcs.x)?;
                w.write_f64(22, v_wcs.y)?;
                w.write_f64(32, v_wcs.z)?;
                w.write_f64(13, 1.0)?;
                w.write_f64(23, 1.0)?;
                w.write_i16(70, wp.display_options.bits())?;
                w.write_i16(280, i16::from(wp.clipping))?;
                w.write_i16(281, wp.brightness)?;
                w.write_i16(282, wp.contrast)?;
                w.write_i16(283, wp.fade)?;
                w.write_i16(71, wp.clipping_boundary.boundary_type as i16)?;
                let is_poly = wp.clipping_boundary.boundary_type
                    == crate::clipping_boundary_type::ClippingBoundaryType::Polygonal;
                let repeat_first = is_poly && wp.clipping_boundary.vertexes.len() >= 3;
                let count = wp.clipping_boundary.vertexes.len() + usize::from(repeat_first);
                w.write_i32(91, count as i32)?;
                for v in &wp.clipping_boundary.vertexes {
                    w.write_f64(14, (v.x - min_x) / span_x - 0.5)?;
                    w.write_f64(24, 0.5 - (v.y - min_y) / span_y)?;
                }
                if repeat_first {
                    let first = wp.clipping_boundary.vertexes[0];
                    w.write_f64(14, (first.x - min_x) / span_x - 0.5)?;
                    w.write_f64(24, 0.5 - (first.y - min_y) / span_y)?;
                }
                if version >= DxfVersion::AutoCad2010 || wp.clip_mode_inverted {
                    w.write_bool(290, wp.clip_mode_inverted)?;
                }
                Self::write_xdata(&wp.common.object, w)?;
            }
            EntityObject::Helix(hx) => {
                w.write_str(0, DxfObjectCode::HELIX)?;
                Self::write_entity_common(&hx.common, owner, force_paper_space, version, w)?;
                // DXF HELIX embeds AcDbSpline before AcDbHelix
                let generated;
                let sp = match hx.spline.as_ref() {
                    Some(existing) => existing,
                    None => {
                        generated = hx.to_spline(0);
                        &generated
                    }
                };
                w.write_str(100, SubclassMarker::SPLINE)?;
                let is_planar =
                    sp.has_planar_normal || sp.flags.contains(SplineTypeFlags::PLANAR);
                if is_planar {
                    w.write_f64(210, sp.common.normal.x)?;
                    w.write_f64(220, sp.common.normal.y)?;
                    w.write_f64(230, sp.common.normal.z)?;
                }
                let has_non_unit_weight = sp.weights.iter().any(|&wt| (wt - 1.0).abs() > 1e-12);
                let is_rational =
                    has_non_unit_weight || sp.flags.contains(SplineTypeFlags::RATIONAL);
                let mut out_flags = sp.flags;
                if is_planar {
                    out_flags |= SplineTypeFlags::PLANAR;
                } else {
                    out_flags.remove(SplineTypeFlags::PLANAR);
                }
                if is_rational {
                    out_flags |= SplineTypeFlags::RATIONAL;
                } else {
                    out_flags.remove(SplineTypeFlags::RATIONAL);
                }
                if sp.creation_method == SplineCreationMethod::FitPoints
                    || (!sp.fit_points.is_empty() && sp.control_points.is_empty())
                {
                    out_flags |= SplineTypeFlags::FIT_POINT_CREATION_METHOD;
                    out_flags.remove(
                        SplineTypeFlags::FIT_CHORD
                            | SplineTypeFlags::FIT_SQRT_CHORD
                            | SplineTypeFlags::FIT_UNIFORM
                            | SplineTypeFlags::FIT_CUSTOM,
                    );
                    out_flags |= match sp.knot_parameterization {
                        SplineKnotParameterization::FitChord => SplineTypeFlags::FIT_CHORD,
                        SplineKnotParameterization::FitSqrtChord => SplineTypeFlags::FIT_SQRT_CHORD,
                        SplineKnotParameterization::FitUniform => SplineTypeFlags::FIT_UNIFORM,
                        SplineKnotParameterization::FitCustom => SplineTypeFlags::FIT_CUSTOM,
                    };
                }
                w.write_i16(70, out_flags.bits())?;
                w.write_i16(71, sp.degree)?;
                let max_i16 = i16::MAX as usize;
                let counts_fit = sp.knots.len() <= max_i16
                    && sp.control_points.len() <= max_i16
                    && sp.fit_points.len() <= max_i16;
                match doc.spline_count_policy {
                    crate::DxfSplineCountPolicy::LegacyOmit => {}
                    crate::DxfSplineCountPolicy::WhenRepresentable => {
                        if counts_fit {
                            w.write_i16(72, sp.knots.len() as i16)?;
                            w.write_i16(73, sp.control_points.len() as i16)?;
                            w.write_i16(74, sp.fit_points.len() as i16)?;
                        }
                    }
                    crate::DxfSplineCountPolicy::RequireRepresentable => {
                        if !counts_fit {
                            return Err(crate::error::DxfError::InvalidValue(
                                "HELIX spline knot/control/fit counts exceed DXF 16-bit signed limit."
                                    .to_string(),
                            ));
                        }
                        w.write_i16(72, sp.knots.len() as i16)?;
                        w.write_i16(73, sp.control_points.len() as i16)?;
                        w.write_i16(74, sp.fit_points.len() as i16)?;
                    }
                }
                w.write_f64(42, sp.knot_tolerance)?;
                w.write_f64(43, sp.control_point_tolerance)?;
                w.write_f64(44, sp.fit_tolerance)?;
                if let Some(st) = sp.start_tangent {
                    w.write_f64(12, st.x)?;
                    w.write_f64(22, st.y)?;
                    w.write_f64(32, st.z)?;
                }
                if let Some(et) = sp.end_tangent {
                    w.write_f64(13, et.x)?;
                    w.write_f64(23, et.y)?;
                    w.write_f64(33, et.z)?;
                }
                for &k in &sp.knots {
                    w.write_f64(40, k)?;
                }
                if is_rational {
                    for &wt in &sp.weights {
                        w.write_f64(41, wt)?;
                    }
                }
                for p in &sp.control_points {
                    w.write_f64(10, p.x)?;
                    w.write_f64(20, p.y)?;
                    w.write_f64(30, p.z)?;
                }
                for p in &sp.fit_points {
                    w.write_f64(11, p.x)?;
                    w.write_f64(21, p.y)?;
                    w.write_f64(31, p.z)?;
                }
                w.write_str(100, SubclassMarker::HELIX)?;
                w.write_i32(90, hx.major_release_number)?;
                w.write_i32(91, hx.maintenance_release_number)?;
                w.write_f64(10, hx.axis_base_point.x)?;
                w.write_f64(20, hx.axis_base_point.y)?;
                w.write_f64(30, hx.axis_base_point.z)?;
                w.write_f64(11, hx.start_point.x)?;
                w.write_f64(21, hx.start_point.y)?;
                w.write_f64(31, hx.start_point.z)?;
                w.write_f64(12, hx.axis_vector.x)?;
                w.write_f64(22, hx.axis_vector.y)?;
                w.write_f64(32, hx.axis_vector.z)?;
                w.write_f64(40, hx.radius)?;
                w.write_f64(41, hx.turns)?;
                w.write_f64(42, hx.turn_height)?;
                w.write_bool(290, hx.handedness)?;
                w.write_i16(280, hx.constrain)?;
                Self::write_xdata(&hx.common.object, w)?;
            }
            EntityObject::Solid3D(s) => {
                w.write_str(0, DxfObjectCode::SOLID_3D)?;
                Self::write_entity_common(&s.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MODELER_GEOMETRY)?;
                w.write_i16(70, s.acis.modeler_format_version)?;
                for chunk in s.acis.encoded_sat_chunks() {
                    w.write_str(chunk.group_code, &chunk.text)?;
                }
                if let Some(h) = &s.history_handle {
                    w.write_str(100, SubclassMarker::SOLID_3D)?;
                    w.write_str(350, h)?;
                }
                Self::write_xdata(&s.common.object, w)?;
            }
            EntityObject::Body(b) => {
                w.write_str(0, DxfObjectCode::BODY)?;
                Self::write_entity_common(&b.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MODELER_GEOMETRY)?;
                w.write_i16(70, b.acis.modeler_format_version)?;
                for chunk in b.acis.encoded_sat_chunks() {
                    w.write_str(chunk.group_code, &chunk.text)?;
                }
                Self::write_xdata(&b.common.object, w)?;
            }
            EntityObject::Region(r) => {
                w.write_str(0, DxfObjectCode::REGION)?;
                Self::write_entity_common(&r.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::MODELER_GEOMETRY)?;
                w.write_i16(70, r.acis.modeler_format_version)?;
                for chunk in r.acis.encoded_sat_chunks() {
                    w.write_str(chunk.group_code, &chunk.text)?;
                }
                Self::write_xdata(&r.common.object, w)?;
            }
            EntityObject::Table(t) => {
                w.write_str(0, DxfObjectCode::ACAD_TABLE)?;
                Self::write_entity_common(&t.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::INSERT)?;
                if !t.block_name.is_empty() { w.write_str(2, &t.block_name)?; }
                w.write_f64(10, t.insertion_point.x)?;
                w.write_f64(20, t.insertion_point.y)?;
                w.write_f64(30, t.insertion_point.z)?;
                Self::write_normal(t.common.normal, w)?;
                w.write_str(100, "AcDbTable")?;
                w.write_i16(280, 0)?;
                if !t.table_style.is_empty() {
                    if let Some(ts_h) = doc
                        .table_styles
                        .get(&t.table_style)
                        .and_then(|ts| ts.handle())
                    {
                        w.write_str(342, ts_h)?;
                    } else if t.table_style.bytes().all(|b| b.is_ascii_hexdigit()) {
                        w.write_str(342, &t.table_style)?;
                    }
                }
                if let Some(bc) = t
                    .backing_content
                    .as_deref()
                    .or(t.stored_backing_content.as_deref())
                    .filter(|s| !s.trim().is_empty())
                {
                    w.write_str(343, bc)?;
                }
                w.write_f64(11, t.horizontal_direction.x)?;
                w.write_f64(21, t.horizontal_direction.y)?;
                w.write_f64(31, t.horizontal_direction.z)?;
                w.write_i32(91, t.row_count as i32)?;
                w.write_i32(92, t.column_count as i32)?;
                for &rh in &t.row_heights { w.write_f64(141, rh)?; }
                for &cw in &t.column_widths { w.write_f64(142, cw)?; }
                for cell in &t.cells {
                    w.write_i16(171, cell.cell_type)?;
                    if cell.stored_flags != 0 {
                        w.write_i16(172, cell.stored_flags as i16)?;
                    }
                    if cell.cell_type == 2 {
                        if let Some(ref bn) = cell.block_name {
                            if let Some(bh) = doc
                                .blocks
                                .get(bn)
                                .and_then(|b| b.record.object.handle.as_deref())
                            {
                                w.write_str(340, bh)?;
                            } else if !bn.is_empty()
                                && bn.bytes().all(|b| b.is_ascii_hexdigit())
                            {
                                w.write_str(340, bn)?;
                            }
                        }
                    }
                    if let Some(ref fh) = cell.field_handle {
                        if !fh.trim().is_empty() {
                            w.write_str(344, fh)?;
                        }
                    }
                    if cell.text.chars().count() <= 250 {
                        w.write_str(1, &cell.text)?;
                    } else {
                        let chars: Vec<char> = cell.text.chars().collect();
                        let chunk_count = chars.len().div_ceil(250);
                        for (ci, chunk) in chars.chunks(250).enumerate() {
                            let s: String = chunk.iter().collect();
                            let code = if ci + 1 < chunk_count { 303 } else { 1 };
                            w.write_str(code, &s)?;
                        }
                    }
                    for (code, val) in &cell.tags {
                        Self::write_typed_raw_tag(*code as i16, val, w)?;
                    }
                }
                Self::write_xdata(&t.common.object, w)?;
            }
            EntityObject::MultiLeader(ml) => {
                w.write_str(0, DxfObjectCode::MULTILEADER)?;
                Self::write_entity_common(&ml.common, owner, force_paper_space, version, w)?;
                w.write_str(100, "AcDbMLeader")?;
                w.write_i16(270, ml.version)?;
                w.write_str(300, "CONTEXT_DATA{")?;
                w.write_f64(40, ml.content_scale)?;
                w.write_f64(10, ml.content_base_point.x)?;
                w.write_f64(20, ml.content_base_point.y)?;
                w.write_f64(30, ml.content_base_point.z)?;
                w.write_f64(41, ml.text_height)?;
                let has_mtext = ml.content_type == MLeaderContentType::MText;
                let has_block = ml.content_type == MLeaderContentType::Block;
                w.write_bool(290, has_mtext)?;
                if has_mtext {
                    if ml.text.chars().count() <= 250 {
                        w.write_str(304, &ml.text)?;
                    } else {
                        let chars: Vec<char> = ml.text.chars().collect();
                        for chunk in chars.chunks(250) {
                            let s: String = chunk.iter().collect();
                            w.write_str(304, &s)?;
                        }
                    }
                    if let Some(ref tsh) = ml.text_style_handle {
                        if !tsh.is_empty() {
                            w.write_str(340, tsh)?;
                        }
                    } else if let Some(tsh) = doc.text_styles.get(&ml.text_style).and_then(|s| s.handle()) {
                        w.write_str(340, tsh)?;
                    }
                    w.write_f64(12, ml.text_location.x)?;
                    w.write_f64(22, ml.text_location.y)?;
                    w.write_f64(32, ml.text_location.z)?;
                    w.write_f64(13, ml.text_direction.x)?;
                    w.write_f64(23, ml.text_direction.y)?;
                    w.write_f64(33, ml.text_direction.z)?;
                    w.write_f64(42, ml.text_rotation)?;
                    w.write_f64(43, ml.text_width)?;
                    w.write_i16(171, ml.text_attachment)?;
                    w.write_i16(172, ml.text_flow_direction)?;
                    w.write_i32(90, Self::encode_ac_cm_entity_color(ml.text_color))?;
                    w.write_bool(291, ml.use_background_fill)?;
                    w.write_bool(292, ml.use_background_mask_fill)?;
                    if let Some(bg_col) = ml.background_fill_color {
                        w.write_i32(91, Self::encode_ac_cm_entity_color(bg_col))?;
                    }
                    if ml.background_transparency != 0 {
                        w.write_i32(92, ml.background_transparency)?;
                    }
                    if (ml.background_scale_factor - 1.5).abs() > 1e-12
                        || ml.use_background_fill
                        || ml.use_background_mask_fill
                    {
                        w.write_f64(141, ml.background_scale_factor)?;
                    }
                }
                w.write_bool(296, has_block)?;
                if has_block {
                    let bh = ml.block_handle.as_deref().or_else(|| {
                        ml.block_name
                            .as_deref()
                            .and_then(|bn| doc.blocks.get(bn))
                            .and_then(|b| b.record.object.handle.as_deref())
                    });
                    if let Some(h) = bh {
                        if !h.is_empty() {
                            w.write_str(344, h)?;
                        }
                    }
                    w.write_f64(15, ml.block_position.x)?;
                    w.write_f64(25, ml.block_position.y)?;
                    w.write_f64(35, ml.block_position.z)?;
                    w.write_f64(16, ml.block_scale.x)?;
                    w.write_f64(26, ml.block_scale.y)?;
                    w.write_f64(36, ml.block_scale.z)?;
                    w.write_f64(46, ml.block_rotation)?;
                    w.write_i32(93, Self::encode_ac_cm_entity_color(ml.block_color))?;
                    for &m in ml.block_transform.iter().take(16) {
                        w.write_f64(47, m)?;
                    }
                }
                for node in &ml.leaders {
                    w.write_str(302, "LEADER{")?;
                    w.write_bool(290, node.has_last_leader_line_point)?;
                    w.write_bool(291, node.has_dogleg_vector)?;
                    w.write_f64(10, node.last_leader_line_point.x)?;
                    w.write_f64(20, node.last_leader_line_point.y)?;
                    w.write_f64(30, node.last_leader_line_point.z)?;
                    w.write_f64(11, node.dogleg_vector.x)?;
                    w.write_f64(21, node.dogleg_vector.y)?;
                    w.write_f64(31, node.dogleg_vector.z)?;
                    w.write_i32(90, node.index)?;
                    w.write_f64(40, node.dogleg_length)?;
                    for line in &node.leader_lines {
                        w.write_str(304, "LEADER_LINE{")?;
                        for pt in &line.points {
                            w.write_f64(10, pt.x)?;
                            w.write_f64(20, pt.y)?;
                            w.write_f64(30, pt.z)?;
                        }
                        w.write_i32(91, line.index)?;
                        w.write_str(305, "}")?;
                    }
                    w.write_str(303, "}")?;
                }
                w.write_str(301, "}")?;
                let style_h = ml.style_handle.as_deref().or_else(|| {
                    doc.mleader_styles
                        .get(&ml.style_name)
                        .and_then(|s| s.handle())
                });
                if let Some(sh) = style_h {
                    if !sh.is_empty() {
                        w.write_str(340, sh)?;
                    }
                }
                w.write_i16(170, ml.leader_line_type)?;
                w.write_i32(91, Self::encode_ac_cm_entity_color(ml.leader_line_color))?;
                if let Some(ref lth) = ml.leader_linetype_handle {
                    if !lth.is_empty() {
                        w.write_str(341, lth)?;
                    }
                }
                w.write_i16(171, ml.leader_line_weight.as_i16())?;
                w.write_bool(290, ml.enable_landing)?;
                w.write_bool(291, ml.enable_dogleg)?;
                if let Some(dl) = ml.dogleg_length {
                    w.write_f64(41, dl)?;
                }
                if let Some(ref ahh) = ml.arrowhead_handle {
                    if !ahh.is_empty() {
                        w.write_str(342, ahh)?;
                    }
                }
                w.write_f64(42, ml.arrowhead_size)?;
                w.write_i16(172, ml.content_type as i16)?;
                if let Some(v) = ml.text_left_attachment {
                    w.write_i16(173, v)?;
                }
                if let Some(v) = ml.text_angle_type {
                    w.write_i16(175, v)?;
                }
                if let Some(v) = ml.text_alignment {
                    w.write_i16(176, v)?;
                }
                if let Some(v) = ml.block_connection_type {
                    w.write_i16(177, v)?;
                }
                if let Some(v) = ml.text_right_attachment {
                    w.write_i16(174, v)?;
                }
                if let Some(v) = ml.text_attachment_direction {
                    w.write_i16(178, v)?;
                }
                if let Some(es) = ml.entity_scale {
                    w.write_f64(40, es)?;
                }
                if let Some(lg) = ml.landing_gap {
                    w.write_f64(45, lg)?;
                }
                if ml.override_flags != 0 {
                    w.write_i32(95, ml.override_flags)?;
                }
                if let Some(v) = ml.attachment_direction_271 {
                    w.write_i16(271, v)?;
                }
                if let Some(v) = ml.bottom_attachment_272 {
                    w.write_i16(272, v)?;
                }
                if let Some(v) = ml.top_attachment_273 {
                    w.write_i16(273, v)?;
                }
                for ah in &ml.arrow_heads {
                    w.write_i32(94, ah.index)?;
                    w.write_str(345, &ah.block_handle)?;
                }
                for ba in &ml.block_attributes {
                    w.write_str(330, &ba.attribute_definition_handle)?;
                    w.write_i16(177, ba.index)?;
                    w.write_f64(44, ba.width)?;
                    w.write_str(302, &ba.text)?;
                }
                Self::write_xdata(&ml.common.object, w)?;
            }
            EntityObject::Light(l) => {
                w.write_str(0, DxfObjectCode::LIGHT)?;
                Self::write_entity_common(&l.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::LIGHT)?;
                w.write_i32(90, l.version_number)?;
                w.write_str(1, &l.name)?;
                w.write_i16(70, l.light_type as i16)?;
                w.write_bool(290, l.status)?;
                w.write_bool(291, l.plot_glyph)?;
                w.write_f64(40, l.intensity)?;
                w.write_f64(10, l.position.x)?;
                w.write_f64(20, l.position.y)?;
                w.write_f64(30, l.position.z)?;
                w.write_f64(11, l.target.x)?;
                w.write_f64(21, l.target.y)?;
                w.write_f64(31, l.target.z)?;
                w.write_i16(72, l.attenuation_type)?;
                w.write_bool(292, l.use_attenuation_limits)?;
                w.write_f64(41, l.attenuation_start_limit)?;
                w.write_f64(42, l.attenuation_end_limit)?;
                w.write_f64(50, l.hotspot_angle)?;
                w.write_f64(51, l.falloff_angle)?;
                w.write_bool(293, l.cast_shadows)?;
                w.write_i16(73, l.shadow_type as i16)?;
                w.write_i16(280, l.shadow_map_size)?;
                w.write_i16(281, l.shadow_map_softness)?;
                Self::write_xdata(&l.common.object, w)?;
            }
            EntityObject::Ole2Frame(f) => {
                w.write_str(0, DxfObjectCode::OLE2_FRAME)?;
                Self::write_entity_common(&f.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::OLE2_FRAME)?;
                w.write_i16(70, f.ole_version)?;
                w.write_str(3, &f.ole_client_type)?;
                w.write_f64(10, f.upper_left_corner.x)?;
                w.write_f64(20, f.upper_left_corner.y)?;
                w.write_f64(30, f.upper_left_corner.z)?;
                w.write_f64(11, f.lower_right_corner.x)?;
                w.write_f64(21, f.lower_right_corner.y)?;
                w.write_f64(31, f.lower_right_corner.z)?;
                w.write_i16(71, f.ole_object_type)?;
                w.write_i16(72, f.tile_mode)?;
                w.write_i32(90, f.binary_data.len() as i32)?;
                for chunk in f.binary_data.chunks(127) {
                    w.write_bytes(310, chunk)?;
                }
                w.write_str(1, "OLE")?;
                Self::write_xdata(&f.common.object, w)?;
            }
            EntityObject::OleFrame(f) => {
                w.write_str(0, DxfObjectCode::OLE_FRAME)?;
                Self::write_entity_common(&f.common, owner, force_paper_space, version, w)?;
                w.write_str(100, SubclassMarker::OLE_FRAME)?;
                w.write_i16(70, f.ole_version)?;
                w.write_i32(90, f.binary_data.len() as i32)?;
                for chunk in f.binary_data.chunks(127) {
                    w.write_bytes(310, chunk)?;
                }
                w.write_str(1, "OLE")?;
                Self::write_xdata(&f.common.object, w)?;
            }
            EntityObject::Section(s) => {
                w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
                Self::write_entity_common(&s.common, owner, force_paper_space, version, w)?;
                w.write_str(100, "AcDbSection")?;
                w.write_i32(90, s.state)?;
                w.write_i32(91, s.flags)?;
                w.write_str(1, &s.name)?;
                w.write_f64(10, s.vertical_direction.x)?;
                w.write_f64(20, s.vertical_direction.y)?;
                w.write_f64(30, s.vertical_direction.z)?;
                w.write_f64(40, s.top_height)?;
                w.write_f64(41, s.bottom_height)?;
                w.write_i16(70, s.indicator_transparency)?;
                w.write_i16(63, s.indicator_color.index)?;
                if let Some(nc) = s.native_indicator_color {
                    w.write_i32(421, nc)?;
                } else if s.indicator_color.use_true_color && version >= DxfVersion::AutoCad2004 {
                    w.write_i32(421, s.indicator_color.to_true_color())?;
                }
                if !s.indicator_color_name.is_empty() {
                    w.write_str(431, &s.indicator_color_name)?;
                }
                w.write_i32(92, s.vertices.len() as i32)?;
                for v in &s.vertices {
                    w.write_f64(11, v.x)?;
                    w.write_f64(21, v.y)?;
                    w.write_f64(31, v.z)?;
                }
                w.write_i32(93, s.back_line_vertices.len() as i32)?;
                for v in &s.back_line_vertices {
                    w.write_f64(12, v.x)?;
                    w.write_f64(22, v.y)?;
                    w.write_f64(32, v.z)?;
                }
                if let Some(ref gs) = s.geometry_settings {
                    if !gs.is_empty() {
                        w.write_str(360, gs)?;
                    }
                }
                Self::write_xdata(&s.common.object, w)?;
            }
            EntityObject::Opaque(o) => {
                w.write_str(0, &o.entity_name)?;
                for tag in &o.raw_tags {
                    Self::write_typed_raw_tag(tag.code, &tag.value, w)?;
                }
            }
        }
        Ok(())
    }

    fn write_typed_raw_tag(
        code: i16,
        value: &str,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        if code == 999 && w.is_binary() {
            return Ok(());
        }
        match crate::io::dxf_group_code::DxfGroupCode::try_get_value_type(code) {
            Some(crate::io::dxf_group_code::DxfTagValueType::Double) => {
                let v = match value.trim().parse::<f64>() {
                    Ok(n) if n.is_finite() => n,
                    _ => 0.0,
                };
                w.write_f64(code, v)?;
            }
            Some(crate::io::dxf_group_code::DxfTagValueType::Int16) => {
                let v = value.trim().parse::<i16>().unwrap_or(0);
                w.write_i16(code, v)?;
            }
            Some(crate::io::dxf_group_code::DxfTagValueType::Int32) => {
                let v = value.trim().parse::<i32>().unwrap_or(0);
                w.write_i32(code, v)?;
            }
            Some(crate::io::dxf_group_code::DxfTagValueType::Int64) => {
                let v = value.trim().parse::<i64>().unwrap_or(0);
                w.write_i64(code, v)?;
            }
            Some(crate::io::dxf_group_code::DxfTagValueType::Boolean) => {
                let trimmed = value.trim();
                let v = trimmed == "1" || trimmed.eq_ignore_ascii_case("true");
                w.write_bool(code, v)?;
            }
            Some(crate::io::dxf_group_code::DxfTagValueType::BinaryData) => {
                let bytes = crate::io::code_value_reader::decode_hex(value.trim())
                    .unwrap_or_default();
                if bytes.is_empty() {
                    w.write_bytes(code, &[])?;
                } else {
                    for chunk in bytes.chunks(127) {
                        w.write_bytes(code, chunk)?;
                    }
                }
            }
            Some(
                crate::io::dxf_group_code::DxfTagValueType::String
                | crate::io::dxf_group_code::DxfTagValueType::Handle,
            ) => {
                w.write_str(code, value)?;
            }
            None => {
                if !w.is_binary() {
                    w.write_str(code, value)?;
                }
            }
        }
        Ok(())
    }

    fn write_dimension_style_overrides(
        doc: &DxfDocument,
        xdata_obj: &DxfObject,
        overrides: &[DimensionStyleOverride],
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        let existing_acad = xdata_obj
            .x_data
            .values()
            .find(|x| x.application_registry.eq_ignore_ascii_case("ACAD"));
        let remaining_acad: Vec<crate::x_data_record::XDataRecord> = match existing_acad {
            Some(acad) if !overrides.is_empty() => Self::strip_dstyle_records(&acad.x_data_record),
            Some(acad) => acad.x_data_record.clone(),
            None => Vec::new(),
        };
        if remaining_acad.is_empty() && overrides.is_empty() {
            return Ok(());
        }

        use DimensionStyleOverrideType as T;
        use DimensionStyleOverrideValue as V;

        w.write_str(1001, "ACAD")?;
        if !remaining_acad.is_empty() {
            Self::write_xdata_records(&remaining_acad, w)?;
        }
        if overrides.is_empty() {
            return Ok(());
        }
        w.write_str(1000, "DSTYLE")?;
        w.write_str(1002, "{")?;

        // Combine multi-flag bitfields and prefix/suffix pairs cleanly before emitting individual overrides.
        let mut dim_prefix: Option<&str> = None;
        let mut dim_suffix: Option<&str> = None;
        let mut alt_prefix: Option<&str> = None;
        let mut alt_suffix: Option<&str> = None;
        let mut has_dimzin = false;
        let mut dimzin_zf = true;
        let mut dimzin_zi = true;
        let mut dimzin_lead = false;
        let mut dimzin_trail = false;
        let mut has_dimazin = false;
        let mut dimazin_lead = false;
        let mut dimazin_trail = false;
        let mut has_dimtzin = false;
        let mut dimtzin_zf = true;
        let mut dimtzin_zi = true;
        let mut dimtzin_lead = false;
        let mut dimtzin_trail = false;
        let mut has_dimaltz = false;
        let mut dimaltz_zf = true;
        let mut dimaltz_zi = true;
        let mut dimaltz_lead = false;
        let mut dimaltz_trail = false;
        let mut has_dimalttz = false;
        let mut dimalttz_zf = true;
        let mut dimalttz_zi = true;
        let mut dimalttz_lead = false;
        let mut dimalttz_trail = false;
        let mut arrow1: Option<Option<&str>> = None;
        let mut arrow2: Option<Option<&str>> = None;
        let mut has_basic_tol = false;
        let mut explicit_text_offset: Option<f64> = None;
        let mut alt_units_length: Option<crate::units::LinearUnitType> = None;
        let mut alt_units_stacked: Option<bool> = None;

        for ov in overrides {
            match (&ov.override_type, &ov.value) {
                (T::DimPrefix, V::String(s)) => dim_prefix = Some(s.as_str()),
                (T::DimSuffix, V::String(s)) => dim_suffix = Some(s.as_str()),
                (T::AltUnitsPrefix, V::String(s)) => alt_prefix = Some(s.as_str()),
                (T::AltUnitsSuffix, V::String(s)) => alt_suffix = Some(s.as_str()),
                (T::SuppressZeroFeet, V::Bool(v)) => { has_dimzin = true; dimzin_zf = *v; }
                (T::SuppressZeroInches, V::Bool(v)) => { has_dimzin = true; dimzin_zi = *v; }
                (T::SuppressLinearLeadingZeros, V::Bool(v)) => { has_dimzin = true; dimzin_lead = *v; }
                (T::SuppressLinearTrailingZeros, V::Bool(v)) => { has_dimzin = true; dimzin_trail = *v; }
                (T::SuppressAngularLeadingZeros, V::Bool(v)) => { has_dimazin = true; dimazin_lead = *v; }
                (T::SuppressAngularTrailingZeros, V::Bool(v)) => { has_dimazin = true; dimazin_trail = *v; }
                (T::TolerancesSuppressZeroFeet, V::Bool(v)) => { has_dimtzin = true; dimtzin_zf = *v; }
                (T::TolerancesSuppressZeroInches, V::Bool(v)) => { has_dimtzin = true; dimtzin_zi = *v; }
                (T::TolerancesSuppressLinearLeadingZeros, V::Bool(v)) => { has_dimtzin = true; dimtzin_lead = *v; }
                (T::TolerancesSuppressLinearTrailingZeros, V::Bool(v)) => { has_dimtzin = true; dimtzin_trail = *v; }
                (T::AltUnitsSuppressZeroFeet, V::Bool(v)) => { has_dimaltz = true; dimaltz_zf = *v; }
                (T::AltUnitsSuppressZeroInches, V::Bool(v)) => { has_dimaltz = true; dimaltz_zi = *v; }
                (T::AltUnitsSuppressLinearLeadingZeros, V::Bool(v)) => { has_dimaltz = true; dimaltz_lead = *v; }
                (T::AltUnitsSuppressLinearTrailingZeros, V::Bool(v)) => { has_dimaltz = true; dimaltz_trail = *v; }
                (T::TolerancesAltSuppressZeroFeet, V::Bool(v)) => { has_dimalttz = true; dimalttz_zf = *v; }
                (T::TolerancesAltSuppressZeroInches, V::Bool(v)) => { has_dimalttz = true; dimalttz_zi = *v; }
                (T::TolerancesAltSuppressLinearLeadingZeros, V::Bool(v)) => { has_dimalttz = true; dimalttz_lead = *v; }
                (T::TolerancesAltSuppressLinearTrailingZeros, V::Bool(v)) => { has_dimalttz = true; dimalttz_trail = *v; }
                (T::DimArrow1, V::OptionalString(opt)) => arrow1 = Some(opt.as_deref()),
                (T::DimArrow1, V::String(s)) => arrow1 = Some(Some(s.as_str())),
                (T::DimArrow2, V::OptionalString(opt)) => arrow2 = Some(opt.as_deref()),
                (T::DimArrow2, V::String(s)) => arrow2 = Some(Some(s.as_str())),
                (T::AltUnitsLengthUnits, V::LinearUnitType(u)) => alt_units_length = Some(*u),
                (T::AltUnitsStackedUnits, V::Bool(b)) => alt_units_stacked = Some(*b),
                (
                    T::TolerancesDisplayMethod,
                    V::TolerancesDisplayMethod(DimensionStyleTolerancesDisplayMethod::Basic),
                ) => {
                    has_basic_tol = true;
                }
                (T::TextOffset, V::Float64(v)) => {
                    explicit_text_offset = Some(*v);
                }
                _ => {}
            }
        }

        if dim_prefix.is_some() || dim_suffix.is_some() {
            w.write_i16(1070, 3)?;
            w.write_str(
                1000,
                &format!("{}<>{}", dim_prefix.unwrap_or(""), dim_suffix.unwrap_or("")),
            )?;
        }
        if alt_prefix.is_some() || alt_suffix.is_some() {
            w.write_i16(1070, 4)?;
            w.write_str(
                1000,
                &format!("{}[]{}", alt_prefix.unwrap_or(""), alt_suffix.unwrap_or("")),
            )?;
        }
        if has_dimzin {
            w.write_i16(1070, 78)?;
            w.write_i16(
                1070,
                Self::encode_dimzin_bits(dimzin_zf, dimzin_zi, dimzin_lead, dimzin_trail),
            )?;
        }
        if has_dimazin {
            w.write_i16(1070, 79)?;
            w.write_i16(1070, i16::from(dimazin_lead) | (i16::from(dimazin_trail) << 1))?;
        }
        if has_dimtzin {
            w.write_i16(1070, 284)?;
            w.write_i16(
                1070,
                Self::encode_dimzin_bits(dimtzin_zf, dimtzin_zi, dimtzin_lead, dimtzin_trail),
            )?;
        }
        if has_dimaltz {
            w.write_i16(1070, 285)?;
            w.write_i16(
                1070,
                Self::encode_dimzin_bits(dimaltz_zf, dimaltz_zi, dimaltz_lead, dimaltz_trail),
            )?;
        }
        if has_dimalttz {
            w.write_i16(1070, 286)?;
            w.write_i16(
                1070,
                Self::encode_dimzin_bits(dimalttz_zf, dimalttz_zi, dimalttz_lead, dimalttz_trail),
            )?;
        }
        if arrow1.is_some() || arrow2.is_some() {
            let a1 = arrow1.flatten();
            let a2 = arrow2.flatten();
            if arrow1.is_some() && arrow2.is_some() && a1 == a2 {
                w.write_i16(1070, 173)?;
                w.write_i16(1070, 0)?;
                if let Some(name) = a1 {
                    if let Some(h) = doc
                        .blocks
                        .get(name)
                        .and_then(|b| b.record.object.handle.as_deref())
                    {
                        w.write_i16(1070, 342)?;
                        w.write_str(1005, h)?;
                    }
                }
            } else {
                w.write_i16(1070, 173)?;
                w.write_i16(1070, 1)?;
                if let Some(name) = a1 {
                    if let Some(h) = doc
                        .blocks
                        .get(name)
                        .and_then(|b| b.record.object.handle.as_deref())
                    {
                        w.write_i16(1070, 343)?;
                        w.write_str(1005, h)?;
                    }
                }
                if let Some(name) = a2 {
                    if let Some(h) = doc
                        .blocks
                        .get(name)
                        .and_then(|b| b.record.object.handle.as_deref())
                    {
                        w.write_i16(1070, 344)?;
                        w.write_str(1005, h)?;
                    }
                }
            }
        }

        if alt_units_length.is_some() || alt_units_stacked.is_some() {
            let unit = alt_units_length.unwrap_or(crate::units::LinearUnitType::Architectural);
            let code273 = if alt_units_stacked == Some(true) {
                match unit {
                    crate::units::LinearUnitType::Architectural => 7,
                    crate::units::LinearUnitType::Fractional => 8,
                    other => other as i16,
                }
            } else {
                unit as i16
            };
            w.write_i16(1070, 273)?;
            w.write_i16(1070, code273)?;
        }

        for ov in overrides {
            match (&ov.override_type, &ov.value) {
                (T::DimScaleOverall, V::Float64(v)) => { w.write_i16(1070, 40)?; w.write_f64(1040, *v)?; }
                (T::ArrowSize, V::Float64(v)) => { w.write_i16(1070, 41)?; w.write_f64(1040, *v)?; }
                (T::ExtLineOffset, V::Float64(v)) => { w.write_i16(1070, 42)?; w.write_f64(1040, *v)?; }
                (T::DimBaselineSpacing, V::Float64(v)) => { w.write_i16(1070, 43)?; w.write_f64(1040, *v)?; }
                (T::ExtLineExtend, V::Float64(v)) => { w.write_i16(1070, 44)?; w.write_f64(1040, *v)?; }
                (T::DimRoundoff, V::Float64(v)) => { w.write_i16(1070, 45)?; w.write_f64(1040, *v)?; }
                (T::DimLineExtend, V::Float64(v)) => { w.write_i16(1070, 46)?; w.write_f64(1040, *v)?; }
                (T::TolerancesUpperLimit, V::Float64(v)) => { w.write_i16(1070, 47)?; w.write_f64(1040, *v)?; }
                (T::TolerancesLowerLimit, V::Float64(v)) => { w.write_i16(1070, 48)?; w.write_f64(1040, *v)?; }
                (T::ExtLineFixedLength, V::Float64(v)) => { w.write_i16(1070, 49)?; w.write_f64(1040, *v)?; }
                (T::JogAngle, V::Float64(v)) => { w.write_i16(1070, 50)?; w.write_f64(1040, *v)?; }
                (T::TextFillColor, V::OptionalColor(None)) => { w.write_i16(1070, 69)?; w.write_i16(1070, 0)?; }
                (T::TextFillColor, V::OptionalColor(Some(c))) | (T::TextFillColor, V::Color(c)) => {
                    if c.is_by_layer() {
                        w.write_i16(1070, 69)?;
                        w.write_i16(1070, 1)?;
                    } else {
                        w.write_i16(1070, 69)?;
                        w.write_i16(1070, 2)?;
                        w.write_i16(1070, 70)?;
                        w.write_i16(1070, c.index)?;
                    }
                }
                (T::TolerancesDisplayMethod, V::TolerancesDisplayMethod(m)) => match m {
                    DimensionStyleTolerancesDisplayMethod::None => {
                        w.write_i16(1070, 71)?; w.write_i16(1070, 0)?;
                        w.write_i16(1070, 72)?; w.write_i16(1070, 0)?;
                    }
                    DimensionStyleTolerancesDisplayMethod::Symmetrical
                    | DimensionStyleTolerancesDisplayMethod::Deviation => {
                        w.write_i16(1070, 71)?; w.write_i16(1070, 1)?;
                        w.write_i16(1070, 72)?; w.write_i16(1070, 0)?;
                    }
                    DimensionStyleTolerancesDisplayMethod::Limits => {
                        w.write_i16(1070, 71)?; w.write_i16(1070, 0)?;
                        w.write_i16(1070, 72)?; w.write_i16(1070, 1)?;
                    }
                    DimensionStyleTolerancesDisplayMethod::Basic => {
                        w.write_i16(1070, 71)?; w.write_i16(1070, 0)?;
                        w.write_i16(1070, 72)?; w.write_i16(1070, 0)?;
                        let neg_gap = -(explicit_text_offset.unwrap_or(0.09).abs());
                        w.write_i16(1070, 147)?; w.write_f64(1040, neg_gap)?;
                    }
                },
                (T::TextInsideAlign, V::Bool(v)) => { w.write_i16(1070, 73)?; w.write_i16(1070, i16::from(*v))?; }
                (T::TextOutsideAlign, V::Bool(v)) => { w.write_i16(1070, 74)?; w.write_i16(1070, i16::from(*v))?; }
                (T::ExtLine1Off, V::Bool(v)) => { w.write_i16(1070, 75)?; w.write_i16(1070, i16::from(*v))?; }
                (T::ExtLine2Off, V::Bool(v)) => { w.write_i16(1070, 76)?; w.write_i16(1070, i16::from(*v))?; }
                (T::TextVerticalPlacement, V::TextVerticalPlacement(v)) => {
                    w.write_i16(1070, 77)?; w.write_i16(1070, *v as i16)?;
                }
                (T::ArcLengthSymbol, V::Int16(v)) => { w.write_i16(1070, 90)?; w.write_i16(1070, *v)?; }
                (T::TextHeight, V::Float64(v)) => { w.write_i16(1070, 140)?; w.write_f64(1040, *v)?; }
                (T::CenterMarkSize, V::Float64(v)) => { w.write_i16(1070, 141)?; w.write_f64(1040, *v)?; }
                (T::TickSize, V::Float64(v)) => { w.write_i16(1070, 142)?; w.write_f64(1040, *v)?; }
                (T::AltUnitsMultiplier, V::Float64(v)) => { w.write_i16(1070, 143)?; w.write_f64(1040, *v)?; }
                (T::DimScaleLinear, V::Float64(v)) => { w.write_i16(1070, 144)?; w.write_f64(1040, *v)?; }
                (T::TextVerticalPosition, V::Float64(v)) => { w.write_i16(1070, 145)?; w.write_f64(1040, *v)?; }
                (T::TextFractionHeightScale, V::Float64(v)) => { w.write_i16(1070, 146)?; w.write_f64(1040, *v)?; }
                (T::TextOffset, V::Float64(v)) => {
                    if !has_basic_tol {
                        w.write_i16(1070, 147)?;
                        w.write_f64(1040, *v)?;
                    }
                }
                (T::AltUnitsRoundoff, V::Float64(v)) => { w.write_i16(1070, 148)?; w.write_f64(1040, *v)?; }
                (T::AltUnitsEnabled, V::Bool(v)) => { w.write_i16(1070, 170)?; w.write_i16(1070, i16::from(*v))?; }
                (T::AltUnitsLengthPrecision, V::Int16(v)) => { w.write_i16(1070, 171)?; w.write_i16(1070, *v)?; }
                (T::FitDimLineForce, V::Bool(v)) => { w.write_i16(1070, 172)?; w.write_i16(1070, i16::from(*v))?; }
                (T::FitTextInside, V::Bool(v)) => { w.write_i16(1070, 174)?; w.write_i16(1070, i16::from(*v))?; }
                (T::FitDimLineInside, V::Bool(v)) => { w.write_i16(1070, 175)?; w.write_i16(1070, i16::from(*v))?; }
                (T::DimLineColor, V::Color(c)) => { w.write_i16(1070, 176)?; w.write_i16(1070, c.index)?; }
                (T::ExtLineColor, V::Color(c)) => { w.write_i16(1070, 177)?; w.write_i16(1070, c.index)?; }
                (T::TextColor, V::Color(c)) => { w.write_i16(1070, 178)?; w.write_i16(1070, c.index)?; }
                (T::AngularPrecision, V::Int16(v)) => { w.write_i16(1070, 179)?; w.write_i16(1070, *v)?; }
                (T::LengthPrecision, V::Int16(v)) => { w.write_i16(1070, 271)?; w.write_i16(1070, *v)?; }
                (T::TolerancesPrecision, V::Int16(v)) => { w.write_i16(1070, 272)?; w.write_i16(1070, *v)?; }
                (T::AltUnitsLengthUnits, _) | (T::AltUnitsStackedUnits, _) => {}
                (T::TolerancesAlternatePrecision, V::Int16(v)) => { w.write_i16(1070, 274)?; w.write_i16(1070, *v)?; }
                (T::DimAngularUnits, V::AngleUnitType(u)) => { w.write_i16(1070, 275)?; w.write_i16(1070, *u as i16)?; }
                (T::FractionalType, V::FractionFormatType(f)) => { w.write_i16(1070, 276)?; w.write_i16(1070, *f as i16)?; }
                (T::DimLengthUnits, V::LinearUnitType(u)) => { w.write_i16(1070, 277)?; w.write_i16(1070, *u as i16)?; }
                (T::DecimalSeparator, V::Char(ch)) => { w.write_i16(1070, 278)?; w.write_i16(1070, *ch as i16)?; }
                (T::FitTextMove, V::FitTextMove(v)) => { w.write_i16(1070, 279)?; w.write_i16(1070, *v as i16)?; }
                (T::TextHorizontalPlacement, V::TextHorizontalPlacement(v)) => {
                    w.write_i16(1070, 280)?; w.write_i16(1070, *v as i16)?;
                }
                (T::DimLine1Off, V::Bool(v)) => { w.write_i16(1070, 281)?; w.write_i16(1070, i16::from(*v))?; }
                (T::DimLine2Off, V::Bool(v)) => { w.write_i16(1070, 282)?; w.write_i16(1070, i16::from(*v))?; }
                (T::TolerancesVerticalPlacement, V::TolerancesVerticalPlacement(v)) => {
                    w.write_i16(1070, 283)?; w.write_i16(1070, *v as i16)?;
                }
                (T::UserPositionedText, V::Bool(v)) => { w.write_i16(1070, 288)?; w.write_i16(1070, i16::from(*v))?; }
                (T::FitOptions, V::FitOptions(v)) => { w.write_i16(1070, 289)?; w.write_i16(1070, *v as i16)?; }
                (T::ExtLineFixed, V::Bool(v)) => { w.write_i16(1070, 290)?; w.write_i16(1070, i16::from(*v))?; }
                (T::TextDirection, V::TextDirection(v)) => { w.write_i16(1070, 294)?; w.write_i16(1070, *v as i16)?; }
                (T::TextStyle, V::String(name)) => {
                    if let Some(h) = doc.text_styles.get(name).and_then(|s| s.handle()) {
                        w.write_i16(1070, 340)?;
                        w.write_str(1005, h)?;
                    } else {
                        let trimmed = name.trim();
                        if !trimmed.is_empty()
                            && trimmed.len() <= 16
                            && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            w.write_i16(1070, 340)?;
                            w.write_str(1005, trimmed)?;
                        }
                    }
                }
                (T::LeaderArrow, V::OptionalString(Some(name))) | (T::LeaderArrow, V::String(name)) => {
                    if let Some(h) = doc.blocks.get(name).and_then(|b| b.record.object.handle.as_deref()) {
                        w.write_i16(1070, 341)?;
                        w.write_str(1005, h)?;
                    }
                }
                (T::DimLineLinetype, V::String(name)) => {
                    if let Some(h) = doc.linetypes.get(name).and_then(|l| l.handle()) {
                        w.write_i16(1070, 345)?;
                        w.write_str(1005, h)?;
                    }
                }
                (T::ExtLine1Linetype, V::String(name)) => {
                    if let Some(h) = doc.linetypes.get(name).and_then(|l| l.handle()) {
                        w.write_i16(1070, 346)?;
                        w.write_str(1005, h)?;
                    }
                }
                (T::ExtLine2Linetype, V::String(name)) => {
                    if let Some(h) = doc.linetypes.get(name).and_then(|l| l.handle()) {
                        w.write_i16(1070, 347)?;
                        w.write_str(1005, h)?;
                    }
                }
                (T::DimLineLineweight, V::Lineweight(lw)) => {
                    w.write_i16(1070, 371)?; w.write_i16(1070, lw.as_i16())?;
                }
                (T::ExtLineLineweight, V::Lineweight(lw)) => {
                    w.write_i16(1070, 372)?; w.write_i16(1070, lw.as_i16())?;
                }
                _ => {}
            }
        }
        w.write_str(1002, "}")?;
        Ok(())
    }

    fn write_plot_settings_subclass(
        ps: &crate::objects::PlotSettings,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(100, SubclassMarker::PLOT_SETTINGS)?;
        w.write_str(1, &ps.page_setup_name)?;
        w.write_str(2, &ps.plotter_name)?;
        w.write_str(4, &ps.paper_size_name)?;
        w.write_str(6, &ps.plot_view_name)?;
        w.write_f64(40, ps.paper_margin.left)?;
        w.write_f64(41, ps.paper_margin.bottom)?;
        w.write_f64(42, ps.paper_margin.right)?;
        w.write_f64(43, ps.paper_margin.top)?;
        w.write_f64(44, ps.paper_size.x)?;
        w.write_f64(45, ps.paper_size.y)?;
        w.write_f64(46, ps.origin.x)?;
        w.write_f64(47, ps.origin.y)?;
        w.write_f64(48, ps.plot_window_min.x)?;
        w.write_f64(49, ps.plot_window_min.y)?;
        w.write_f64(140, ps.plot_window_max.x)?;
        w.write_f64(141, ps.plot_window_max.y)?;
        w.write_f64(142, ps.print_scale_numerator)?;
        w.write_f64(143, ps.print_scale_denominator)?;
        w.write_i16(70, ps.flags)?;
        w.write_i16(72, ps.paper_units as i16)?;
        w.write_i16(73, ps.paper_rotation as i16)?;
        w.write_i16(74, ps.plot_type as i16)?;
        w.write_str(7, &ps.current_style_sheet)?;
        w.write_i16(75, ps.standard_scale_type_value)?;
        w.write_i16(76, ps.shade_plot_mode)?;
        w.write_i16(77, ps.shade_plot_resolution_mode)?;
        w.write_i16(78, ps.shade_plot_dpi)?;
        w.write_f64(147, ps.scale_factor)?;
        w.write_f64(148, ps.paper_image_origin.x)?;
        w.write_f64(149, ps.paper_image_origin.y)?;
        if let Some(ref obj_h) = ps.shade_plot_object {
            if !obj_h.is_empty() {
                w.write_str(333, obj_h)?;
            }
        }
        Ok(())
    }

    fn write_objects(
        doc: &DxfDocument,
        layer_table_xdict_handles: Option<&(String, String)>,
        plot_style_handles: Option<&(String, String)>,
        image_reactor_map: &std::collections::HashMap<String, String>,
        imagedef_reactors: &std::collections::HashMap<String, Vec<String>>,
        handle_seed: &mut u64,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        use std::collections::HashSet;

        Self::begin_section(w, DxfObjectCode::OBJECTS_SECTION)?;

        let mut emitted: HashSet<String> = HashSet::new();
        let mark_emitted = |set: &mut HashSet<String>, h: &str| {
            let key = h.trim().to_ascii_uppercase();
            if !key.is_empty() {
                set.insert(key);
            }
        };

        let root_h = doc.object_database.root_handle().to_string();
        let mut used_handles = Self::collect_used_handles(doc);
        let observe_used = |set: &mut HashSet<String>, h: &str| {
            let trimmed = h.trim();
            if !trimmed.is_empty() {
                let stripped = trimmed.trim_start_matches('0');
                let norm = if stripped.is_empty() {
                    "0".to_string()
                } else {
                    stripped.to_ascii_uppercase()
                };
                set.insert(norm);
            }
        };
        observe_used(&mut used_handles, &root_h);
        if let Some((a, b)) = plot_style_handles {
            observe_used(&mut used_handles, a);
            observe_used(&mut used_handles, b);
        }
        if let Some((a, b)) = layer_table_xdict_handles {
            observe_used(&mut used_handles, a);
            observe_used(&mut used_handles, b);
        }
        let mut resolve_default_dict_handle =
            |dict_key: &str, preferred: &str, handle_seed: &mut u64| -> String {
                if let Some(existing) = doc.object_database.root_entry_handle(dict_key) {
                    let h = existing.trim().to_string();
                    if !h.is_empty() {
                        observe_used(&mut used_handles, &h);
                        return h;
                    }
                }
                let pref_key = preferred.to_ascii_uppercase();
                if !used_handles.contains(&pref_key) {
                    used_handles.insert(pref_key);
                    preferred.to_string()
                } else {
                    let h = Self::next_synth_handle(handle_seed);
                    observe_used(&mut used_handles, &h);
                    h
                }
            };
        let group_dict_h =
            resolve_default_dict_handle(DxfObjectCode::GROUP_DICTIONARY, "D", handle_seed);
        let layout_dict_h =
            resolve_default_dict_handle(DxfObjectCode::LAYOUT_DICTIONARY, "1A", handle_seed);
        let mline_dict_h =
            resolve_default_dict_handle(DxfObjectCode::MLINE_STYLE_DICTIONARY, "17", handle_seed);

        // Pre-resolve handles for optional standard subdictionaries/variables
        let image_vars_handle = doc
            .raster_variables
            .object
            .handle
            .clone()
            .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
        let image_dict_handle = if !doc.image_definitions.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value(DxfObjectCode::IMAGE_DEF_DICTIONARY)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let pdf_dict_handle = if !doc.underlay_pdf_definitions.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value(DxfObjectCode::UNDERLAY_PDF_DEFINITION_DICTIONARY)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let dwf_dict_handle = if !doc.underlay_dwf_definitions.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value(DxfObjectCode::UNDERLAY_DWF_DEFINITION_DICTIONARY)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let dgn_dict_handle = if !doc.underlay_dgn_definitions.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value(DxfObjectCode::UNDERLAY_DGN_DEFINITION_DICTIONARY)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let mleader_dict_handle = if !doc.mleader_styles.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value("ACAD_MLEADERSTYLE")
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let table_dict_handle = if !doc.table_styles.is_empty() {
            Some(
                doc.object_database
                    .root()
                    .try_get_value("ACAD_TABLESTYLE")
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Self::next_synth_handle(handle_seed)),
            )
        } else {
            None
        };
        let wipeout_vars_handle = doc.wipeout_variables.as_ref().map(|wv| {
            wv.object
                .handle
                .clone()
                .unwrap_or_else(|| Self::next_synth_handle(handle_seed))
        });

        // Root Dictionary (dynamic root handle, defaults to "C")
        w.write_str(0, DxfObjectCode::DICTIONARY)?;
        w.write_str(5, &root_h)?;
        mark_emitted(&mut emitted, &root_h);
        if let Some(root_rec) = doc.object_database.get(&root_h) {
            Self::write_object_reactors_and_xdict_opt(
                &doc.object_database.root().object,
                &root_rec.persistent_reactors,
                root_rec.extension_dictionary.as_deref(),
                w,
            )?;
        }
        w.write_str(330, "0")?;
        w.write_str(100, SubclassMarker::DICTIONARY)?;
        if doc.object_database.root().is_hard_owner {
            w.write_i16(280, 1)?;
        }
        w.write_i16(281, doc.object_database.root().cloning_flags as i16)?;
        let mut root_keys: HashSet<String> = HashSet::new();
        let mut emit_root_entry = |key: &str, h: &str, w: &mut dyn ICodeValueWriter| -> Result<()> {
            if root_keys.insert(key.to_ascii_uppercase()) {
                w.write_str(3, key)?;
                w.write_str(350, h)?;
            }
            Ok(())
        };
        emit_root_entry(DxfObjectCode::GROUP_DICTIONARY, &group_dict_h, w)?;
        emit_root_entry(DxfObjectCode::LAYOUT_DICTIONARY, &layout_dict_h, w)?;
        emit_root_entry(DxfObjectCode::MLINE_STYLE_DICTIONARY, &mline_dict_h, w)?;
        if let Some((dict_h, _)) = plot_style_handles {
            emit_root_entry("ACAD_PLOTSTYLENAME", dict_h, w)?;
        }
        emit_root_entry(DxfObjectCode::IMAGE_VARS_DICTIONARY, &image_vars_handle, w)?;
        if let Some(ref h) = image_dict_handle {
            emit_root_entry(DxfObjectCode::IMAGE_DEF_DICTIONARY, h, w)?;
        }
        if let Some(ref h) = wipeout_vars_handle {
            emit_root_entry("ACAD_WIPEOUT_VARS", h, w)?;
        }
        if let Some(ref h) = pdf_dict_handle {
            emit_root_entry(DxfObjectCode::UNDERLAY_PDF_DEFINITION_DICTIONARY, h, w)?;
        }
        if let Some(ref h) = dwf_dict_handle {
            emit_root_entry(DxfObjectCode::UNDERLAY_DWF_DEFINITION_DICTIONARY, h, w)?;
        }
        if let Some(ref h) = dgn_dict_handle {
            emit_root_entry(DxfObjectCode::UNDERLAY_DGN_DEFINITION_DICTIONARY, h, w)?;
        }
        if let Some(ref h) = mleader_dict_handle {
            emit_root_entry("ACAD_MLEADERSTYLE", h, w)?;
        }
        if let Some(ref h) = table_dict_handle {
            emit_root_entry("ACAD_TABLESTYLE", h, w)?;
        }
        let has_db_mleader_styles = doc
            .object_database
            .items()
            .iter()
            .any(|r| matches!(r.payload, DxfDatabaseObjectPayload::MLeaderStyle(_)));
        let has_db_table_styles = doc
            .object_database
            .items()
            .iter()
            .any(|r| matches!(r.payload, DxfDatabaseObjectPayload::TableStyle(_)));
        let has_db_wipeout_vars = doc
            .object_database
            .items()
            .iter()
            .any(|r| matches!(r.payload, DxfDatabaseObjectPayload::WipeoutVariables(_)));
        // Emit any additional custom root dictionary entries from object_database.root()
        for entry in &doc.object_database.root().entries {
            let is_omitted_managed = (entry
                .name
                .eq_ignore_ascii_case(DxfObjectCode::IMAGE_DEF_DICTIONARY)
                && image_dict_handle.is_none())
                || (entry
                    .name
                    .eq_ignore_ascii_case(DxfObjectCode::UNDERLAY_PDF_DEFINITION_DICTIONARY)
                    && pdf_dict_handle.is_none())
                || (entry
                    .name
                    .eq_ignore_ascii_case(DxfObjectCode::UNDERLAY_DWF_DEFINITION_DICTIONARY)
                    && dwf_dict_handle.is_none())
                || (entry
                    .name
                    .eq_ignore_ascii_case(DxfObjectCode::UNDERLAY_DGN_DEFINITION_DICTIONARY)
                    && dgn_dict_handle.is_none())
                || (entry.name.eq_ignore_ascii_case("ACAD_MLEADERSTYLE")
                    && mleader_dict_handle.is_none()
                    && !has_db_mleader_styles)
                || (entry.name.eq_ignore_ascii_case("ACAD_TABLESTYLE")
                    && table_dict_handle.is_none()
                    && !has_db_table_styles)
                || (entry.name.eq_ignore_ascii_case("ACAD_WIPEOUT_VARS")
                    && wipeout_vars_handle.is_none()
                    && !has_db_wipeout_vars);
            if is_omitted_managed {
                mark_emitted(&mut emitted, &entry.target_handle);
                continue;
            }
            if root_keys.insert(entry.name.to_ascii_uppercase()) {
                w.write_str(3, &entry.name)?;
                w.write_str(if entry.hard_owner { 360 } else { 350 }, &entry.target_handle)?;
            }
        }
        Self::write_xdata(&doc.object_database.root().object, w)?;

        // ACAD_PLOTSTYLENAME (ACDBDICTIONARYWDFLT + "Normal" ACDBPLACEHOLDER on R2000+)
        if let Some((ps_dict_h, ps_normal_h)) = plot_style_handles {
            if !emitted.contains(&ps_dict_h.trim().to_ascii_uppercase()) {
                w.write_str(0, "ACDBDICTIONARYWDFLT")?;
                w.write_str(5, ps_dict_h)?;
                mark_emitted(&mut emitted, ps_dict_h);
                let existing_ps = doc.object_database.get(ps_dict_h);
                if let Some(rec) = existing_ps {
                    Self::write_object_reactors_and_xdict_opt(
                        rec.payload.dxf_object(),
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                w.write_str(330, &root_h)?;
                w.write_str(100, SubclassMarker::DICTIONARY)?;
                let mut cloning = 1i16;
                let mut is_hard_owner = false;
                if let Some(rec) = existing_ps {
                    match &rec.payload {
                        DxfDatabaseObjectPayload::DictionaryWithDefault(d) => {
                            cloning = d.dictionary.cloning_flags as i16;
                            is_hard_owner = d.dictionary.is_hard_owner;
                        }
                        DxfDatabaseObjectPayload::Dictionary(d) => {
                            cloning = d.cloning_flags as i16;
                            is_hard_owner = d.is_hard_owner;
                        }
                        _ => {}
                    }
                }
                if is_hard_owner {
                    w.write_i16(280, 1)?;
                }
                w.write_i16(281, cloning)?;
                let mut ps_keys: HashSet<String> = HashSet::new();
                ps_keys.insert("NORMAL".to_string());
                w.write_str(3, "Normal")?;
                w.write_str(350, ps_normal_h)?;
                if let Some(rec) = existing_ps {
                    let entries_opt = match &rec.payload {
                        DxfDatabaseObjectPayload::DictionaryWithDefault(d) => {
                            Some(&d.dictionary.entries)
                        }
                        DxfDatabaseObjectPayload::Dictionary(d) => Some(&d.entries),
                        _ => None,
                    };
                    if let Some(entries) = entries_opt {
                        for entry in entries {
                            if ps_keys.insert(entry.name.to_ascii_uppercase()) {
                                w.write_str(3, &entry.name)?;
                                w.write_str(
                                    if entry.hard_owner { 360 } else { 350 },
                                    &entry.target_handle,
                                )?;
                            }
                        }
                    }
                }
                w.write_str(100, "AcDbDictionaryWithDefault")?;
                w.write_str(340, ps_normal_h)?;
                if let Some(rec) = existing_ps {
                    Self::write_xdata(rec.payload.dxf_object(), w)?;
                }
            }
            if !emitted.contains(&ps_normal_h.trim().to_ascii_uppercase()) {
                w.write_str(0, "ACDBPLACEHOLDER")?;
                w.write_str(5, ps_normal_h)?;
                mark_emitted(&mut emitted, ps_normal_h);
                let existing_ph = doc.object_database.get(ps_normal_h);
                if let Some(rec) = existing_ph {
                    Self::write_object_reactors_and_xdict_opt(
                        rec.payload.dxf_object(),
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                w.write_str(330, ps_dict_h)?;
                if let Some(rec) = existing_ph {
                    Self::write_xdata(rec.payload.dxf_object(), w)?;
                }
            }
        }

        let mut write_standard_dict = |dict_h: &str,
                                       canonical: Vec<(&str, &str)>,
                                       w: &mut dyn ICodeValueWriter|
         -> Result<()> {
            w.write_str(0, DxfObjectCode::DICTIONARY)?;
            w.write_str(5, dict_h)?;
            mark_emitted(&mut emitted, dict_h);
            let existing = doc.object_database.get(dict_h);
            if let Some(rec) = existing {
                Self::write_object_reactors_and_xdict_opt(
                    rec.payload.dxf_object(),
                    &rec.persistent_reactors,
                    rec.extension_dictionary.as_deref(),
                    w,
                )?;
            }
            let owner_h = existing
                .and_then(|r| r.owner_handle.as_deref())
                .filter(|s| !s.is_empty())
                .unwrap_or(&root_h);
            w.write_str(330, owner_h)?;
            w.write_str(100, SubclassMarker::DICTIONARY)?;
            let mut is_hard_owner = false;
            let mut cloning = 1i16;
            let existing_entries = existing.and_then(|rec| match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    is_hard_owner = d.is_hard_owner;
                    cloning = d.cloning_flags as i16;
                    Some(&d.entries)
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(d) => {
                    is_hard_owner = d.dictionary.is_hard_owner;
                    cloning = d.dictionary.cloning_flags as i16;
                    Some(&d.dictionary.entries)
                }
                _ => None,
            });
            if is_hard_owner {
                w.write_i16(280, 1)?;
            }
            w.write_i16(281, cloning)?;
            let mut seen_keys: HashSet<String> = HashSet::new();
            let mut canonical_handles: HashSet<String> = HashSet::new();
            for (name, h) in canonical {
                canonical_handles.insert(h.trim().to_ascii_uppercase());
                if seen_keys.insert(name.to_ascii_uppercase()) {
                    w.write_str(3, name)?;
                    w.write_str(350, h)?;
                }
            }
            if let Some(entries) = existing_entries {
                for entry in entries {
                    let target_norm = entry.target_handle.trim().to_ascii_uppercase();
                    if doc.object_database.is_registered(&entry.target_handle)
                        && !canonical_handles.contains(&target_norm)
                        && seen_keys.insert(entry.name.to_ascii_uppercase())
                    {
                        w.write_str(3, &entry.name)?;
                        w.write_str(
                            if entry.hard_owner { 360 } else { 350 },
                            &entry.target_handle,
                        )?;
                    }
                }
            }
            if let Some(rec) = existing {
                Self::write_xdata(rec.payload.dxf_object(), w)?;
            }
            Ok(())
        };

        // ACAD_GROUP dictionary
        {
            let entries: Vec<(&str, &str)> = doc
                .groups
                .iter()
                .filter_map(|g| g.handle().map(|h| (g.name(), h)))
                .collect();
            write_standard_dict(&group_dict_h, entries, w)?;
        }

        // ACAD_LAYOUT dictionary
        {
            let entries: Vec<(&str, &str)> = doc
                .layouts
                .iter()
                .filter_map(|l| l.handle().map(|h| (l.name(), h)))
                .collect();
            write_standard_dict(&layout_dict_h, entries, w)?;
        }

        // ACAD_MLINESTYLE dictionary
        {
            let entries: Vec<(&str, &str)> = doc
                .mline_styles
                .iter()
                .filter_map(|ms| ms.handle().map(|h| (ms.name(), h)))
                .collect();
            write_standard_dict(&mline_dict_h, entries, w)?;
        }

        // Optional subdictionaries for images, underlays, mleader styles, table styles
        if let Some(ref dh) = image_dict_handle {
            let entries: Vec<(&str, &str)> = doc
                .image_definitions
                .iter()
                .filter_map(|def| def.handle().map(|h| (def.name(), h)))
                .collect();
            write_standard_dict(dh, entries, w)?;
        }
        for (dict_h, defs) in [
            (&pdf_dict_handle, &doc.underlay_pdf_definitions),
            (&dwf_dict_handle, &doc.underlay_dwf_definitions),
            (&dgn_dict_handle, &doc.underlay_dgn_definitions),
        ] {
            if let Some(ref dh) = dict_h {
                let entries: Vec<(&str, &str)> = defs
                    .iter()
                    .filter_map(|def| def.handle().map(|h| (def.name(), h)))
                    .collect();
                write_standard_dict(dh, entries, w)?;
            }
        }
        if let Some(ref dh) = mleader_dict_handle {
            let entries: Vec<(&str, &str)> = doc
                .mleader_styles
                .iter()
                .filter_map(|ms| ms.handle().map(|h| (ms.name(), h)))
                .collect();
            write_standard_dict(dh, entries, w)?;
        }
        if let Some(ref dh) = table_dict_handle {
            let entries: Vec<(&str, &str)> = doc
                .table_styles
                .iter()
                .filter_map(|ts| ts.handle().map(|h| (ts.name(), h)))
                .collect();
            write_standard_dict(dh, entries, w)?;
        }

        // Layouts
        for l in doc.layouts.iter() {
            w.write_str(0, DxfObjectCode::LAYOUT)?;
            if let Some(h) = l.handle() {
                w.write_str(5, h)?;
                mark_emitted(&mut emitted, h);
            }
            Self::write_object_reactors_and_xdict(&l.table.object, &[], w)?;
            w.write_str(330, &layout_dict_h)?;
            Self::write_plot_settings_subclass(&l.plot_settings, w)?;
            w.write_str(100, SubclassMarker::LAYOUT)?;
            w.write_str(1, l.name())?;
            w.write_i16(70, l.layout_flags)?;
            w.write_i16(71, l.tab_order)?;
            w.write_f64(10, l.min_limit.x)?;
            w.write_f64(20, l.min_limit.y)?;
            w.write_f64(11, l.max_limit.x)?;
            w.write_f64(21, l.max_limit.y)?;
            w.write_f64(12, l.base_point.x)?;
            w.write_f64(22, l.base_point.y)?;
            w.write_f64(32, l.base_point.z)?;
            w.write_f64(14, l.min_extents.x)?;
            w.write_f64(24, l.min_extents.y)?;
            w.write_f64(34, l.min_extents.z)?;
            w.write_f64(15, l.max_extents.x)?;
            w.write_f64(25, l.max_extents.y)?;
            w.write_f64(35, l.max_extents.z)?;
            w.write_f64(146, l.elevation)?;
            w.write_f64(13, l.origin.x)?;
            w.write_f64(23, l.origin.y)?;
            w.write_f64(33, l.origin.z)?;
            w.write_f64(16, l.x_axis.x)?;
            w.write_f64(26, l.x_axis.y)?;
            w.write_f64(36, l.x_axis.z)?;
            w.write_f64(17, l.y_axis.x)?;
            w.write_f64(27, l.y_axis.y)?;
            w.write_f64(37, l.y_axis.z)?;
            w.write_i16(76, l.ucs_orthographic_type)?;
            if let Some(br_h) = doc
                .blocks
                .get(&l.associated_block_name)
                .and_then(|b| b.record.object.handle.as_deref())
                .or(l.associated_block_handle.as_deref())
            {
                w.write_str(330, br_h)?;
            }
            if let Some(vp) = &l.viewport_handle {
                w.write_str(331, vp)?;
            }
            if let Some(ref ucs_h) = l.ucs_handle {
                if !ucs_h.is_empty() {
                    w.write_str(345, ucs_h)?;
                }
            }
            if let Some(ref base_ucs_h) = l.base_ucs_handle {
                if !base_ucs_h.is_empty() {
                    w.write_str(346, base_ucs_h)?;
                }
            }
            if let Some(ref sp_h) = l.shade_plot_handle {
                if !sp_h.is_empty() {
                    w.write_str(333, sp_h)?;
                }
            }
            Self::write_xdata(&l.table.object, w)?;
        }

        // Groups
        for g in doc.groups.iter() {
            w.write_str(0, DxfObjectCode::GROUP)?;
            if let Some(h) = g.handle() {
                w.write_str(5, h)?;
                mark_emitted(&mut emitted, h);
            }
            Self::write_object_reactors_and_xdict(&g.table.object, &[], w)?;
            w.write_str(330, &group_dict_h)?;
            w.write_str(100, SubclassMarker::GROUP)?;
            w.write_str(300, &g.description)?;
            w.write_i16(70, i16::from(g.is_unnamed))?;
            w.write_i16(71, i16::from(g.is_selectable))?;
            for eh in &g.entity_handles {
                w.write_str(340, eh)?;
            }
            Self::write_xdata(&g.table.object, w)?;
        }

        // MLineStyles
        for ms in doc.mline_styles.iter() {
            w.write_str(0, DxfObjectCode::MLINE_STYLE)?;
            if let Some(h) = ms.handle() {
                w.write_str(5, h)?;
                mark_emitted(&mut emitted, h);
            }
            Self::write_object_reactors_and_xdict(&ms.table.object, &[], w)?;
            w.write_str(330, &mline_dict_h)?;
            w.write_str(100, SubclassMarker::MLINE_STYLE)?;
            w.write_str(2, ms.name())?;
            w.write_i16(70, ms.flags.bits())?;
            w.write_str(3, &ms.description)?;
            w.write_i16(62, ms.fill_color.index)?;
            if ms.fill_color.use_true_color
                && doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2004
            {
                w.write_i32(420, ms.fill_color.to_true_color())?;
            }
            w.write_f64(51, ms.start_angle)?;
            w.write_f64(52, ms.end_angle)?;
            w.write_i16(71, ms.elements.len() as i16)?;
            for el in &ms.elements {
                w.write_f64(49, el.offset)?;
                w.write_i16(62, el.color.index)?;
                if el.color.use_true_color
                    && doc.drawing_variables.acad_ver >= DxfVersion::AutoCad2004
                {
                    w.write_i32(420, el.color.to_true_color())?;
                }
                w.write_str(6, &el.linetype)?;
            }
            Self::write_xdata(&ms.table.object, w)?;
        }

        // ImageDefinitions (IMAGEDEF) + synthesized IMAGEDEF_REACTORs if referenced by Images
        if let Some(ref dh) = image_dict_handle {
            for def in doc.image_definitions.iter() {
                w.write_str(0, DxfObjectCode::IMAGE_DEF)?;
                let extra_reactors: &[String] = if let Some(h) = def.handle() {
                    w.write_str(5, h)?;
                    mark_emitted(&mut emitted, h);
                    imagedef_reactors
                        .get(&h.trim().to_ascii_uppercase())
                        .map(Vec::as_slice)
                        .unwrap_or(&[])
                } else {
                    &[]
                };
                Self::write_object_reactors_and_xdict(&def.table.object, extra_reactors, w)?;
                w.write_str(330, dh)?;
                w.write_str(100, SubclassMarker::RASTER_IMAGE_DEF)?;
                w.write_i32(90, 0)?;
                w.write_str(1, &def.file)?;
                w.write_f64(10, f64::from(def.width))?;
                w.write_f64(20, f64::from(def.height))?;
                let res_factor = match def.resolution_units {
                    crate::units::ImageResolutionUnits::Centimeters => 10.0,
                    crate::units::ImageResolutionUnits::Inches => 25.4,
                    crate::units::ImageResolutionUnits::NoUnits => 1.0,
                };
                let w_pixel = if def.horizontal_resolution > 0.0
                    && def.horizontal_resolution.is_finite()
                {
                    res_factor / def.horizontal_resolution
                } else {
                    1.0
                };
                let h_pixel =
                    if def.vertical_resolution > 0.0 && def.vertical_resolution.is_finite() {
                        res_factor / def.vertical_resolution
                    } else {
                        1.0
                    };
                w.write_f64(11, w_pixel)?;
                w.write_f64(21, h_pixel)?;
                w.write_i16(280, 1)?;
                w.write_i16(281, def.resolution_units as i16)?;
                Self::write_xdata(&def.table.object, w)?;
            }
        }

        // UnderlayDefinitions (PDFDEFINITION / DWFDEFINITION / DGNDEFINITION)
        for (dict_h, defs, obj_code) in [
            (&pdf_dict_handle, &doc.underlay_pdf_definitions, DxfObjectCode::UNDERLAY_PDF_DEFINITION),
            (&dwf_dict_handle, &doc.underlay_dwf_definitions, DxfObjectCode::UNDERLAY_DWF_DEFINITION),
            (&dgn_dict_handle, &doc.underlay_dgn_definitions, DxfObjectCode::UNDERLAY_DGN_DEFINITION),
        ] {
            if let Some(ref dh) = dict_h {
                for def in defs.iter() {
                    w.write_str(0, obj_code)?;
                    if let Some(h) = def.handle() {
                        w.write_str(5, h)?;
                        mark_emitted(&mut emitted, h);
                    }
                    Self::write_object_reactors_and_xdict(&def.table.object, &[], w)?;
                    w.write_str(330, dh)?;
                    w.write_str(100, SubclassMarker::UNDERLAY_DEFINITION)?;
                    w.write_str(1, &def.file)?;
                    w.write_str(2, &def.item_name)?;
                    Self::write_xdata(&def.table.object, w)?;
                }
            }
        }

        // RasterVariables
        w.write_str(0, DxfObjectCode::RASTER_VARIABLES)?;
        w.write_str(5, &image_vars_handle)?;
        mark_emitted(&mut emitted, &image_vars_handle);
        Self::write_object_reactors_and_xdict(&doc.raster_variables.object, &[], w)?;
        w.write_str(
            330,
            doc.raster_variables
                .object
                .owner_handle
                .as_deref()
                .unwrap_or(&root_h),
        )?;
        w.write_str(100, SubclassMarker::RASTER_VARIABLES)?;
        w.write_i32(90, 0)?;
        w.write_i16(70, i16::from(doc.raster_variables.display_frame))?;
        w.write_i16(71, doc.raster_variables.display_quality as i16)?;
        w.write_i16(72, doc.raster_variables.units as i16)?;
        Self::write_xdata(&doc.raster_variables.object, w)?;

        // MLeaderStyles
        let default_text_style_handle = doc
            .text_styles
            .get(TextStyle::DEFAULT_NAME)
            .and_then(|s| s.handle());
        let ml_owner = mleader_dict_handle.as_deref().unwrap_or(&root_h);
        for ms in doc.mleader_styles.iter() {
            if let Some(h) = ms.handle() {
                mark_emitted(&mut emitted, h);
            }
            Self::write_mleader_style_record(
                doc,
                ms,
                ms.handle(),
                ms.table.object.owner_handle.as_deref().unwrap_or(ml_owner),
                &[],
                None,
                default_text_style_handle,
                w,
            )?;
        }

        // TableStyles
        let ts_owner = table_dict_handle.as_deref().unwrap_or(&root_h);
        for ts in doc.table_styles.iter() {
            if let Some(h) = ts.handle() {
                mark_emitted(&mut emitted, h);
            }
            Self::write_table_style_record(
                ts,
                ts.handle(),
                ts.table.object.owner_handle.as_deref().unwrap_or(ts_owner),
                &[],
                None,
                w,
            )?;
        }

        // GeoData
        if let Some(geo) = &doc.geo_data {
            if let Some(h) = geo.object.handle.as_deref() {
                mark_emitted(&mut emitted, h);
            }
            Self::write_geo_data_record(
                geo,
                geo.object.handle.as_deref(),
                geo.object.owner_handle.as_deref(),
                &[],
                None,
                w,
            )?;
        }

        // Sun
        if let Some(sun) = &doc.sun {
            if let Some(h) = sun.object.handle.as_deref() {
                mark_emitted(&mut emitted, h);
            }
            Self::write_sun_record(
                sun,
                sun.object.handle.as_deref(),
                sun.object.owner_handle.as_deref(),
                &[],
                None,
                w,
            )?;
        }

        // SunStudies
        for ss in &doc.sun_studies {
            if let Some(h) = ss.object.handle.as_deref() {
                mark_emitted(&mut emitted, h);
            }
            Self::write_sun_study_record(
                ss,
                ss.object.handle.as_deref(),
                ss.object.owner_handle.as_deref(),
                &[],
                None,
                w,
            )?;
        }

        // ACAD_LAYERSTATES (attached to LAYER table extension dictionary)
        if let Some((xdict_h, states_dict_h)) = layer_table_xdict_handles {
            if !doc.layer_states.is_empty() {
                let layer_table_handle = doc.layer_table_object.handle.as_deref().unwrap_or("2");
                if !emitted.contains(&xdict_h.to_ascii_uppercase()) {
                    w.write_str(0, DxfObjectCode::DICTIONARY)?;
                    w.write_str(5, xdict_h)?;
                    mark_emitted(&mut emitted, xdict_h);
                    w.write_str(330, layer_table_handle)?;
                    w.write_str(100, SubclassMarker::DICTIONARY)?;
                    w.write_i16(281, 1)?;
                    if let Some(existing_rec) = doc.object_database.get(xdict_h) {
                        if let DxfDatabaseObjectPayload::Dictionary(existing_dict) =
                            &existing_rec.payload
                        {
                            for entry in &existing_dict.entries {
                                if !entry.name.eq_ignore_ascii_case("ACAD_LAYERSTATES") {
                                    w.write_str(3, &entry.name)?;
                                    w.write_str(350, &entry.target_handle)?;
                                }
                            }
                        }
                    }
                    w.write_str(3, "ACAD_LAYERSTATES")?;
                    w.write_str(360, states_dict_h)?;
                }
                if !emitted.contains(&states_dict_h.to_ascii_uppercase()) {
                    w.write_str(0, DxfObjectCode::DICTIONARY)?;
                    w.write_str(5, states_dict_h)?;
                    mark_emitted(&mut emitted, states_dict_h);
                    w.write_str(330, xdict_h)?;
                    w.write_str(100, SubclassMarker::DICTIONARY)?;
                    w.write_i16(281, 1)?;
                    let mut state_handles: Vec<(String, &crate::objects::LayerState)> =
                        Vec::with_capacity(doc.layer_states.len());
                    for ls in doc.layer_states.iter() {
                        let sh = ls
                            .handle()
                            .map(str::to_string)
                            .unwrap_or_else(|| Self::next_synth_handle(handle_seed));
                        w.write_str(3, ls.name())?;
                        w.write_str(350, &sh)?;
                        state_handles.push((sh, ls));
                    }
                    for (sh, ls) in state_handles {
                        if emitted.contains(&sh.to_ascii_uppercase()) {
                            continue;
                        }
                        w.write_str(0, DxfObjectCode::XRECORD)?;
                        w.write_str(5, &sh)?;
                        mark_emitted(&mut emitted, &sh);
                        Self::write_object_reactors_and_xdict(
                            &ls.table.object,
                            &[states_dict_h.to_string()],
                            w,
                        )?;
                        w.write_str(330, states_dict_h)?;
                        w.write_str(100, "AcDbXrecord")?;
                        w.write_i16(280, 1)?;
                        w.write_i32(91, ls.restore_mask)?;
                        w.write_str(301, &ls.description)?;
                        w.write_bool(290, ls.paper_space)?;
                        w.write_str(302, &ls.current_layer)?;
                        for prop in ls.properties.values() {
                            if let Some(layer_h) = doc
                                .layers
                                .get(&prop.name)
                                .and_then(|l| l.table.object.handle.as_deref())
                                .filter(|h| !h.trim().is_empty())
                            {
                                w.write_str(330, layer_h)?;
                            } else {
                                w.write_str(8, &prop.name)?;
                            }
                            let mut lp_flags = crate::objects::LayerPropertiesFlags::NONE;
                            if !prop.is_visible {
                                lp_flags |= crate::objects::LayerPropertiesFlags::HIDDEN;
                            }
                            if prop.is_frozen {
                                lp_flags |= crate::objects::LayerPropertiesFlags::FROZEN;
                            }
                            if prop.is_locked {
                                lp_flags |= crate::objects::LayerPropertiesFlags::LOCKED;
                            }
                            if prop.plot {
                                lp_flags |= crate::objects::LayerPropertiesFlags::PLOT;
                            }
                            w.write_i32(90, lp_flags.bits())?;
                            w.write_i16(62, prop.color.index.abs())?;
                            w.write_i16(370, prop.lineweight.as_i16())?;
                            if !prop.linetype.is_empty() {
                                if let Some(lt_h) = doc
                                    .linetypes
                                    .get(&prop.linetype)
                                    .and_then(|lt| lt.table.object.handle.as_deref())
                                    .filter(|h| !h.trim().is_empty())
                                {
                                    w.write_str(331, lt_h)?;
                                } else {
                                    w.write_str(6, &prop.linetype)?;
                                }
                            }
                            {
                                let alpha_val = prop.transparency.stored_alpha_value().unwrap_or_else(
                                    || {
                                        if prop.transparency.is_by_layer()
                                            || prop.transparency.value() == 0
                                        {
                                            0
                                        } else {
                                            prop.transparency.to_alpha_value()
                                        }
                                    },
                                );
                                w.write_i32(440, alpha_val)?;
                            }
                            if prop.color.use_true_color {
                                w.write_i32(92, prop.color.to_true_color())?;
                            }
                        }
                        Self::write_xdata(&ls.table.object, w)?;
                    }
                }
            }
        }

        // WipeoutVariables
        if let Some(wv) = &doc.wipeout_variables {
            let h = wipeout_vars_handle
                .as_deref()
                .unwrap_or_else(|| wv.object.handle.as_deref().unwrap_or("0"));
            w.write_str(0, "WIPEOUTVARIABLES")?;
            if !h.is_empty() && h != "0" {
                w.write_str(5, h)?;
                mark_emitted(&mut emitted, h);
            }
            Self::write_object_reactors_and_xdict(&wv.object, &[], w)?;
            w.write_str(330, wv.object.owner_handle.as_deref().unwrap_or(&root_h))?;
            w.write_str(100, "AcDbWipeoutVariables")?;
            w.write_i16(70, wv.display_frame)?;
            Self::write_xdata(&wv.object, w)?;
        }

        // Additional registered objects from doc.object_database (deduplicated by handle)
        for rec in doc.object_database.items() {
            let rec_key = rec.handle.trim().to_ascii_uppercase();
            if !rec_key.is_empty()
                && (rec.handle.eq_ignore_ascii_case(&root_h) || emitted.contains(&rec_key))
            {
                continue;
            }
            let owner = rec.owner_handle.as_deref().unwrap_or(&root_h);
            match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(dict) => {
                    w.write_str(0, DxfObjectCode::DICTIONARY)?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &dict.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, SubclassMarker::DICTIONARY)?;
                    if dict.is_hard_owner {
                        w.write_i16(280, 1)?;
                    }
                    w.write_i16(281, dict.cloning_flags as i16)?;
                    for entry in &dict.entries {
                        w.write_str(3, &entry.name)?;
                        w.write_str(if entry.hard_owner { 360 } else { 350 }, &entry.target_handle)?;
                    }
                    Self::write_xdata(&dict.object, w)?;
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(dwd) => {
                    w.write_str(0, "ACDBDICTIONARYWDFLT")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &dwd.dictionary.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, SubclassMarker::DICTIONARY)?;
                    if dwd.dictionary.is_hard_owner {
                        w.write_i16(280, 1)?;
                    }
                    w.write_i16(281, dwd.dictionary.cloning_flags as i16)?;
                    for entry in &dwd.dictionary.entries {
                        w.write_str(3, &entry.name)?;
                        w.write_str(if entry.hard_owner { 360 } else { 350 }, &entry.target_handle)?;
                    }
                    w.write_str(100, "AcDbDictionaryWithDefault")?;
                    if let Some(ref def_h) = dwd.default_entry_handle {
                        w.write_str(340, def_h)?;
                    }
                    Self::write_xdata(&dwd.dictionary.object, w)?;
                }
                DxfDatabaseObjectPayload::DictionaryVariable(dv) => {
                    w.write_str(0, "DICTIONARYVAR")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &dv.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "DictionaryVariables")?;
                    w.write_i16(280, dv.schema_number)?;
                    w.write_str(1, &dv.value)?;
                    Self::write_xdata(&dv.object, w)?;
                }
                DxfDatabaseObjectPayload::Placeholder(ph) => {
                    w.write_str(0, "ACDBPLACEHOLDER")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &ph.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    Self::write_xdata(&ph.object, w)?;
                }
                DxfDatabaseObjectPayload::WipeoutVariables(wv) => {
                    if doc.wipeout_variables.is_none() {
                        w.write_str(0, "WIPEOUTVARIABLES")?;
                        w.write_str(5, &rec.handle)?;
                        mark_emitted(&mut emitted, &rec.handle);
                        Self::write_object_reactors_and_xdict_opt(
                            &wv.object,
                            &rec.persistent_reactors,
                            rec.extension_dictionary.as_deref(),
                            w,
                        )?;
                        w.write_str(330, owner)?;
                        w.write_str(100, "AcDbWipeoutVariables")?;
                        w.write_i16(70, wv.display_frame)?;
                        Self::write_xdata(&wv.object, w)?;
                    }
                }
                DxfDatabaseObjectPayload::SpatialFilter(sf) => {
                    w.write_str(0, "SPATIAL_FILTER")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &sf.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbFilter")?;
                    w.write_str(100, "AcDbSpatialFilter")?;
                    w.write_i16(70, sf.boundary_points.len() as i16)?;
                    for pt in &sf.boundary_points {
                        w.write_f64(10, pt.x)?;
                        w.write_f64(20, pt.y)?;
                    }
                    w.write_f64(210, sf.extrusion_direction.x)?;
                    w.write_f64(220, sf.extrusion_direction.y)?;
                    w.write_f64(230, sf.extrusion_direction.z)?;
                    w.write_f64(11, sf.origin.x)?;
                    w.write_f64(21, sf.origin.y)?;
                    w.write_f64(31, sf.origin.z)?;
                    w.write_i16(71, i16::from(sf.is_clipping_enabled))?;
                    if sf.is_inverted {
                        w.write_bool(290, true)?;
                    }
                    if let Some(front) = sf.front_clipping_plane {
                        w.write_i16(72, 1)?;
                        w.write_f64(40, front)?;
                    } else {
                        w.write_i16(72, 0)?;
                    }
                    if let Some(back) = sf.back_clipping_plane {
                        w.write_i16(73, 1)?;
                        w.write_f64(41, back)?;
                    } else {
                        w.write_i16(73, 0)?;
                    }
                    for &v in &sf.inverse_block_transform {
                        w.write_f64(40, v)?;
                    }
                    for &v in &sf.block_transform {
                        w.write_f64(40, v)?;
                    }
                    Self::write_xdata(&sf.object, w)?;
                    if sf.is_inverted
                        && !sf
                            .object
                            .x_data
                            .keys()
                            .any(|k| k.eq_ignore_ascii_case("ACAD_XREC_ROUNDTRIP"))
                    {
                        w.write_str(1001, "ACAD_XREC_ROUNDTRIP")?;
                        w.write_i16(1070, 1410)?;
                        w.write_i16(1070, 1)?;
                    }
                }
                DxfDatabaseObjectPayload::XRecord(xr) => {
                    w.write_str(0, "XRECORD")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &xr.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbXrecord")?;
                    w.write_i16(280, xr.cloning_flags)?;
                    for tag in &xr.entries {
                        if tag.code == 999 && w.is_binary() {
                            continue;
                        }
                        match crate::io::DxfGroupCode::try_get_value_type(tag.code) {
                            Some(crate::io::DxfTagValueType::Double) => {
                                match tag.value.trim().parse::<f64>() {
                                    Ok(v) if v.is_finite() => w.write_f64(tag.code, v)?,
                                    _ if w.is_binary() => w.write_f64(tag.code, 0.0)?,
                                    _ => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(crate::io::DxfTagValueType::Int16) => {
                                match tag.value.trim().parse::<i16>() {
                                    Ok(v) => w.write_i16(tag.code, v)?,
                                    Err(_) if w.is_binary() => w.write_i16(tag.code, 0)?,
                                    Err(_) => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(crate::io::DxfTagValueType::Int32) => {
                                match tag.value.trim().parse::<i32>() {
                                    Ok(v) => w.write_i32(tag.code, v)?,
                                    Err(_) if w.is_binary() => w.write_i32(tag.code, 0)?,
                                    Err(_) => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(crate::io::DxfTagValueType::Int64) => {
                                match tag.value.trim().parse::<i64>() {
                                    Ok(v) => w.write_i64(tag.code, v)?,
                                    Err(_) if w.is_binary() => w.write_i64(tag.code, 0)?,
                                    Err(_) => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(crate::io::DxfTagValueType::Boolean) => {
                                match tag.value.trim().to_ascii_lowercase().as_str() {
                                    "1" | "true" => w.write_bool(tag.code, true)?,
                                    "0" | "false" => w.write_bool(tag.code, false)?,
                                    _ if w.is_binary() => w.write_bool(tag.code, false)?,
                                    _ => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(crate::io::DxfTagValueType::BinaryData) => {
                                match crate::io::decode_hex(tag.value.trim()) {
                                    Some(bytes) if bytes.is_empty() => {
                                        w.write_bytes(tag.code, &[])?;
                                    }
                                    Some(bytes) => {
                                        for chunk in bytes.chunks(127) {
                                            w.write_bytes(tag.code, chunk)?;
                                        }
                                    }
                                    None if w.is_binary() => w.write_bytes(tag.code, &[])?,
                                    None => w.write_str(tag.code, &tag.value)?,
                                }
                            }
                            Some(
                                crate::io::DxfTagValueType::String
                                | crate::io::DxfTagValueType::Handle,
                            ) => w.write_str(tag.code, &tag.value)?,
                            None => {
                                if !w.is_binary() {
                                    w.write_str(tag.code, &tag.value)?;
                                }
                            }
                        }
                    }
                    Self::write_xdata(&xr.object, w)?;
                }
                DxfDatabaseObjectPayload::SortentsTable(tbl) => {
                    w.write_str(0, "SORTENTSTABLE")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &tbl.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbSortentsTable")?;
                    if let Some(br) = tbl.block_record_handle.as_deref() {
                        w.write_str(330, br)?;
                    }
                    for entry in &tbl.entries {
                        w.write_str(331, &entry.entity_handle)?;
                        w.write_str(5, &entry.sort_handle)?;
                    }
                    Self::write_xdata(&tbl.object, w)?;
                }
                DxfDatabaseObjectPayload::IdBuffer(buf) => {
                    w.write_str(0, "IDBUFFER")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &buf.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbIdBuffer")?;
                    for h in &buf.object_handles {
                        w.write_str(330, h)?;
                    }
                    Self::write_xdata(&buf.object, w)?;
                }
                DxfDatabaseObjectPayload::PlotSettings(ps) => {
                    w.write_str(0, "PLOTSETTINGS")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &ps.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    let mut effective = ps.settings.clone();
                    if effective.page_setup_name.is_empty() && !ps.page_setup_name.is_empty() {
                        effective.page_setup_name = ps.page_setup_name.clone();
                    }
                    Self::write_plot_settings_subclass(&effective, w)?;
                    Self::write_xdata(&ps.object, w)?;
                }
                DxfDatabaseObjectPayload::Field(field) => {
                    w.write_str(0, "FIELD")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &field.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbField")?;
                    w.write_str(1, &field.evaluator_id)?;
                    if field.field_code.chars().count() <= 250 {
                        w.write_str(2, &field.field_code)?;
                    } else {
                        let chars: Vec<char> = field.field_code.chars().collect();
                        let chunk_count = chars.len().div_ceil(250);
                        for (ci, chunk) in chars.chunks(250).enumerate() {
                            let s: String = chunk.iter().collect();
                            let code = if ci + 1 < chunk_count { 3 } else { 2 };
                            w.write_str(code, &s)?;
                        }
                    }
                    if !field.child_handles.is_empty() {
                        w.write_i32(90, field.child_handles.len() as i32)?;
                        for ch in &field.child_handles {
                            w.write_str(360, ch)?;
                        }
                    }
                    if !field.object_ids.is_empty() {
                        w.write_i32(97, field.object_ids.len() as i32)?;
                        for oid in &field.object_ids {
                            w.write_str(331, oid)?;
                        }
                    }
                    if !field.format_string.is_empty() {
                        w.write_str(4, &field.format_string)?;
                    }
                    if field.evaluation_option != 0 {
                        w.write_i32(91, field.evaluation_option)?;
                    }
                    if field.filing_option != 0 {
                        w.write_i32(92, field.filing_option)?;
                    }
                    if field.field_state != 0 {
                        w.write_i32(94, field.field_state)?;
                    }
                    if let Some(status) = field.eval_status_raw {
                        w.write_i32(95, status)?;
                    }
                    if field.evaluation_error_code != 0 {
                        w.write_i32(96, field.evaluation_error_code)?;
                    }
                    if !field.evaluation_error_message.is_empty() {
                        w.write_str(300, &field.evaluation_error_message)?;
                    }
                    if !field.evaluated_text.is_empty() {
                        w.write_str(301, &field.evaluated_text)?;
                    }
                    for (code, val) in &field.ac_value_tags {
                        Self::write_typed_raw_tag(*code, val, w)?;
                    }
                    Self::write_xdata(&field.object, w)?;
                }
                DxfDatabaseObjectPayload::SpatialIndex(si) => {
                    w.write_str(0, "SPATIAL_INDEX")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &si.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbIndex")?;
                    w.write_f64(40, si.timestamp)?;
                    w.write_str(100, "AcDbSpatialIndex")?;
                    Self::write_xdata(&si.object, w)?;
                }
                DxfDatabaseObjectPayload::LayerIndex(li) => {
                    w.write_str(0, "LAYER_INDEX")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &li.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbIndex")?;
                    w.write_f64(40, li.timestamp)?;
                    w.write_str(100, "AcDbLayerIndex")?;
                    for (layer_name, count) in &li.entries {
                        w.write_str(8, layer_name)?;
                        w.write_i32(90, *count)?;
                    }
                    Self::write_xdata(&li.object, w)?;
                }
                DxfDatabaseObjectPayload::LightList(ll) => {
                    w.write_str(0, "LIGHTLIST")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &ll.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbLightList")?;
                    w.write_i32(90, ll.version)?;
                    w.write_i32(90, ll.entries.len() as i32)?;
                    for entry in &ll.entries {
                        w.write_str(5, &entry.light_handle)?;
                        w.write_str(1, &entry.light_name)?;
                    }
                    Self::write_xdata(&ll.object, w)?;
                }
                DxfDatabaseObjectPayload::SectionSettings(ss) => {
                    w.write_str(0, "SECTIONSETTINGS")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &ss.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbSectionSettings")?;
                    w.write_i32(90, ss.current_section_type)?;
                    w.write_i32(91, ss.type_settings.len() as i32)?;
                    for ts in &ss.type_settings {
                        w.write_str(1, "SectionTypeSettings")?;
                        w.write_i32(90, ts.section_type)?;
                        let gen_opts = if ts.generation_options != 0 {
                            ts.generation_options
                        } else {
                            i32::from(ts.is_generation_option)
                        };
                        w.write_i32(91, gen_opts)?;
                        w.write_i32(92, ts.source_objects.len() as i32)?;
                        for src in &ts.source_objects {
                            w.write_str(330, src)?;
                        }
                        w.write_str(331, ts.destination_block_handle.as_deref().unwrap_or("0"))?;
                        w.write_str(1, &ts.destination_file_name)?;
                        w.write_i32(93, ts.geometry_settings.len() as i32)?;
                        for (gi, g) in ts.geometry_settings.iter().enumerate() {
                            if gi == 0 || ts.repeat_geometry_markers {
                                w.write_str(2, "SectionGeometrySettings")?;
                            }
                            w.write_i32(90, g.section_type)?;
                            let gtype = if g.geometry_type != 0 {
                                g.geometry_type
                            } else {
                                g.geometry_value
                            };
                            w.write_i32(91, gtype)?;
                            let flags = if g.flags != 0 {
                                g.flags
                            } else if g.visible {
                                1
                            } else {
                                0
                            };
                            w.write_i32(92, flags)?;
                            let ccode = if g.color_code == 62 || g.color_code == 63 {
                                g.color_code as i16
                            } else {
                                63
                            };
                            w.write_i16(ccode, g.color_index)?;
                            let layer = if !g.layer.is_empty() {
                                g.layer.as_str()
                            } else {
                                g.layer_name.as_str()
                            };
                            w.write_str(8, layer)?;
                            let lt = if !g.linetype.is_empty() {
                                g.linetype.as_str()
                            } else {
                                g.linetype_name.as_str()
                            };
                            w.write_str(6, lt)?;
                            w.write_f64(40, g.linetype_scale)?;
                            w.write_str(1, &g.plot_style_name)?;
                            w.write_i16(370, g.lineweight)?;
                            w.write_i16(70, g.face_transparency as i16)?;
                            w.write_i16(71, g.edge_transparency as i16)?;
                            w.write_i16(72, g.hatch_pattern_type as i16)?;
                            let hp = if !g.hatch_pattern.is_empty() {
                                g.hatch_pattern.as_str()
                            } else {
                                g.hatch_pattern_name.as_str()
                            };
                            w.write_str(2, hp)?;
                            w.write_f64(41, g.hatch_angle)?;
                            w.write_f64(42, g.hatch_scale)?;
                            w.write_f64(43, g.hatch_spacing)?;
                            w.write_str(3, "SectionGeometrySettingsEnd")?;
                        }
                        w.write_str(3, "SectionTypeSettingsEnd")?;
                    }
                    Self::write_xdata(&ss.object, w)?;
                }
                DxfDatabaseObjectPayload::SectionManager(sm) => {
                    let obj_code = if !sm.object.code_name.is_empty() {
                        sm.object.code_name.as_str()
                    } else {
                        "SECTIONMANAGER"
                    };
                    w.write_str(0, obj_code)?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &sm.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbSectionManager")?;
                    w.write_i16(70, i16::from(sm.requires_full_update))?;
                    w.write_i32(90, sm.section_handles.len() as i32)?;
                    for sh in &sm.section_handles {
                        w.write_str(330, sh)?;
                    }
                    Self::write_xdata(&sm.object, w)?;
                }
                DxfDatabaseObjectPayload::DataTable(dt) => {
                    w.write_str(0, "DATATABLE")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &dt.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbDataTable")?;
                    w.write_i16(70, dt.version)?;
                    w.write_i32(90, dt.columns.len() as i32)?;
                    let row_count = if dt.row_count > 0 {
                        dt.row_count
                    } else {
                        dt.columns.first().map_or(0, |c| c.cells.len())
                    };
                    w.write_i32(91, row_count as i32)?;
                    w.write_str(1, &dt.name)?;
                    for col in &dt.columns {
                        w.write_i32(92, col.column_type)?;
                        w.write_str(2, &col.name)?;
                        for cell in &col.cells {
                            match cell {
                                crate::objects::DxfDataTableCell::Bool(b) => {
                                    w.write_i16(71, i16::from(*b))?;
                                }
                                crate::objects::DxfDataTableCell::Int32(v) => {
                                    w.write_i32(93, *v)?;
                                }
                                crate::objects::DxfDataTableCell::Double(v) => {
                                    w.write_f64(40, *v)?;
                                }
                                crate::objects::DxfDataTableCell::String(s) => {
                                    w.write_str(3, s)?;
                                }
                                crate::objects::DxfDataTableCell::Point2D(p) => {
                                    w.write_f64(10, p.x)?;
                                    w.write_f64(20, p.y)?;
                                    w.write_f64(30, 0.0)?;
                                }
                                crate::objects::DxfDataTableCell::Point3D(p) => {
                                    if col.column_type == 11 {
                                        w.write_f64(11, p.x)?;
                                        w.write_f64(21, p.y)?;
                                        w.write_f64(31, p.z)?;
                                    } else {
                                        w.write_f64(10, p.x)?;
                                        w.write_f64(20, p.y)?;
                                        w.write_f64(30, p.z)?;
                                    }
                                }
                                crate::objects::DxfDataTableCell::ObjectHandle(h) => {
                                    let hc = match col.column_type {
                                        5 => 331,
                                        6 => 360,
                                        7 => 350,
                                        8 => 340,
                                        _ => 330,
                                    };
                                    w.write_str(hc, h)?;
                                }
                                crate::objects::DxfDataTableCell::Unknown => {
                                    w.write_i32(93, 0)?;
                                }
                            }
                        }
                    }
                    Self::write_xdata(&dt.object, w)?;
                }
                DxfDatabaseObjectPayload::VbaProject(vp) => {
                    w.write_str(0, "VBA_PROJECT")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &vp.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbVbaProject")?;
                    w.write_i32(90, vp.data.len() as i32)?;
                    for chunk in vp.data.chunks(127) {
                        w.write_bytes(310, chunk)?;
                    }
                    Self::write_xdata(&vp.object, w)?;
                }
                DxfDatabaseObjectPayload::DimAssoc(da) => {
                    w.write_str(0, "DIMASSOC")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &da.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbDimAssoc")?;
                    w.write_str(330, da.dimension_handle.as_deref().unwrap_or("0"))?;
                    w.write_i32(90, da.associativity_flags)?;
                    w.write_i16(70, i16::from(da.trans_space))?;
                    w.write_i16(71, da.rotated_dim_type)?;
                    for pr in &da.point_refs {
                        w.write_str(1, "AcDbOsnapPointRef")?;
                        w.write_i16(72, pr.osnap_type)?;
                        w.write_str(331, pr.main_entity_handle.as_deref().unwrap_or("0"))?;
                        w.write_i16(73, pr.subentity_type)?;
                        w.write_i32(91, pr.gs_marker)?;
                        w.write_f64(10, pr.osnap_point.x)?;
                        w.write_f64(20, pr.osnap_point.y)?;
                        w.write_f64(30, pr.osnap_point.z)?;
                        w.write_f64(40, pr.near_param)?;
                        w.write_i16(75, 0)?;
                    }
                    Self::write_xdata(&da.object, w)?;
                }
                DxfDatabaseObjectPayload::LayerFilter(lf) => {
                    w.write_str(0, "LAYER_FILTER")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &lf.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbFilter")?;
                    w.write_str(100, "AcDbLayerFilter")?;
                    for ln in &lf.layer_names {
                        w.write_str(8, ln)?;
                    }
                    Self::write_io_tags(&lf.extra_tags, w)?;
                    Self::write_xdata(&lf.object, w)?;
                }
                DxfDatabaseObjectPayload::ObjectPtr(op) => {
                    w.write_str(0, "OBJECT_PTR")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &op.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    Self::write_io_tags(&op.extra_tags, w)?;
                    Self::write_xdata(&op.object, w)?;
                }
                DxfDatabaseObjectPayload::CellStyleMap(csm) => {
                    w.write_str(0, "CELLSTYLEMAP")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &csm.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbCellStyleMap")?;
                    w.write_i32(90, csm.cell_style_count)?;
                    Self::write_io_tags(&csm.extra_tags, w)?;
                    Self::write_xdata(&csm.object, w)?;
                }
                DxfDatabaseObjectPayload::TableContent(tc) => {
                    w.write_str(0, "TABLECONTENT")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &tc.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbLinkedData")?;
                    w.write_str(1, &tc.name)?;
                    if !tc.description.is_empty() {
                        w.write_str(300, &tc.description)?;
                    }
                    if let Some(ref sh) = tc.table_style_handle {
                        if let Some(tc_idx) = tc.extra_tags.iter().position(|t| {
                            t.code == 100
                                && t.value.as_str().eq_ignore_ascii_case("AcDbTableContent")
                        }) {
                            Self::write_io_tags(&tc.extra_tags[..=tc_idx], w)?;
                            w.write_str(340, sh)?;
                            Self::write_io_tags(&tc.extra_tags[tc_idx + 1..], w)?;
                        } else {
                            Self::write_io_tags(&tc.extra_tags, w)?;
                            w.write_str(100, "AcDbTableContent")?;
                            w.write_str(340, sh)?;
                        }
                    } else {
                        Self::write_io_tags(&tc.extra_tags, w)?;
                    }
                    Self::write_xdata(&tc.object, w)?;
                }
                DxfDatabaseObjectPayload::TableGeometry(tg) => {
                    w.write_str(0, "TABLEGEOMETRY")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &tg.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbTableGeometry")?;
                    w.write_i32(90, tg.num_rows)?;
                    w.write_i32(91, tg.num_columns)?;
                    w.write_i32(92, tg.num_cells)?;
                    Self::write_io_tags(&tg.extra_tags, w)?;
                    Self::write_xdata(&tg.object, w)?;
                }
                DxfDatabaseObjectPayload::FieldList(fl) => {
                    w.write_str(0, "FIELDLIST")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &fl.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbIdSet")?;
                    w.write_i32(90, fl.flags)?;
                    for fh in &fl.field_handles {
                        w.write_str(330, fh)?;
                    }
                    w.write_str(100, "AcDbFieldList")?;
                    Self::write_io_tags(&fl.extra_tags, w)?;
                    Self::write_xdata(&fl.object, w)?;
                }
                DxfDatabaseObjectPayload::Scale(sc) => {
                    w.write_str(0, "SCALE")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &sc.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbScale")?;
                    w.write_i16(70, sc.flags)?;
                    w.write_str(300, &sc.name)?;
                    w.write_f64(140, sc.paper_units)?;
                    w.write_f64(141, sc.drawing_units)?;
                    w.write_bool(290, sc.is_unit_scale)?;
                    Self::write_io_tags(&sc.extra_tags, w)?;
                    Self::write_xdata(&sc.object, w)?;
                }
                DxfDatabaseObjectPayload::Material(mat) => {
                    w.write_str(0, "MATERIAL")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &mat.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbMaterial")?;
                    w.write_str(1, &mat.name)?;
                    if !mat.description.is_empty() {
                        w.write_str(2, &mat.description)?;
                    }
                    if let Some(v) = mat.ambient_color_method {
                        w.write_i16(70, v)?;
                    }
                    if let Some(v) = mat.ambient_color_factor {
                        w.write_f64(40, v)?;
                    }
                    if let Some(v) = mat.ambient_color_value {
                        w.write_i32(90, v)?;
                    }
                    if let Some(v) = mat.diffuse_color_method {
                        w.write_i16(71, v)?;
                    }
                    if let Some(v) = mat.diffuse_color_factor {
                        w.write_f64(41, v)?;
                    }
                    if let Some(v) = mat.diffuse_color_value {
                        w.write_i32(91, v)?;
                    }
                    if let Some(v) = mat.opacity_percent {
                        w.write_f64(140, v)?;
                    }
                    Self::write_io_tags(&mat.extra_tags, w)?;
                    Self::write_xdata(&mat.object, w)?;
                }
                DxfDatabaseObjectPayload::VisualStyle(vs) => {
                    w.write_str(0, "VISUALSTYLE")?;
                    w.write_str(5, &rec.handle)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_object_reactors_and_xdict_opt(
                        &vs.object,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                    w.write_str(330, owner)?;
                    w.write_str(100, "AcDbVisualStyle")?;
                    w.write_str(2, &vs.description)?;
                    w.write_i16(70, vs.style_type)?;
                    if let Some(v) = vs.face_lighting_model {
                        w.write_i16(71, v)?;
                    }
                    if let Some(v) = vs.face_lighting_quality {
                        w.write_i16(72, v)?;
                    }
                    if let Some(v) = vs.face_color_mode {
                        w.write_i16(73, v)?;
                    }
                    if let Some(v) = vs.face_opacity {
                        w.write_f64(40, v)?;
                    }
                    w.write_bool(291, vs.is_internal_only)?;
                    Self::write_io_tags(&vs.extra_tags, w)?;
                    Self::write_xdata(&vs.object, w)?;
                }
                DxfDatabaseObjectPayload::MLeaderStyle(ms) => {
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_mleader_style_record(
                        doc,
                        ms,
                        Some(rec.handle.as_str()),
                        owner,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        default_text_style_handle,
                        w,
                    )?;
                }
                DxfDatabaseObjectPayload::TableStyle(ts) => {
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_table_style_record(
                        ts,
                        Some(rec.handle.as_str()),
                        owner,
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                DxfDatabaseObjectPayload::GeoData(geo) => {
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_geo_data_record(
                        geo,
                        Some(rec.handle.as_str()),
                        rec.owner_handle.as_deref(),
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                DxfDatabaseObjectPayload::Sun(sun) => {
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_sun_record(
                        sun,
                        Some(rec.handle.as_str()),
                        rec.owner_handle.as_deref(),
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                DxfDatabaseObjectPayload::SunStudy(ss) => {
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_sun_study_record(
                        ss,
                        Some(rec.handle.as_str()),
                        rec.owner_handle.as_deref(),
                        &rec.persistent_reactors,
                        rec.extension_dictionary.as_deref(),
                        w,
                    )?;
                }
                DxfDatabaseObjectPayload::Opaque(opaque)
                    if !opaque.object.code_name.is_empty() =>
                {
                    w.write_str(0, &opaque.object.code_name)?;
                    mark_emitted(&mut emitted, &rec.handle);
                    Self::write_io_tags(&opaque.tags, w)?;
                }
                _ => {}
            }
        }

        // Synthesize IMAGEDEF_REACTOR objects for Image entities whose reactor wasn't already emitted
        let mut emit_image_reactor = |ent: &EntityObject, w: &mut dyn ICodeValueWriter| -> Result<()> {
            if let EntityObject::Image(img) = ent {
                let rh_opt = img
                    .common
                    .handle()
                    .and_then(|ih| image_reactor_map.get(&ih.trim().to_ascii_uppercase()))
                    .map(String::as_str)
                    .or_else(|| {
                        img.reactor_handle
                            .as_deref()
                            .filter(|rh| !rh.trim().is_empty())
                    });
                if let Some(rh) = rh_opt {
                    if !rh.is_empty() && !emitted.contains(&rh.to_ascii_uppercase()) {
                        w.write_str(0, DxfObjectCode::IMAGE_DEF_REACTOR)?;
                        w.write_str(5, rh)?;
                        mark_emitted(&mut emitted, rh);
                        if let Some(ref ih) = img.common.object.handle {
                            w.write_str(330, ih)?;
                        }
                        w.write_str(100, SubclassMarker::RASTER_IMAGE_DEF_REACTOR)?;
                        w.write_i32(90, 2)?;
                        if let Some(ref ih) = img.common.object.handle {
                            w.write_str(330, ih)?;
                        }
                    }
                }
            }
            Ok(())
        };
        for ent in doc.entities.all() {
            emit_image_reactor(ent, w)?;
        }
        for blk in doc.blocks.iter() {
            for ent in &blk.entities {
                emit_image_reactor(ent, w)?;
            }
        }

        Self::end_section(w)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_mleader_style_record(
        doc: &DxfDocument,
        ms: &crate::objects::DxfMLeaderStyle,
        handle: Option<&str>,
        owner: &str,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        default_text_style_handle: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, "MLEADERSTYLE")?;
        if let Some(h) = handle {
            if !h.is_empty() {
                w.write_str(5, h)?;
            }
        }
        Self::write_object_reactors_and_xdict_opt(
            &ms.table.object,
            extra_reactors,
            extra_xdict,
            w,
        )?;
        w.write_str(330, owner)?;
        w.write_str(100, "AcDbMLeaderStyle")?;
        w.write_i16(179, ms.text_top_attachment)?;
        w.write_str(300, &ms.description)?;
        w.write_i16(170, ms.content_type as i16)?;
        w.write_i16(171, ms.leader_line_weight as i16)?;
        w.write_i16(172, ms.draw_leader_order_type)?;
        w.write_i16(173, ms.leader_line_type)?;
        w.write_i32(90, ms.max_leader_segment_points)?;
        w.write_f64(40, ms.first_segment_angle_constraint)?;
        w.write_f64(41, ms.second_segment_angle_constraint)?;
        w.write_i32(91, Self::encode_ac_cm_entity_color(ms.leader_line_color))?;
        let lt_h = ms.leader_linetype_handle.as_deref().or_else(|| {
            doc.linetypes
                .get(&ms.leader_linetype)
                .and_then(|l| l.handle())
        });
        if let Some(h) = lt_h {
            if !h.is_empty() {
                w.write_str(340, h)?;
            }
        }
        w.write_bool(290, ms.enable_landing)?;
        w.write_f64(42, ms.landing_gap)?;
        w.write_bool(291, ms.enable_dogleg)?;
        w.write_f64(43, ms.dogleg_length)?;
        if let Some(ref ah) = ms.arrow_head_handle {
            if !ah.is_empty() {
                w.write_str(341, ah)?;
            }
        }
        w.write_f64(44, ms.arrow_size)?;
        if !ms.default_text.is_empty() {
            w.write_str(302, &ms.default_text)?;
        }
        if let Some(ts_h) = ms
            .text_style_handle
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                doc.text_styles
                    .get(&ms.text_style)
                    .and_then(|s| s.handle())
            })
            .or(default_text_style_handle)
        {
            w.write_str(342, ts_h)?;
        }
        w.write_i16(174, ms.text_left_attachment)?;
        w.write_i16(178, ms.text_right_attachment)?;
        w.write_i16(175, ms.text_angle_type)?;
        w.write_i16(176, ms.text_alignment)?;
        w.write_i32(92, Self::encode_ac_cm_entity_color(ms.text_color))?;
        w.write_f64(45, ms.text_height)?;
        w.write_bool(292, ms.enable_frame_text)?;
        w.write_bool(297, ms.text_always_left_justify)?;
        w.write_f64(46, ms.align_space)?;
        if let Some(ref bh) = ms.block_content_handle {
            if !bh.is_empty() {
                w.write_str(343, bh)?;
            }
        }
        w.write_i32(93, Self::encode_ac_cm_entity_color(ms.block_color))?;
        w.write_f64(47, ms.block_scale_x)?;
        w.write_f64(48, ms.block_scale_y)?;
        w.write_f64(49, ms.block_scale_z)?;
        w.write_bool(293, ms.enable_block_scale)?;
        w.write_f64(140, ms.block_rotation)?;
        w.write_bool(294, ms.enable_block_rotation)?;
        w.write_i16(177, ms.block_connection_type)?;
        w.write_f64(142, ms.scale)?;
        w.write_bool(295, ms.overwrite_property_value)?;
        w.write_bool(296, ms.is_annotative)?;
        w.write_f64(143, ms.break_size)?;
        if let Some(v) = ms.text_attachment_direction {
            w.write_i16(271, v)?;
        }
        if let Some(v) = ms.text_bottom_attachment_272 {
            w.write_i16(272, v)?;
        }
        if let Some(v) = ms.text_top_attachment_273 {
            w.write_i16(273, v)?;
        }
        Self::write_xdata(&ms.table.object, w)
    }

    fn write_table_style_record(
        ts: &crate::objects::DxfTableStyle,
        handle: Option<&str>,
        owner: &str,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, "TABLESTYLE")?;
        if let Some(h) = handle {
            if !h.is_empty() {
                w.write_str(5, h)?;
            }
        }
        Self::write_object_reactors_and_xdict_opt(
            &ts.table.object,
            extra_reactors,
            extra_xdict,
            w,
        )?;
        w.write_str(330, owner)?;
        w.write_str(100, "AcDbTableStyle")?;
        let desc = if !ts.description.is_empty() {
            ts.description.as_str()
        } else {
            ts.name()
        };
        w.write_str(3, desc)?;
        w.write_i16(70, ts.flow_direction)?;
        w.write_f64(40, ts.horizontal_cell_margin)?;
        w.write_f64(41, ts.vertical_cell_margin)?;
        w.write_i16(280, i16::from(ts.suppress_title))?;
        w.write_i16(281, i16::from(ts.suppress_header))?;
        if let Some(csm) = ts
            .cell_style_map
            .as_deref()
            .or(ts.stored_cell_style_map.as_deref())
        {
            if !csm.is_empty() {
                w.write_str(360, csm)?;
            }
        }
        for row in &ts.rows {
            w.write_str(7, &row.text_style)?;
            w.write_f64(140, row.text_height)?;
            w.write_i16(170, row.alignment)?;
            if let Some(c) = row.text_color {
                w.write_i16(62, c.index)?;
            }
            if let Some(c) = row.fill_color {
                w.write_i16(63, c.index)?;
            }
            w.write_i16(283, i16::from(row.fill_enabled))?;
            w.write_i32(90, row.data_types.data_type)?;
            w.write_i32(91, row.data_types.unit_type)?;
            let borders = row.borders.values();
            for (bi, border) in borders.iter().enumerate() {
                let i = bi as i16;
                w.write_i16(274 + i, border.lineweight)?;
                w.write_i16(284 + i, i16::from(border.visible))?;
                if let Some(c) = border.color {
                    w.write_i16(64 + i, c.index)?;
                }
            }
        }
        Self::write_xdata(&ts.table.object, w)
    }

    fn write_geo_data_record(
        geo: &crate::objects::DxfGeoData,
        handle: Option<&str>,
        owner: Option<&str>,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, "GEODATA")?;
        if let Some(h) = handle {
            if !h.is_empty() {
                w.write_str(5, h)?;
            }
        }
        Self::write_object_reactors_and_xdict_opt(
            &geo.object,
            extra_reactors,
            extra_xdict,
            w,
        )?;
        if let Some(owner_h) = owner {
            if !owner_h.is_empty() {
                w.write_str(330, owner_h)?;
            }
        }
        w.write_str(100, "AcDbGeoData")?;
        w.write_i32(90, geo.version)?;
        if let Some(hb) = &geo.host_block_handle {
            w.write_str(330, hb)?;
        }
        w.write_i16(70, geo.design_coordinates_type)?;
        w.write_f64(10, geo.design_point.x)?;
        w.write_f64(20, geo.design_point.y)?;
        w.write_f64(30, geo.design_point.z)?;
        w.write_f64(11, geo.reference_point.x)?;
        w.write_f64(21, geo.reference_point.y)?;
        w.write_f64(31, geo.reference_point.z)?;
        w.write_f64(40, geo.horizontal_unit_scale)?;
        w.write_i32(91, geo.horizontal_units)?;
        w.write_f64(41, geo.vertical_unit_scale)?;
        w.write_i32(92, geo.vertical_units)?;
        w.write_f64(210, geo.up_direction.x)?;
        w.write_f64(220, geo.up_direction.y)?;
        w.write_f64(230, geo.up_direction.z)?;
        w.write_f64(12, geo.north_direction.x)?;
        w.write_f64(22, geo.north_direction.y)?;
        w.write_i32(95, geo.scale_estimation_method)?;
        w.write_f64(141, geo.user_scale_factor)?;
        w.write_bool(294, geo.sea_level_correction)?;
        w.write_f64(46, geo.coordinate_projection_radius)?;
        if !geo.coordinate_system_definition.is_empty() {
            let chars: Vec<char> = geo.coordinate_system_definition.chars().collect();
            let chunk_count = chars.len().div_ceil(255);
            for (i, chunk) in chars.chunks(255).enumerate() {
                let s: String = chunk.iter().collect();
                let code = if i + 1 < chunk_count { 303 } else { 301 };
                w.write_str(code, &s)?;
            }
        }
        if !geo.geo_rss_tag.is_empty() {
            w.write_str(302, &geo.geo_rss_tag)?;
        }
        if !geo.observation_from_tag.is_empty() {
            w.write_str(305, &geo.observation_from_tag)?;
        }
        if !geo.observation_to_tag.is_empty() {
            w.write_str(306, &geo.observation_to_tag)?;
        }
        if !geo.observation_coverage_tag.is_empty() {
            w.write_str(307, &geo.observation_coverage_tag)?;
        }
        if !geo.mesh_points.is_empty() {
            w.write_i32(93, geo.mesh_points.len() as i32)?;
            for pt in &geo.mesh_points {
                w.write_f64(13, pt.source_x)?;
                w.write_f64(23, pt.source_y)?;
                w.write_f64(14, pt.target_x)?;
                w.write_f64(24, pt.target_y)?;
            }
        }
        if !geo.mesh_faces.is_empty() {
            w.write_i32(96, geo.mesh_faces.len() as i32)?;
            for face in &geo.mesh_faces {
                w.write_i32(97, face.index1)?;
                w.write_i32(98, face.index2)?;
                w.write_i32(99, face.index3)?;
            }
        }
        Self::write_xdata(&geo.object, w)
    }

    fn write_sun_record(
        sun: &crate::objects::DxfSun,
        handle: Option<&str>,
        owner: Option<&str>,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, "SUN")?;
        if let Some(h) = handle {
            if !h.is_empty() {
                w.write_str(5, h)?;
            }
        }
        Self::write_object_reactors_and_xdict_opt(
            &sun.object,
            extra_reactors,
            extra_xdict,
            w,
        )?;
        if let Some(owner_h) = owner {
            if !owner_h.is_empty() {
                w.write_str(330, owner_h)?;
            }
        }
        w.write_str(100, "AcDbSun")?;
        w.write_i32(90, sun.version)?;
        w.write_bool(290, sun.status)?;
        w.write_i16(63, sun.color.index)?;
        if sun.color.use_true_color {
            w.write_i32(421, sun.color.to_true_color())?;
        }
        w.write_f64(40, sun.intensity)?;
        w.write_bool(291, sun.shadows)?;
        w.write_i32(91, sun.julian_day)?;
        w.write_i32(92, sun.time_milliseconds)?;
        w.write_bool(292, sun.daylight_savings)?;
        w.write_i16(70, sun.shadow_type as i16)?;
        w.write_i16(71, sun.shadow_map_size)?;
        w.write_i16(280, sun.shadow_softness)?;
        Self::write_xdata(&sun.object, w)
    }

    fn write_sun_study_record(
        ss: &crate::objects::DxfStoredSunStudy,
        handle: Option<&str>,
        owner: Option<&str>,
        extra_reactors: &[String],
        extra_xdict: Option<&str>,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, "SUNSTUDY")?;
        if let Some(h) = handle {
            if !h.is_empty() {
                w.write_str(5, h)?;
            }
        }
        Self::write_object_reactors_and_xdict_opt(
            &ss.object,
            extra_reactors,
            extra_xdict,
            w,
        )?;
        if let Some(owner_h) = owner {
            if !owner_h.is_empty() {
                w.write_str(330, owner_h)?;
            }
        }
        w.write_str(100, "AcDbSunStudy")?;
        w.write_i32(90, ss.version)?;
        w.write_str(1, &ss.name)?;
        w.write_str(2, &ss.description)?;
        w.write_i16(70, ss.output_type)?;
        w.write_str(3, &ss.sheet_set_name)?;
        w.write_bool(290, ss.use_subset)?;
        w.write_str(4, &ss.sheet_subset_name)?;
        w.write_bool(291, ss.select_dates_from_calendar)?;
        for &(day, secs) in &ss.julian_dates {
            w.write_i32(91, day)?;
            w.write_i32(91, secs)?;
        }
        w.write_i32(93, ss.start_time_seconds)?;
        w.write_i32(94, ss.end_time_seconds)?;
        w.write_i32(95, ss.interval_seconds)?;
        if !ss.raw_hour_flags.is_empty() {
            w.write_i32(96, ss.raw_hour_flags.len() as i32)?;
            for &hf in &ss.raw_hour_flags {
                w.write_i32(97, hf)?;
            }
        }
        if let Some(ref ps_h) = ss.page_setup {
            if !ps_h.is_empty() {
                w.write_str(340, ps_h)?;
            }
        }
        if let Some(ref ts_h) = ss.text_style_handle {
            if !ts_h.is_empty() {
                w.write_str(341, ts_h)?;
            }
        }
        if let Some(ref vw_h) = ss.view_handle {
            if !vw_h.is_empty() {
                w.write_str(342, vw_h)?;
            }
        }
        if let Some(ref vs_h) = ss.visual_style_handle {
            if !vs_h.is_empty() {
                w.write_str(343, vs_h)?;
            }
        }
        w.write_bool(293, ss.lock_view_viewport)?;
        w.write_i16(74, ss.shade_plot_type)?;
        w.write_i16(75, ss.viewports_per_page as i16)?;
        w.write_f64(40, ss.spacing_between_viewports)?;
        Self::write_xdata(&ss.object, w)
    }

    fn write_io_tags(
        tags: &[crate::io::dxf_tag::DxfTag],
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        for tag in tags {
            if matches!(tag.value, CodeValue::None) {
                continue;
            }
            if w.is_binary() {
                if tag.code == 999 {
                    continue;
                }
                match crate::io::DxfGroupCode::try_get_value_type(tag.code) {
                    Some(crate::io::DxfTagValueType::Double) => {
                        let v = tag.value.as_f64();
                        w.write_f64(tag.code, if v.is_finite() { v } else { 0.0 })?;
                    }
                    Some(crate::io::DxfTagValueType::Int16) => {
                        w.write_i16(tag.code, tag.value.as_i16())?;
                    }
                    Some(crate::io::DxfTagValueType::Int32) => {
                        w.write_i32(tag.code, tag.value.as_i32())?;
                    }
                    Some(crate::io::DxfTagValueType::Int64) => {
                        w.write_i64(tag.code, tag.value.as_i64())?;
                    }
                    Some(crate::io::DxfTagValueType::Boolean) => {
                        w.write_bool(tag.code, tag.value.as_bool())?;
                    }
                    Some(crate::io::DxfTagValueType::BinaryData) => {
                        let owned;
                        let bytes: &[u8] = match &tag.value {
                            CodeValue::Bytes(b) => b.as_slice(),
                            CodeValue::String(s) => {
                                owned = crate::io::decode_hex(s.trim()).unwrap_or_default();
                                owned.as_slice()
                            }
                            _ => &[],
                        };
                        if bytes.is_empty() {
                            w.write_bytes(tag.code, &[])?;
                        } else {
                            for chunk in bytes.chunks(127) {
                                w.write_bytes(tag.code, chunk)?;
                            }
                        }
                    }
                    Some(
                        crate::io::DxfTagValueType::String | crate::io::DxfTagValueType::Handle,
                    ) => match &tag.value {
                        CodeValue::String(s) => w.write_str(tag.code, s)?,
                        other => w.write_str(tag.code, &other.to_string_value())?,
                    },
                    None => {}
                }
                continue;
            }
            match &tag.value {
                CodeValue::String(s) => {
                    if crate::io::DxfGroupCode::try_get_value_type(tag.code)
                        == Some(crate::io::DxfTagValueType::BinaryData)
                    {
                        let bytes = crate::io::decode_hex(s.trim()).unwrap_or_default();
                        if bytes.is_empty() {
                            w.write_bytes(tag.code, &[])?;
                        } else {
                            for chunk in bytes.chunks(127) {
                                w.write_bytes(tag.code, chunk)?;
                            }
                        }
                    } else {
                        w.write_str(tag.code, s)?;
                    }
                }
                CodeValue::Double(d) => {
                    w.write_f64(tag.code, if d.is_finite() { *d } else { 0.0 })?;
                }
                CodeValue::Int16(v) => w.write_i16(tag.code, *v)?,
                CodeValue::Int32(v) => w.write_i32(tag.code, *v)?,
                CodeValue::Int64(v) => w.write_i64(tag.code, *v)?,
                CodeValue::Bool(b) => w.write_bool(tag.code, *b)?,
                CodeValue::Byte(b) => w.write_byte(tag.code, *b)?,
                CodeValue::Bytes(bytes) => {
                    if bytes.is_empty() {
                        w.write_bytes(tag.code, &[])?;
                    } else {
                        for chunk in bytes.chunks(127) {
                            w.write_bytes(tag.code, chunk)?;
                        }
                    }
                }
                CodeValue::None => {}
            }
        }
        Ok(())
    }

    fn write_thumbnail(doc: &DxfDocument, w: &mut dyn ICodeValueWriter) -> Result<()> {
        Self::begin_section(w, DxfObjectCode::THUMBNAIL_IMAGE_SECTION)?;
        w.write_i32(90, doc.thumbnail_image.len() as i32)?;
        for chunk in doc.thumbnail_image.chunks(127) {
            w.write_bytes(310, chunk)?;
        }
        Self::end_section(w)
    }
}
