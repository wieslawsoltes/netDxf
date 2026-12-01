#![forbid(unsafe_code)]

use netdxf::blocks::Block;
use netdxf::entities::{
    Dimension, DimensionBlock, DimensionType, DxfTag, EntityObject, Line, MText,
    MTextBackgroundFill, MTextBackgroundFillFlags, MTextColumnStorage, MTextColumnType,
    MTextColumns, OrdinateDimensionAxis,
};
use netdxf::header::DxfVersion;
use netdxf::objects::{
    DxfDatabaseObjectPayload, DxfGeoData, DxfIdBuffer, DxfMLeaderStyle, DxfObjectDatabase,
    DxfPlotSettingsObject, DxfSectionSettings, DxfSortOrderEntry, DxfSortentsTable,
    DxfSpatialFilter, DxfStoredField, DxfStoredSectionManager, DxfSun, DxfWipeoutVariables,
    DxfXRecord, LayerState,
};
use netdxf::tables::{
    DimensionStyle, DimensionStyleTolerancesDisplayMethod, Layer,
};
use netdxf::{AciColor, DxfDocument, Transparency, Vector2, Vector3};

#[test]
fn mtext_columns_and_background_fill_wire_roundtrip() {
    for &(storage, version, is_binary) in &[
        (MTextColumnStorage::Direct, DxfVersion::AutoCad2007, false),
        (MTextColumnStorage::Direct, DxfVersion::AutoCad2018, true),
        (MTextColumnStorage::Embedded, DxfVersion::AutoCad2018, false),
        (MTextColumnStorage::LegacyLinked, DxfVersion::AutoCad2018, false),
    ] {
        let mut doc = DxfDocument::with_version(version);
        let mut mt = MText::new("Alpha\\PBeta", Vector3::new(10.0, 20.0, 0.0), 3.5);
        mt.columns = Some(MTextColumns {
            column_type: MTextColumnType::Static,
            storage,
            count: 2,
            flow_reversed: true,
            auto_height: false,
            width: 35.0,
            gutter: 4.5,
            defined_height: 22.0,
            stored_total_width: Some(74.5),
            heights: vec![22.0, 18.0],
            embedded_insertion_point: if storage == MTextColumnStorage::Embedded {
                Some(Vector3::new(10.0, 20.0, 0.0))
            } else {
                None
            },
            embedded_reference_width: if storage == MTextColumnStorage::Embedded {
                Some(74.5)
            } else {
                None
            },
            embedded_text_direction: if storage == MTextColumnStorage::Embedded {
                Some(Vector3::UNIT_X)
            } else {
                None
            },
            linked_columns: Vec::new(),
        });
        let mut bg = MTextBackgroundFill::from_color(
            AciColor::from_index(4).expect("aci 4"),
            1.4,
        );
        bg.transparency = Some(Transparency::new(30).expect("transparency"));
        mt.background_fill = Some(bg);
        doc.entities.add(EntityObject::MText(Box::new(mt)));

        let bytes = doc.save_to_bytes(is_binary).expect("save mtext");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload mtext");
        let loaded_mt = reloaded
            .entities
            .iter()
            .find_map(|e| match e {
                EntityObject::MText(m) => Some(m.as_ref()),
                _ => None,
            })
            .expect("reloaded MText");

        let cols = loaded_mt
            .columns
            .as_ref()
            .expect("columns should survive roundtrip");
        assert_eq!(cols.column_type, MTextColumnType::Static);
        assert_eq!(cols.count, 2);
        assert!((cols.width - 35.0).abs() < 1e-6);
        assert!((cols.gutter - 4.5).abs() < 1e-6);

        let bg = loaded_mt
            .background_fill
            .as_ref()
            .expect("background_fill should survive roundtrip");
        assert!(bg.flags.contains(MTextBackgroundFillFlags::USE_COLOR));
        assert!((bg.scale_factor - 1.4).abs() < 1e-6);
        assert_eq!(bg.color.map(|c| c.index), Some(4));
    }
}

#[test]
fn objects_section_typed_roundtrip_ascii_and_binary() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let mut wv = DxfWipeoutVariables::new();
        wv.display_frame = 2;
        doc.wipeout_variables = Some(wv);

        let root = doc.object_database.root_handle().to_string();

        let mut ps = DxfPlotSettingsObject::default();
        ps.settings.plotter_name = "DWG To PDF.pc3".to_string();
        ps.settings.paper_size_name = "ISO_A3".to_string();
        ps.settings.current_style_sheet = "monochrome.ctb".to_string();
        doc.object_database
            .add_plot_settings("A3_PDF", ps)
            .expect("add_plot_settings");

        let mut sortents = DxfSortentsTable {
            block_record_handle: Some("1F".to_string()),
            ..Default::default()
        };
        sortents.entries.push(DxfSortOrderEntry {
            entity_handle: "A1".to_string(),
            sort_handle: "10".to_string(),
        });
        sortents.entries.push(DxfSortOrderEntry {
            entity_handle: "A2".to_string(),
            sort_handle: "20".to_string(),
        });
        doc.object_database
            .create_sortents_table(&root, sortents)
            .expect("create_sortents_table");

        let mut idbuf = DxfIdBuffer::default();
        idbuf.object_handles.push("A1".to_string());
        idbuf.object_handles.push("A2".to_string());
        doc.object_database
            .register(DxfDatabaseObjectPayload::IdBuffer(idbuf), Some(&root), None)
            .expect("register idbuf");

        let mut field = DxfStoredField::new("AcDiesel", "%<\\AcVar Date>%");
        field.evaluated_text = "2026-11-29".to_string();
        doc.object_database
            .register(DxfDatabaseObjectPayload::Field(field), Some(&root), None)
            .expect("register field");

        let mut xr = DxfXRecord::new();
        xr.entries.push(DxfTag::new(1, "HELLO_XRECORD"));
        xr.entries.push(DxfTag::new(40, "3.25"));
        xr.entries.push(DxfTag::new(70, "7"));
        xr.entries.push(DxfTag::new(90, "123456"));
        xr.entries.push(DxfTag::new(290, "1"));
        doc.object_database
            .register(DxfDatabaseObjectPayload::XRecord(xr), Some(&root), None)
            .expect("register xrecord");

        let bytes = doc.save_to_bytes(is_binary).expect("save objects");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload objects");

        assert_eq!(
            reloaded.wipeout_variables.as_ref().map(|w| w.display_frame),
            Some(2)
        );
        let items = reloaded.object_database.items();
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::PlotSettings(p)
                if p.settings.plotter_name == "DWG To PDF.pc3"
                    && p.settings.paper_size_name == "ISO_A3"
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::SortentsTable(s)
                if s.entries.len() == 2 && s.block_record_handle.as_deref() == Some("1F")
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::IdBuffer(b)
                if b.object_handles == vec!["A1".to_string(), "A2".to_string()]
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::Field(f)
                if f.evaluator_id == "AcDiesel" && f.evaluated_text == "2026-11-29"
        )));
        let loaded_xr = items
            .iter()
            .find_map(|r| match &r.payload {
                DxfDatabaseObjectPayload::XRecord(x)
                    if x.entries.iter().any(|t| t.code == 1 && t.value == "HELLO_XRECORD") =>
                {
                    Some(x)
                }
                _ => None,
            })
            .expect("reloaded XRecord");
        assert!(loaded_xr.entries.iter().any(|t| t.code == 70 && t.value == "7"));
        assert!(loaded_xr.entries.iter().any(|t| t.code == 90 && t.value == "123456"));
        assert!(loaded_xr
            .entries
            .iter()
            .any(|t| t.code == 40 && (t.value.parse::<f64>().unwrap_or(0.0) - 3.25).abs() < 1e-6));
    }
}

#[test]
fn dimension_block_synthesizes_all_eight_types_and_styles() {
    let mut style = DimensionStyle::default();
    style.arrow_size = 3.0;
    style.center_mark_size = -2.5; // full center lines
    style.dim_prefix = "[".to_string();
    style.dim_suffix = "]".to_string();
    style.alternate_units.enabled = true;
    style.alternate_units.multiplier = 0.03937;
    style.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Basic;

    let mut linear = Dimension::linear(Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0), 20.0, 0.0);
    linear.user_text = Some("L=<>".to_string());
    let b_lin = DimensionBlock::build(&linear, &style, "*D1");
    assert!(
        b_lin.entities.len() >= 8,
        "linear dim with basic box should have >=8 entities"
    );
    assert!(b_lin
        .entities
        .iter()
        .any(|e| matches!(e, EntityObject::Solid(_))));
    let mtext_val = b_lin
        .entities
        .iter()
        .find_map(|e| match e {
            EntityObject::MText(m) => Some(m.value.clone()),
            _ => None,
        })
        .expect("linear MText");
    assert!(mtext_val.contains("L="));
    assert!(mtext_val.contains("100"));

    // Architectural tick arrowheads + Deviation tolerance
    style.dim_arrow1 = Some("_ARCHTICK".to_string());
    style.dim_arrow2 = Some("_DOT".to_string());
    style.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Deviation;
    style.tolerances.upper_limit = 0.15;
    style.tolerances.lower_limit = 0.05;
    let aligned = Dimension::aligned(Vector2::new(0.0, 0.0), Vector2::new(30.0, 40.0), 12.0);
    let b_aln = DimensionBlock::build(&aligned, &style, "*D2");
    assert!(b_aln
        .entities
        .iter()
        .any(|e| matches!(e, EntityObject::Circle(_)))); // _DOT

    // Radial with full center lines (center_mark_size < 0 => 6 center lines)
    style.dim_arrow1 = Some("_OPEN".to_string());
    style.dim_arrow2 = None;
    let radial = Dimension::radial(Vector2::new(10.0, 10.0), Vector2::new(40.0, 10.0));
    let b_rad = DimensionBlock::build(&radial, &style, "*D3");
    assert!(b_rad.entities.len() >= 8);

    let diam = Dimension::diametric(Vector2::new(0.0, 0.0), Vector2::new(50.0, 0.0));
    let b_dia = DimensionBlock::build(&diam, &style, "*D4");
    assert!(b_dia.entities.len() >= 4);

    // Angular 2-line
    let mut ang2 = Dimension::linear(Vector2::new(0.0, 0.0), Vector2::new(20.0, 0.0), 0.0, 0.0);
    ang2.dimension_type = DimensionType::Angular;
    ang2.first_reference_point = Vector3::new(0.0, 0.0, 0.0);
    ang2.second_reference_point = Vector3::new(20.0, 0.0, 0.0);
    ang2.arc_definition_point = Vector3::new(12.0, 12.0, 0.0);
    ang2.definition_point = Vector3::new(0.0, 20.0, 0.0);
    let b_ang2 = DimensionBlock::build(&ang2, &style, "*D5");
    assert!(b_ang2
        .entities
        .iter()
        .any(|e| matches!(e, EntityObject::Arc(_))));

    // Angular 3-point
    let mut ang3 = Dimension::linear(Vector2::new(0.0, 0.0), Vector2::new(20.0, 0.0), 0.0, 0.0);
    ang3.dimension_type = DimensionType::Angular3Point;
    ang3.first_reference_point = Vector3::new(20.0, 0.0, 0.0);
    ang3.second_reference_point = Vector3::new(0.0, 20.0, 0.0);
    ang3.arc_definition_point = Vector3::new(0.0, 0.0, 0.0);
    ang3.definition_point = Vector3::new(12.0, 12.0, 0.0);
    let b_ang3 = DimensionBlock::build(&ang3, &style, "*D6");
    assert!(b_ang3
        .entities
        .iter()
        .any(|e| matches!(e, EntityObject::Arc(_))));

    // ArcLength
    let mut arclen = ang3.clone();
    arclen.dimension_type = DimensionType::ArcLength;
    let b_arc = DimensionBlock::build(&arclen, &style, "*D7");
    assert!(b_arc
        .entities
        .iter()
        .any(|e| matches!(e, EntityObject::Arc(_))));

    // Ordinate X dogleg
    let mut ord = Dimension::linear(Vector2::new(0.0, 0.0), Vector2::new(10.0, 20.0), 0.0, 0.0);
    ord.dimension_type = DimensionType::Ordinate;
    ord.ordinate_axis = OrdinateDimensionAxis::X;
    ord.first_reference_point = Vector3::new(10.0, 20.0, 0.0);
    ord.second_reference_point = Vector3::new(18.0, 35.0, 0.0);
    let b_ord = DimensionBlock::build(&ord, &style, "*D8");
    let line_count = b_ord
        .entities
        .iter()
        .filter(|e| matches!(e, EntityObject::Line(_)))
        .count();
    assert!(
        line_count >= 2,
        "ordinate dimension should emit multi-segment dogleg, got {line_count}"
    );
}

#[test]
fn rename_layer_cascades_across_entities_blocks_clayer_and_layer_states() {
    let mut doc = DxfDocument::new();
    let old_layer = Layer::new("OLD_WALLS").expect("layer");
    doc.layers.add(old_layer);
    doc.drawing_variables.c_layer = "OLD_WALLS".to_string();

    let mut line = Line::new(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    line.common.layer = "OLD_WALLS".to_string();
    doc.entities.add(EntityObject::Line(Box::new(line)));

    let mut blk = Block::new("WALL_BLK").expect("block");
    let mut blk_line = Line::new(Vector3::ZERO, Vector3::new(0.0, 10.0, 0.0));
    blk_line.common.layer = "OLD_WALLS".to_string();
    blk.entities.push(EntityObject::Line(Box::new(blk_line)));
    doc.blocks.add(blk);

    let mut ls = LayerState::new("ARCH_VIEW").expect("layer state");
    ls.capture_from_layers(doc.layers.iter());
    doc.layer_states.add(ls);

    doc.rename_layer("OLD_WALLS", "NEW_WALLS").expect("rename");
    assert!(doc.layers.get("OLD_WALLS").is_none());
    assert!(doc.layers.get("NEW_WALLS").is_some());
    assert_eq!(doc.drawing_variables.c_layer, "NEW_WALLS");
    assert_eq!(doc.entities.iter().next().unwrap().layer(), "NEW_WALLS");
    assert_eq!(
        doc.blocks.get("WALL_BLK").unwrap().entities[0].layer(),
        "NEW_WALLS"
    );
    let arch = doc.layer_states.get("ARCH_VIEW").expect("ARCH_VIEW");
    assert!(arch.properties.contains_key("NEW_WALLS"));
    assert!(!arch.properties.contains_key("OLD_WALLS"));
}

#[test]
fn object_database_typed_registrations_and_layer_state_manager_atomic_io() {
    let mut db = DxfObjectDatabase::new();
    let root = db.root_handle().to_string();

    let mls = db
        .add_mleader_style(
            "STANDARD_ML",
            DxfMLeaderStyle::new("STANDARD_ML").expect("mleader style"),
        )
        .expect("add mleader style");
    assert!(db.is_registered(&mls));

    let ps = db
        .add_plot_settings("A3_PDF", DxfPlotSettingsObject::default())
        .expect("plot settings");
    assert!(db.is_registered(&ps));

    let sortents = db
        .create_sortents_table(&root, DxfSortentsTable::default())
        .expect("sortents");
    assert!(db.is_registered(&sortents));

    let csm = db.create_cell_style_map(&root).expect("cell style map");
    assert!(db.is_registered(&csm));

    let sec_mgr = db
        .create_section_manager(DxfStoredSectionManager::default())
        .expect("section manager");
    assert!(db.is_registered(&sec_mgr));
    let sec_set = db
        .set_section_settings(&sec_mgr, DxfSectionSettings::default())
        .expect("section settings");
    assert!(db.is_registered(&sec_set));

    let sf = db
        .set_spatial_filter(&root, DxfSpatialFilter::default())
        .expect("spatial filter");
    assert!(db.is_registered(&sf));

    let sun = db.set_sun(&root, DxfSun::default()).expect("sun");
    let alt_owner = db
        .register(
            DxfDatabaseObjectPayload::Placeholder(netdxf::objects::DxfPlaceholder::default()),
            Some(&root),
            None,
        )
        .expect("alt owner");
    db.add_dictionary_entry(&root, "ALT_OWNER", &alt_owner, true)
        .expect("link alt owner");
    let sun_clone = db.clone_sun(&sun, &alt_owner).expect("clone sun");
    assert_ne!(sun, sun_clone);

    let geo = db
        .set_geo_data(&root, DxfGeoData::default())
        .expect("geo data");
    assert!(db.is_registered(&geo));
    assert!(db.get_geo_data().is_some());

    let mut wv_in = DxfWipeoutVariables::new();
    wv_in.display_frame = 1;
    let wv = db.set_wipeout_variables(wv_in).expect("wipeout vars");
    assert!(db.is_registered(&wv));
    assert_eq!(db.get_wipeout_variables().map(|w| w.display_frame), Some(1));

    assert!(db.erase_section_manager().expect("erase section manager"));
    assert_eq!(db.validate(true), Vec::<String>::new());

    // LayerStateManager export_atomic + import roundtrip
    let mut doc = DxfDocument::new();
    doc.layers.add(Layer::new("PIPING").expect("layer"));
    let mut ls = LayerState::new("PIPING_PLAN").expect("ls");
    ls.capture_from_layers(doc.layers.iter());
    doc.layer_states.add(ls);

    let tmp = tempfile::tempdir().expect("tempdir");
    let las_path = tmp.path().join("piping_plan.las");
    doc.layer_state_manager()
        .export_atomic(&las_path, "PIPING_PLAN")
        .expect("export_atomic");

    let mut doc2 = DxfDocument::new();
    let mut mgr = doc2.layer_state_manager();
    let imported_name = mgr
        .import(
            &las_path,
            true,
            &mut doc2.layers,
            &doc2.linetypes,
            &mut doc2.drawing_variables.c_layer,
        )
        .expect("import");
    assert_eq!(imported_name, "PIPING_PLAN");
    assert!(doc2.layers.get("PIPING").is_some());
}
