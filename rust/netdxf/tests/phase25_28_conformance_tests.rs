use std::collections::{BTreeMap, HashMap};

use netdxf::collections::{LayerStateManager, TableObjects};
use netdxf::entities::{
    DxfTag as EntityDxfTag, MTextColumnStorage, MTextColumnType, MTextColumns,
    PeriodicSplineExactEvaluation, PolyfaceMesh, Polyline2D, Polyline2DVertex, Polyline3D,
};
use netdxf::header::DxfVersion;
use netdxf::io::{
    DxfDuplicateRecordCloning, DxfMTextColumns, DxfR12Codec, DxfRawDocument,
    DxfRawHandleDiagnosticKind, DxfRawHandleIndex, DxfRawHandleIndexOptions, DxfRawHandleRole,
    DxfRawObjectGraph, DxfRawObjectStore, DxfRawObjectStoreOptions, DxfRawQuadGeometry,
    DxfRawReferenceTraversal, DxfTag,
};
use netdxf::objects::{
    DxfDatabaseObjectPayload, DxfDictionary, DxfDictionaryEntry, DxfFieldDataValue,
    DxfObjectDatabase, LayerPropertiesRestoreFlags, XRecord,
};
use netdxf::tables::{Layer, Linetype, ShapeStyle};
use netdxf::{AciColor, DxfDocument, Vector3, XDataCode, XDataRecord, XDataValue};

fn sample_raw_doc_with_handles() -> DxfRawDocument {
    let tags = vec![
        DxfTag::string(0, "SECTION"),
        DxfTag::string(2, "HEADER"),
        DxfTag::string(9, "$HANDSEED"),
        DxfTag::string(5, "100"),
        DxfTag::string(0, "ENDSEC"),
        DxfTag::string(0, "SECTION"),
        DxfTag::string(2, "TABLES"),
        DxfTag::string(0, "TABLE"),
        DxfTag::string(2, "DIMSTYLE"),
        DxfTag::string(0, "DIMSTYLE"),
        DxfTag::string(105, "20"),
        DxfTag::string(330, "10"),
        DxfTag::string(100, "AcDbSymbolTableRecord"),
        DxfTag::string(2, "Standard"),
        DxfTag::string(0, "ENDTAB"),
        DxfTag::string(0, "ENDSEC"),
        DxfTag::string(0, "SECTION"),
        DxfTag::string(2, "ENTITIES"),
        DxfTag::string(0, "LINE"),
        DxfTag::string(5, "30"),
        DxfTag::string(102, "{ACAD_REACTORS"),
        DxfTag::string(330, "40"),
        DxfTag::string(102, "}"),
        DxfTag::string(102, "{ACAD_XDICTIONARY"),
        DxfTag::string(360, "50"),
        DxfTag::string(102, "}"),
        DxfTag::string(330, "10"),
        DxfTag::string(100, "AcDbEntity"),
        DxfTag::string(8, "0"),
        DxfTag::string(100, "AcDbLine"),
        DxfTag::double(10, 0.0),
        DxfTag::double(20, 0.0),
        DxfTag::double(11, 10.0),
        DxfTag::double(21, 5.0),
        DxfTag::string(1001, "MYAPP"),
        DxfTag::string(1005, "40"),
        DxfTag::string(0, "ENDSEC"),
        DxfTag::string(0, "SECTION"),
        DxfTag::string(2, "OBJECTS"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "10"),
        DxfTag::string(330, "0"),
        DxfTag::string(100, "AcDbDictionary"),
        DxfTag::string(3, "SUB"),
        DxfTag::string(350, "40"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "40"),
        DxfTag::string(330, "10"),
        DxfTag::string(100, "AcDbDictionary"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "50"),
        DxfTag::string(330, "30"),
        DxfTag::string(100, "AcDbDictionary"),
        DxfTag::string(0, "ENDSEC"),
        DxfTag::string(0, "EOF"),
    ];
    DxfRawDocument::create(tags, false)
}

#[test]
fn raw_handle_index_identities_references_closure_and_swap_remap() {
    let raw = sample_raw_doc_with_handles();
    let idx = DxfRawHandleIndex::create(&raw, DxfRawHandleIndexOptions::default()).unwrap();

    assert!(idx.diagnostics().is_empty(), "diags: {:?}", idx.diagnostics());
    assert_eq!(idx.find_definitions("20").unwrap().len(), 1);
    assert_eq!(idx.find_definitions("30").unwrap().len(), 1);
    assert!(idx
        .occurrences()
        .iter()
        .any(|o| o.role == DxfRawHandleRole::Reactor && o.handle == 0x40));
    assert!(idx
        .occurrences()
        .iter()
        .any(|o| o.role == DxfRawHandleRole::ExtensionDictionary && o.handle == 0x50));
    assert!(idx
        .occurrences()
        .iter()
        .any(|o| o.role == DxfRawHandleRole::XData && o.handle == 0x40));
    assert!(idx
        .occurrences()
        .iter()
        .any(|o| o.role == DxfRawHandleRole::HeaderSeed && o.handle == 0x100));

    // Dependency closure from LINE (record with identity 0x30) following HardOwnership + Reactors
    let line_rec = idx.find_definitions("30").unwrap()[0].record_index;
    let closure = idx
        .get_dependency_closure(
            &[line_rec],
            DxfRawReferenceTraversal::HARD_OWNERSHIP | DxfRawReferenceTraversal::REACTORS,
        )
        .unwrap();
    assert!(closure.are_selected_references_resolved());
    assert!(closure.visited_handles.contains(&0x30));
    assert!(closure.visited_handles.contains(&0x40));
    assert!(closure.visited_handles.contains(&0x50));

    // Simultaneous 2-cycle swap (40 <-> 50) + raise above $HANDSEED (30 -> 200)
    let mut map = BTreeMap::new();
    map.insert("40".to_string(), "50".to_string());
    map.insert("50".to_string(), "40".to_string());
    map.insert("30".to_string(), "200".to_string());
    let remapped = idx.remap_handles(&map).unwrap();
    let idx2 = DxfRawHandleIndex::create(&remapped, DxfRawHandleIndexOptions::default()).unwrap();
    assert!(idx2.diagnostics().is_empty());
    assert_eq!(idx2.find_definitions("200").unwrap().len(), 1);
    let seed = idx2
        .occurrences()
        .iter()
        .find(|o| o.role == DxfRawHandleRole::HeaderSeed)
        .unwrap();
    assert_eq!(seed.handle, 0x201);

    // Reject collision with unchanged identity
    let mut bad_map = BTreeMap::new();
    bad_map.insert("40".to_string(), "10".to_string());
    assert!(idx.remap_handles(&bad_map).is_err());
}

#[test]
fn raw_handle_index_detects_owner_cycles_duplicates_and_bad_controls() {
    let tags = vec![
        DxfTag::string(0, "SECTION"),
        DxfTag::string(2, "OBJECTS"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "A"),
        DxfTag::string(330, "B"),
        DxfTag::string(100, "AcDbDictionary"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "B"),
        DxfTag::string(330, "A"),
        DxfTag::string(102, "{UNTERMINATED"),
        DxfTag::string(0, "DICTIONARY"),
        DxfTag::string(5, "0"),
        DxfTag::string(330, "DEAD"),
        DxfTag::string(0, "ENDSEC"),
        DxfTag::string(0, "EOF"),
    ];
    let raw = DxfRawDocument::create(tags, false);
    let idx = DxfRawHandleIndex::create(&raw, DxfRawHandleIndexOptions::default()).unwrap();
    let kinds: Vec<DxfRawHandleDiagnosticKind> = idx.diagnostics().iter().map(|d| d.kind).collect();
    assert!(kinds.contains(&DxfRawHandleDiagnosticKind::OwnerCycle));
    assert!(kinds.contains(&DxfRawHandleDiagnosticKind::InvalidControlGroup));
    assert!(kinds.contains(&DxfRawHandleDiagnosticKind::NullIdentity));
    assert!(kinds.contains(&DxfRawHandleDiagnosticKind::UnresolvedReference));
}

#[test]
fn raw_object_graph_extension_dictionaries_and_store_navigation() {
    let line_tags = vec![
        DxfTag::string(0, "LINE"),
        DxfTag::string(5, "30"),
        DxfTag::string(330, "10"),
        DxfTag::string(100, "AcDbEntity"),
        DxfTag::string(8, "0"),
    ];
    assert_eq!(DxfRawObjectGraph::common_end(&line_tags).unwrap(), 3);
    assert!(DxfRawObjectGraph::find_extension_dictionary(&line_tags)
        .unwrap()
        .is_none());

    let with_ext = DxfRawObjectGraph::ensure_extension_dictionary_tags(&line_tags, "5a").unwrap();
    let span = DxfRawObjectGraph::find_extension_dictionary(&with_ext)
        .unwrap()
        .expect("extension dictionary span");
    assert_eq!(span.target_handle, "5A");

    let (stripped, detached) = DxfRawObjectGraph::remove_extension_dictionary_tags(&with_ext)
        .unwrap()
        .expect("removed");
    assert_eq!(detached, "5A");
    assert_eq!(stripped, line_tags);

    // Store graph navigation
    let mut store = DxfRawObjectStore::new(DxfRawObjectStoreOptions::default());
    let mut tx = store.begin_transaction();
    let root = tx.ensure_root_dictionary();
    let sub = tx.create_dictionary(root, DxfDuplicateRecordCloning::KeepExisting);
    let var = tx.create_variable(sub, "hello");
    assert!(tx.set_dictionary_entry(root, "MY_APP", sub));
    assert!(tx.set_dictionary_entry(sub, "KEY1", var));
    tx.commit(&mut store);

    let graph = DxfRawObjectGraph::new(&store);
    assert_eq!(graph.parent(var), Some(sub));
    assert_eq!(graph.ancestors(var), vec![sub, root]);
    assert_eq!(graph.owned_tree(root).unwrap().len(), 3);
    assert!(graph.detect_ownership_cycles().is_empty());
    assert!(graph.find_orphans().is_empty());
    let resolved = graph.resolve_path(&["MY_APP", "KEY1"]).expect("resolved path");
    assert_eq!(resolved.handle(), var);
}

#[test]
fn mtext_columns_direct_embedded_and_legacy_xdata_roundtrip() {
    // 1. Direct R2007+ tags with dynamic manual heights
    let direct = MTextColumns {
        column_type: MTextColumnType::Dynamic,
        storage: MTextColumnStorage::Direct,
        count: 2,
        flow_reversed: false,
        auto_height: false,
        width: 40.0,
        gutter: 5.0,
        defined_height: 25.0,
        heights: vec![20.0, 25.0],
        ..Default::default()
    };
    let tags = DxfMTextColumns::write_column_tags(
        &direct,
        Vector3::ZERO,
        Vector3::UNIT_X,
        85.0,
        DxfVersion::AutoCad2010,
    )
    .unwrap();
    let (parsed, def_h) = DxfMTextColumns::parse_direct_tags(&tags).unwrap();
    let parsed = parsed.expect("direct columns");
    assert_eq!(def_h, Some(25.0));
    assert_eq!(parsed.column_type, MTextColumnType::Dynamic);
    assert_eq!(parsed.count, 2);
    assert_eq!(parsed.heights, vec![20.0, 25.0]);

    // 2. R2018 Embedded Object with auto-height count inference
    let embedded = MTextColumns {
        column_type: MTextColumnType::Dynamic,
        storage: MTextColumnStorage::Embedded,
        count: 3,
        flow_reversed: true,
        auto_height: true,
        width: 30.0,
        gutter: 5.0,
        defined_height: 40.0,
        ..Default::default()
    };
    assert!(DxfMTextColumns::validate_for_version(&embedded, DxfVersion::AutoCad2013).is_err());
    let emb_tags = DxfMTextColumns::write_column_tags(
        &embedded,
        Vector3::new(1.0, 2.0, 0.0),
        Vector3::UNIT_X,
        100.0,
        DxfVersion::AutoCad2018,
    )
    .unwrap();
    let emb_start = emb_tags.iter().position(|t| t.code == 101).unwrap();
    let parsed_emb = DxfMTextColumns::parse_embedded_tags(&emb_tags[emb_start..]).unwrap();
    assert_eq!(parsed_emb.count, 3);
    assert!(parsed_emb.flow_reversed);
    assert!(parsed_emb.auto_height);
    assert_eq!(parsed_emb.embedded_insertion_point, Some(Vector3::new(1.0, 2.0, 0.0)));

    // 3. Legacy linked ACAD XData with unrelated record preservation
    let legacy = MTextColumns {
        column_type: MTextColumnType::Static,
        storage: MTextColumnStorage::LegacyLinked,
        count: 2,
        width: 50.0,
        gutter: 4.0,
        defined_height: 18.0,
        linked_columns: vec!["AB".to_string()],
        ..Default::default()
    };
    let mut xdata = vec![XDataRecord::new(
        XDataCode::String,
        XDataValue::String("KEEP_ME".to_string()),
    )];
    xdata.extend(DxfMTextColumns::write_legacy_xdata(
        Some(&legacy),
        None,
        DxfVersion::AutoCad2007,
    ));
    let (parsed_leg, leg_h, retained) = DxfMTextColumns::parse_legacy_xdata(&xdata).unwrap();
    let parsed_leg = parsed_leg.expect("legacy columns");
    assert_eq!(parsed_leg.linked_columns, vec!["AB"]);
    assert_eq!(leg_h, Some(18.0));
    assert_eq!(retained.len(), 1);
}

#[test]
fn periodic_spline_exact_evaluation_derivatives_refinement_bezier_and_trim() {
    // Rational quarter circle of radius 1 in XY plane: degree 2, weights [1, sqrt(2)/2, 1]
    let controls = vec![
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(1.0, 1.0, 0.0),
        Vector3::new(0.0, 1.0, 0.0),
    ];
    let w_mid = std::f64::consts::FRAC_1_SQRT_2;
    let weights = vec![1.0, w_mid, 1.0];
    let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

    for &u in &[0.0, 0.25, 0.5, 0.75, 1.0] {
        let p = PeriodicSplineExactEvaluation::evaluate(
            &controls, &weights, &knots, 2, u, 0, false,
        )
        .unwrap();
        let r = (p.x * p.x + p.y * p.y).sqrt();
        assert!((r - 1.0).abs() < 1e-12, "u={u}, p={p:?}, r={r}");
    }

    // Exact derivatives on cubic polynomial C(u) = (u, u^2, u^3) using Bezier basis on [0, 1]
    let cubic_pts = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0 / 3.0, 0.0, 0.0),
        Vector3::new(2.0 / 3.0, 1.0 / 3.0, 0.0),
        Vector3::new(1.0, 1.0, 1.0),
    ];
    let cubic_wts = vec![1.0; 4];
    let cubic_knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let u = 0.5;
    let derivs = PeriodicSplineExactEvaluation::derivatives(
        &cubic_pts,
        &cubic_wts,
        &cubic_knots,
        3,
        false,
        3,
        u,
        3,
    )
    .unwrap();
    assert!((derivs[0].x - 0.5).abs() < 1e-12);
    assert!((derivs[0].y - 0.25).abs() < 1e-12);
    assert!((derivs[0].z - 0.125).abs() < 1e-12);
    assert!((derivs[1].x - 1.0).abs() < 1e-12);
    assert!((derivs[1].y - 1.0).abs() < 1e-12);
    assert!((derivs[1].z - 0.75).abs() < 1e-12);
    assert!((derivs[2].y - 2.0).abs() < 1e-12);
    assert!((derivs[2].z - 3.0).abs() < 1e-12);
    assert!((derivs[3].z - 6.0).abs() < 1e-12);

    // Knot insertion + Bezier decomposition + trim invariance on quarter circle
    let (ins_pts, ins_wts, ins_kts) =
        PeriodicSplineExactEvaluation::insert_knot(&controls, &weights, &knots, 2, 0.5, 1).unwrap();
    assert_eq!(ins_pts.len(), 4);
    let segments = PeriodicSplineExactEvaluation::decompose_to_bezier_segments(
        &ins_pts, &ins_wts, &ins_kts, 2,
    )
    .unwrap();
    assert_eq!(segments.len(), 2);

    let (trim_pts, trim_wts, trim_kts) =
        PeriodicSplineExactEvaluation::trim(&controls, &weights, &knots, 2, 0.25, 0.75).unwrap();
    assert_eq!(trim_kts.len(), trim_pts.len() + 3);
    assert!((trim_pts[0].x.hypot(trim_pts[0].y) - 1.0).abs() < 1e-10);
    assert!((trim_pts.last().unwrap().x.hypot(trim_pts.last().unwrap().y) - 1.0).abs() < 1e-10);
    assert!(trim_wts.iter().all(|&w| w > 0.0));
}

#[test]
fn layer_state_manager_selective_restore_rename_diff_and_las_roundtrip() {
    let mut layers: TableObjects<Layer> = TableObjects::new("Layer");
    let mut linetypes: TableObjects<Linetype> = TableObjects::new("Linetype");
    linetypes.add(Linetype::continuous());

    let mut l0 = Layer::new("0").unwrap();
    l0.color = AciColor::from_index(1).unwrap();
    layers.add(l0);
    let mut walls = Layer::new("WALLS").unwrap();
    walls.color = AciColor::from_index(3).unwrap();
    walls.is_frozen = true;
    layers.add(walls);

    let mut mgr = LayerStateManager::new();
    let mut cur_layer = "WALLS".to_string();
    mgr.add_new("PlanView", "Architectural plan", &layers, &cur_layer)
        .unwrap();

    // Mutate live layer
    {
        let w = layers.get_mut("WALLS").unwrap();
        w.color = AciColor::from_index(5).unwrap();
        w.is_frozen = false;
    }
    let diffs = mgr.diff_with_layers("PlanView", &layers).unwrap();
    assert_eq!(diffs.len(), 1);
    assert!(diffs[0].differences.contains(&"color"));
    assert!(diffs[0].differences.contains(&"is_frozen"));

    // Restore ONLY color (leave is_frozen false!)
    mgr.set_options(LayerPropertiesRestoreFlags::COLOR);
    mgr.restore("PlanView", &mut layers, &mut cur_layer).unwrap();
    assert_eq!(layers.get("WALLS").unwrap().color.index, 3);
    assert!(!layers.get("WALLS").unwrap().is_frozen);

    // Export & import LAS roundtrip into fresh manager
    let las = mgr.export_las_text("PlanView").unwrap();
    let mut mgr2 = LayerStateManager::new();
    let mut layers2: TableObjects<Layer> = TableObjects::new("Layer");
    let mut cur2 = "0".to_string();
    let imported = mgr2
        .import_las_text(&las, true, &mut layers2, &linetypes, &mut cur2)
        .unwrap();
    assert_eq!(imported, "PlanView");
    assert_eq!(cur2, "WALLS");
    assert!(layers2.contains("WALLS"));

    // Rename propagation
    mgr2.propagate_layer_rename("WALLS", "A-WALL");
    assert_eq!(mgr2.get("PlanView").unwrap().current_layer, "A-WALL");
    assert!(mgr2.get("PlanView").unwrap().properties.contains_key("A-WALL"));
    mgr2.rename_state("PlanView", "PlanV2").unwrap();
    assert!(mgr2.contains("PlanV2"));
    assert!(mgr2.remove("PlanV2"));
}

#[test]
fn dxf_object_database_validation_and_two_pass_subtree_clone() {
    let mut db = DxfObjectDatabase::new();
    let root = db.root_handle().to_string();

    // Reserved root name rejected
    let dummy_h = db
        .register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&root),
            None,
        )
        .unwrap();
    assert!(db
        .add_dictionary_entry(&root, "ACAD_GROUP", &dummy_h, true)
        .is_err());

    // Build custom dictionary + XRecord referencing another owned object
    db.add_dictionary_entry(&root, "MY_DATA", &dummy_h, true)
        .unwrap();
    let child_dict = db
        .register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&dummy_h),
            None,
        )
        .unwrap();
    db.add_dictionary_entry(&dummy_h, "SUB", &child_dict, true)
        .unwrap();

    let mut xr = XRecord::new();
    xr.entries.push(EntityDxfTag::new(340, child_dict.clone()));
    xr.entries.push(EntityDxfTag::new(1, "payload"));
    let xr_h = db
        .register(
            DxfDatabaseObjectPayload::XRecord(xr),
            Some(&dummy_h),
            None,
        )
        .unwrap();
    db.add_dictionary_entry(&dummy_h, "REC", &xr_h, true)
        .unwrap();

    assert!(db.validate(false).is_empty(), "errors: {:?}", db.validate(false));
    assert_eq!(
        db.resolve_path(&["MY_DATA", "REC"]).unwrap().handle,
        xr_h
    );

    // Two-pass deep clone under root as "MY_DATA_COPY"
    let cloned_root = db
        .clone_subtree(&dummy_h, &root, "MY_DATA_COPY", &HashMap::new())
        .unwrap();
    assert_ne!(cloned_root, dummy_h);
    assert!(db.validate(false).is_empty(), "post-clone errors: {:?}", db.validate(false));

    let cloned_sub_h = db
        .resolve_path(&["MY_DATA_COPY", "SUB"])
        .unwrap()
        .handle
        .clone();
    assert_ne!(cloned_sub_h, child_dict);
    let cloned_xr = db.resolve_path(&["MY_DATA_COPY", "REC"]).unwrap();
    match &cloned_xr.payload {
        DxfDatabaseObjectPayload::XRecord(x) => {
            assert_eq!(x.entries[0].value, cloned_sub_h);
        }
        other => panic!("expected XRecord, got {other:?}"),
    }
}

#[test]
fn raw_quad_conic_plane_r12_code_page_and_entity_metadata_parity() {
    // Raw Face3D read/write + Conic plane extrusion
    let raw = DxfRawDocument::create(
        vec![
            DxfTag::string(0, "SECTION"),
            DxfTag::string(2, "ENTITIES"),
            DxfTag::string(0, "3DFACE"),
            DxfTag::string(5, "A1"),
            DxfTag::double(10, 0.0),
            DxfTag::double(20, 0.0),
            DxfTag::double(30, 0.0),
            DxfTag::double(11, 10.0),
            DxfTag::double(21, 0.0),
            DxfTag::double(31, 0.0),
            DxfTag::double(12, 10.0),
            DxfTag::double(22, 10.0),
            DxfTag::double(32, 0.0),
            DxfTag::double(13, 0.0),
            DxfTag::double(23, 10.0),
            DxfTag::double(33, 0.0),
            DxfTag::int16(70, 5),
            DxfTag::string(0, "CIRCLE"),
            DxfTag::string(5, "A2"),
            DxfTag::double(10, 1.0),
            DxfTag::double(20, 2.0),
            DxfTag::double(30, 3.0),
            DxfTag::double(40, 5.0),
            DxfTag::string(0, "ENDSEC"),
            DxfTag::string(0, "EOF"),
        ],
        false,
    );
    let face_rec = &raw.sections[0].records[0];
    let face = DxfRawDocument::read_face3d_geometry(face_rec).unwrap();
    assert_eq!(face.second_vertex, Vector3::new(10.0, 0.0, 0.0));

    let edited_face = raw.with_face3d_geometry(
        face_rec,
        &DxfRawQuadGeometry {
            first_vertex: Vector3::new(1.0, 1.0, 1.0),
            second_vertex: Vector3::new(2.0, 1.0, 1.0),
            third_vertex: Vector3::new(2.0, 2.0, 1.0),
            fourth_vertex: Vector3::new(1.0, 2.0, 1.0),
            ..Default::default()
        },
    );
    let re_face = DxfRawDocument::read_face3d_geometry(&edited_face.sections[0].records[0]).unwrap();
    assert_eq!(re_face.first_vertex, Vector3::new(1.0, 1.0, 1.0));

    let circle_rec = &raw.sections[0].records[1];
    let tilted = raw.with_circle_geometry_and_plane(
        circle_rec,
        Vector3::new(5.0, 6.0, 7.0),
        12.5,
        Vector3::new(0.0, 0.0, -1.0),
    );
    let tilted_circle = &tilted.sections[0].records[1];
    assert!(tilted_circle
        .tags
        .iter()
        .any(|t| t.code == 230 && (t.value.as_f64() + 1.0).abs() < 1e-12));

    // Quad geometry helper check
    let _q = DxfRawQuadGeometry::default();

    // R12 code page serialization
    let doc = DxfDocument::new();
    let r12_bytes = DxfR12Codec::write_to_bytes_with_code_page(&doc, "ANSI_1250").unwrap();
    let r12_text = String::from_utf8_lossy(&r12_bytes);
    assert!(r12_text.contains("$DWGCODEPAGE"));
    assert!(r12_text.contains("ANSI_1250"));

    // Entity/Table/Object metadata fields fixed in Phase 25
    let mut p2 = Polyline2D::new(vec![Polyline2DVertex::new(0.0, 0.0)], false);
    p2.end_sequence_handle = Some("FF".to_string());
    assert_eq!(p2.end_sequence_record(), Some("FF"));

    let mut p3 = Polyline3D::new(vec![Vector3::ZERO], false);
    p3.end_sequence_handle = Some("FE".to_string());
    assert_eq!(p3.end_sequence_record(), Some("FE"));

    let mut pf = PolyfaceMesh::new(vec![Vector3::ZERO], vec![]);
    pf.end_sequence_handle = Some("FD".to_string());
    assert_eq!(pf.end_sequence_record(), Some("FD"));

    let mut v = Polyline2DVertex::new(1.0, 2.0);
    v.identifier = 42;
    assert_eq!(v.vertex_identifier(), 42);

    let mut ss = ShapeStyle::new("MYSHAPE", "ltypeshp.shx").unwrap();
    ss.text_generation = 4;
    assert_eq!(ss.text_generation_flags(), 4);

    let entry = DxfDictionaryEntry {
        name: "K".to_string(),
        target_handle: "10".to_string(),
        hard_owner: true,
    };
    assert!(entry.is_hard_owner());

    let f_tags = DxfFieldDataValue::Double(3.5).tags();
    assert_eq!(f_tags.len(), 2);
    assert_eq!(f_tags[0].0, 90);
    assert_eq!(f_tags[1].0, 140);
}
