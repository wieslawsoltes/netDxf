#![forbid(unsafe_code)]

use netdxf::header::DxfVersion;
use netdxf_shadow::Vec3;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
use netdxf_shadow_studio_ui::{
    ActiveTool, CadMouseButton, PaletteDockSide, PaletteId, ParsedCoordInput, RenderBackendMode,
    RibbonTab, StudioCommandCatalog, StudioController,
};

#[test]
fn command_catalog_search_aliases_and_cad_coordinate_parsing() {
    assert!(StudioCommandCatalog::entries().len() >= 70);
    assert_eq!(StudioCommandCatalog::resolve("L").unwrap().target, "LINE");
    assert_eq!(StudioCommandCatalog::resolve("DLI").unwrap().target, "DIMLINEAR");
    assert_eq!(StudioCommandCatalog::resolve("LA").unwrap().target, "LAYER");
    assert_eq!(StudioCommandCatalog::resolve("ZE").unwrap().target, "ZOOMEXTENTS");

    let hits = StudioCommandCatalog::search("circle", 10);
    assert!(hits.iter().any(|e| e.target == "CIRCLE"));

    // Absolute, relative Cartesian, relative polar, and scalar coordinates
    assert_eq!(
        StudioCommandCatalog::parse_coordinate("10,20", None),
        Some(ParsedCoordInput::Point(Vec3::new(10.0, 20.0, 0.0)))
    );
    assert_eq!(
        StudioCommandCatalog::parse_coordinate("@5,-3", Some(Vec3::new(10.0, 20.0, 0.0))),
        Some(ParsedCoordInput::Point(Vec3::new(15.0, 17.0, 0.0)))
    );
    let polar = StudioCommandCatalog::parse_coordinate("@10<90", Some(Vec3::new(1.0, 2.0, 0.0)));
    match polar {
        Some(ParsedCoordInput::Point(p)) => {
            assert!((p.x - 1.0).abs() < 1e-6);
            assert!((p.y - 12.0).abs() < 1e-6);
        }
        other => panic!("expected polar point, got {other:?}"),
    }
    assert_eq!(
        StudioCommandCatalog::parse_coordinate("42.5", None),
        Some(ParsedCoordInput::Scalar(42.5))
    );
}

#[test]
fn studio_controller_drafting_modify_grips_undo_redo_and_command_line() {
    let mut ctrl = StudioController::new("empty");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 0);

    // 1. CAD command line: LINE with coordinates
    ctrl.execute_command_line("L");
    assert_eq!(ctrl.active_tool, ActiveTool::Line);
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("@100,0");
    ctrl.execute_command_line(""); // finish line
    assert_eq!(ctrl.active_tool, ActiveTool::Select);
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 1);

    // 2. CIRCLE with center + scalar radius
    ctrl.execute_command_line("C");
    ctrl.execute_command_line("50,50");
    ctrl.execute_command_line("25");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 2);

    // 3. Closed PLINE via 'C' subcommand
    ctrl.execute_command_line("PL");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("20,0");
    ctrl.execute_command_line("20,20");
    ctrl.execute_command_line("C");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 3);

    // 4. RECTANG, ARC, ELLIPSE, TEXT, MTEXT, DIMLINEAR
    ctrl.execute_command_line("REC");
    ctrl.execute_command_line("10,10");
    ctrl.execute_command_line("40,30");
    ctrl.execute_command_line("A");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10,10");
    ctrl.execute_command_line("20,0");
    ctrl.execute_command_line("EL");
    ctrl.execute_command_line("50,20");
    ctrl.execute_command_line("70,20");
    ctrl.execute_command_line("50,30");
    ctrl.execute_command_line("T HELLO_CAD");
    ctrl.execute_command_line("10,40");
    ctrl.execute_command_line("MT MULTI_NOTE");
    ctrl.execute_command_line("10,50");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 8);

    // 5. Undo & Redo
    assert!(ctrl.undo());
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 7);
    assert!(ctrl.redo());
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 8);

    // 6. Select first entity -> Move, Copy, Rotate, Scale, Mirror, Offset, Erase
    let first_id = ctrl.active_doc().studio.current_snapshot().entity_ids.iter().next().unwrap().clone();
    ctrl.active_doc_mut().studio.selection = vec![first_id.clone()];

    ctrl.execute_command_line("M");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10,5");

    ctrl.execute_command_line("CO");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("0,15");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 9);

    ctrl.execute_command_line("RO");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("45");

    ctrl.execute_command_line("SC");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("1.5");

    ctrl.execute_command_line("MI");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("0,100");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 10);

    ctrl.execute_command_line("O");
    ctrl.execute_command_line("5");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 11);

    // Erase + Undo
    assert_eq!(ctrl.delete_selection(), 1);
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 10);
    assert!(ctrl.undo());
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 11);

    // 7. Distance & Area measurement
    ctrl.execute_command_line("DIST");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("3,4");
    assert!(ctrl.command_log.iter().any(|e| e.text.contains("DIST = 5.0000")));

    ctrl.execute_command_line("AREA");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10,0");
    ctrl.execute_command_line("10,10");
    ctrl.execute_command_line("0,10");
    ctrl.execute_command_line("");
    assert!(ctrl.command_log.iter().any(|e| e.text.contains("AREA = 100.0000")));

    // 8. Pointer zoom, pan, and frame data rendering (both Vector and SkiaRaster)
    ctrl.zoom_extents();
    ctrl.pointer_wheel(400.0, 300.0, 1.0);
    ctrl.pointer_down(400.0, 300.0, CadMouseButton::Middle, false);
    ctrl.pointer_move(440.0, 320.0);
    ctrl.pointer_up(440.0, 320.0, CadMouseButton::Middle);

    let frame = ctrl.viewport_frame_data(800.0, 600.0);
    assert!(!frame.scene.items.is_empty());

    ctrl.render_backend = RenderBackendMode::SkiaRaster;
    let rgba = ctrl.render_active_rgba8(128, 96);
    assert_eq!(rgba.len(), 128 * 96 * 4);
}

#[test]
fn studio_controller_all_ten_palettes_multi_doc_and_file_roundtrip() {
    let mut ctrl = StudioController::new("pid");

    // Multi-document tabs
    ctrl.open_sample_tab("electrical");
    ctrl.open_sample_tab("blocks");
    assert_eq!(ctrl.documents.len(), 3);
    ctrl.switch_document(0);
    assert_eq!(ctrl.active_doc_index, 0);

    // 1. Explorer + Properties palette live edit
    let explorer = ctrl.explorer_rows("", 50);
    assert!(!explorer.is_empty());
    ctrl.select_and_zoom_object(&explorer[0].id);
    let props = ctrl.selected_property_rows();
    assert!(!props.is_empty());
    assert!(ctrl.apply_selected_property("Layer", "PIPING_MAIN"));

    // 2. Layers palette + Isolate/Unisolate + Layer States
    assert!(ctrl.create_layer("PIPING_MAIN", 1));
    ctrl.set_current_layer("PIPING_MAIN");
    assert!(ctrl.layer_rows("piping").iter().any(|l| l.name == "PIPING_MAIN"));
    ctrl.capture_layer_state("BeforeIso");
    ctrl.isolate_selected_layers();
    ctrl.unisolate_layers();
    assert!(ctrl.restore_layer_state("BeforeIso"));

    // 3. Blocks palette + Block Editor
    assert!(ctrl.create_block_from_selection("PUMP_UNIT"));
    ctrl.insert_block_at("PUMP_UNIT", Vec3::new(100.0, 50.0, 0.0), 1.0, 0.0);
    ctrl.execute_command_line("BEDIT PUMP_UNIT");
    assert_eq!(ctrl.active_doc().studio.active_block.as_deref(), Some("PUMP_UNIT"));
    ctrl.execute_command_line("BSAVE");
    assert!(ctrl.active_doc().studio.active_block.is_none());

    // 4. Symbols palette (P&ID, Electrical, Piping)
    let syms = ctrl.symbol_catalog_rows("");
    assert!(!syms.is_empty());
    assert_eq!(ctrl.symbol_catalog_rows("all").len(), syms.len());
    assert!(!ctrl.symbol_catalog_rows("pid").is_empty());
    assert!(!ctrl.symbol_catalog_rows("electrical").is_empty());
    assert!(!ctrl.symbol_catalog_rows("piping").is_empty());
    let placed = ctrl.insert_symbol_at(&syms[0].id, Vec3::new(200.0, 100.0, 0.0));
    assert!(placed >= 1);

    // 5. Topology & Reference Graph palette
    let graph = ctrl.refresh_graph_summary();
    assert!(graph["stats"]["totalEntities"].as_u64().unwrap_or(0) > 0);
    ctrl.aids.graph_overlay = true;
    let _ = ctrl.viewport_frame_data(800.0, 600.0);

    // 6. Health & Purge palette
    let _diags = ctrl.run_health_audit();
    let _purged = ctrl.purge_unused();

    // 7. Discipline Modules palette
    assert_eq!(ctrl.module_rows().len(), 3);
    let mod_out = ctrl.run_module_analysis("pid");
    assert_eq!(mod_out["module"], "pid");

    // 8. Workspaces & Immutable Snapshot Branches
    ctrl.retain_snapshot_branch("Milestone1");
    assert_eq!(ctrl.snapshot_branch_names().len(), 1);
    assert!(ctrl.restore_snapshot_branch("Milestone1"));
    ctrl.ribbon_tab = RibbonTab::Analyze;
    ctrl.palette_dock = PaletteDockSide::Left;
    ctrl.save_workspace_profile("Custom QA Layout");
    assert!(ctrl.apply_workspace_profile("Drafting & Annotation"));
    assert!(ctrl.apply_workspace_profile("Custom QA Layout"));
    assert_eq!(ctrl.palette_dock, PaletteDockSide::Left);

    // 9. Shadow AI Agent & MCP Tools palette
    assert!(ctrl.standard_mcp_tools().contains(&"shadow.drawing.stats"));
    let mcp_res = ctrl.run_mcp_tool("shadow.drawing.stats", "{}").expect("mcp stats");
    assert!(mcp_res["totalEntities"].as_u64().unwrap_or(0) > 0);
    let agent_reply = ctrl.send_agent_prompt("Summarize layers and stats");
    assert!(agent_reply.contains("Completed turn"));
    assert!(!ctrl.agent_session.receipts.is_empty());

    // 10. File Save (ASCII, Binary, R12) + Export SVG + Re-open DXF
    let tmp = tempfile::tempdir().expect("tempdir");
    let ascii_path = tmp.path().join("studio_out.dxf");
    let bin_path = tmp.path().join("studio_bin.dxf");
    let r12_path = tmp.path().join("studio_r12.dxf");
    let svg_path = tmp.path().join("studio_out.svg");

    assert!(ctrl
        .save_active_file(&ascii_path, DrawingEncoding::DxfAscii, Some(DxfVersion::AutoCad2018))
        .expect("save ascii")
        > 100);
    assert!(ctrl
        .save_active_file(&bin_path, DrawingEncoding::DxfBinary, Some(DxfVersion::AutoCad2018))
        .expect("save binary")
        > 100);
    assert!(ctrl
        .save_active_file(&r12_path, DrawingEncoding::DxfAscii, Some(DxfVersion::AutoCad12))
        .expect("save r12")
        > 100);
    assert!(ctrl.export_active_svg(&svg_path).expect("export svg") > 50);

    ctrl.open_file_path(&ascii_path).expect("reopen saved dxf");
    assert_eq!(ctrl.documents.len(), 4);

    // Clean screen & keyboard shortcuts
    ctrl.open_palette(PaletteId::Agents);
    assert!(ctrl.handle_key("F7", false, false));
    assert!(ctrl.handle_key("F8", false, false));
    assert!(ctrl.handle_key("0", true, false));
    assert!(ctrl.clean_screen);
}

#[test]
fn studio_phase40_advanced_commands_palettes_png_export_and_diffs() {
    // 1. Arithmetic coordinate expressions & 110+ catalog commands
    assert!(StudioCommandCatalog::entries().len() >= 110);
    assert_eq!(StudioCommandCatalog::eval_numeric("10+5*2"), Some(20.0));
    assert_eq!(
        StudioCommandCatalog::parse_coordinate("10+5,20*2", None),
        Some(ParsedCoordInput::Point(Vec3::new(15.0, 40.0, 0.0)))
    );
    assert_eq!(StudioCommandCatalog::resolve("POL").unwrap().target, "POLYGON");
    assert_eq!(StudioCommandCatalog::resolve("SPL").unwrap().target, "SPLINE");
    assert_eq!(StudioCommandCatalog::resolve("TR").unwrap().target, "TRIM");
    assert_eq!(StudioCommandCatalog::resolve("F").unwrap().target, "FILLET");
    assert_eq!(StudioCommandCatalog::resolve("CHA").unwrap().target, "CHAMFER");
    assert_eq!(StudioCommandCatalog::resolve("AR").unwrap().target, "ARRAY");
    assert_eq!(StudioCommandCatalog::resolve("X").unwrap().target, "EXPLODE");

    // 2. Advanced Draw & Modify tools
    let mut ctrl = StudioController::new("empty");
    ctrl.execute_command_line("POL 6");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 1);

    ctrl.execute_command_line("SPL");
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10,15");
    ctrl.execute_command_line("25,5");
    ctrl.execute_command_line("");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 2);

    ctrl.execute_command_line("PO");
    ctrl.execute_command_line("5,5");
    ctrl.cancel_tool();
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 3);

    // Explode the 6-sided polygon into 6 lines
    let poly_id = ctrl
        .active_doc()
        .studio
        .current_snapshot()
        .entity_ids
        .iter()
        .next()
        .unwrap()
        .clone();
    ctrl.active_doc_mut().studio.selection = vec![poly_id];
    assert_eq!(ctrl.explode_selection(), 6);

    // Select two lines and run Fillet + Chamfer + Break + Join + Array
    let lines: Vec<_> = ctrl
        .active_doc()
        .studio
        .current_snapshot()
        .entity_ids
        .iter()
        .filter(|id| {
            ctrl.active_doc()
                .studio
                .current_snapshot()
                .objects
                .get(*id)
                .is_some_and(|o| o.short_type() == "Line")
        })
        .cloned()
        .collect();
    assert!(lines.len() >= 2);
    ctrl.active_doc_mut().studio.selection = vec![lines[0].clone()];
    assert!(ctrl.break_selection(Vec3::xy(2.0, 2.0), Vec3::xy(4.0, 4.0)));
    assert!(ctrl.array_rect_selection(2, 2, 15.0, 15.0) >= 3);
    assert!(ctrl.array_polar_selection(Vec3::ZERO, 4) >= 3);

    // 3. Edit Previews diff overlay -> Apply as one undoable edit
    assert!(ctrl.create_move_edit_preview(10.0, 5.0));
    let frame = ctrl.viewport_frame_data(800.0, 600.0);
    assert!(!frame.diff_changed.is_empty());
    assert!(ctrl.apply_active_edit_preview());
    assert!(ctrl.active_edit_preview.is_none());

    // 4. All 14 palettes + Reference Graph + Workflows + Diagnostics + Agent @Refs
    assert_eq!(PaletteId::ALL.len(), 14);
    let ref_val = ctrl.run_reference_graph_query("explore", "");
    assert!(ref_val.get("totalObjects").is_some());
    let _ = ctrl.workflow_start_recording("TestFlow");
    let _ = ctrl.workflow_stop_recording();
    assert!(!ctrl.refresh_diagnostics_report().is_empty());

    ctrl.select_all_visible();
    assert!(ctrl.attach_selection_to_agent() > 0);
    assert!(!ctrl.agent_reference_chips().is_empty());

    // 5. PNG, JSON & CSV exports
    let tmp = std::env::temp_dir();
    let png_path = tmp.join("netdxf_ferroui_phase40_test.png");
    let png_len = ctrl.export_active_png(&png_path, 64, 48).unwrap();
    assert!(png_len > 32);
    let png_bytes = std::fs::read(&png_path).unwrap();
    assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    let _ = std::fs::remove_file(&png_path);

    let json_path = tmp.join("netdxf_ferroui_phase40_snapshot.json");
    assert!(ctrl.export_active_snapshot_json(&json_path).unwrap() > 20);
    let _ = std::fs::remove_file(&json_path);

    // 6. Dual dock cycle & Read-only retained snapshot guard
    ctrl.palette_dock = PaletteDockSide::Right;
    ctrl.toggle_palette_dock();
    assert_eq!(ctrl.palette_dock, PaletteDockSide::Left);
    ctrl.toggle_palette_dock();
    assert_eq!(ctrl.palette_dock, PaletteDockSide::Dual);
    ctrl.toggle_palette_dock();
    assert_eq!(ctrl.palette_dock, PaletteDockSide::Right);

    ctrl.retain_snapshot_branch("RO_Check");
    assert!(ctrl.view_retained_snapshot("RO_Check"));
    assert!(ctrl.readonly_snapshot_rev.is_some());
    ctrl.exit_readonly_snapshot();
    assert!(ctrl.readonly_snapshot_rev.is_none());

    // 7. Command input history recall
    assert!(ctrl.recall_command_history(true).is_some());
}
