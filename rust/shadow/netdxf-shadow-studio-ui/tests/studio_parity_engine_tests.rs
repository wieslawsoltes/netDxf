#![forbid(unsafe_code)]

use netdxf_shadow::Vec3;
use netdxf_shadow_studio_ui::{
    built_in_sample_scripts, export_history_as_script, export_workflow_as_script,
    format_anno_scale, parse_anno_scale, ActiveTool, GripEditMode, PendingUiAction,
    StudioCommandCatalog, StudioController, SysVarRegistry, SysVarValue,
};
use serde_json::json;

#[test]
fn sysvar_registry_osmode_bitmask_wildcards_and_direct_entry() {
    let mut ctrl = StudioController::new("empty");
    assert!(SysVarRegistry::entries().len() >= 45);

    // Direct entry with value
    ctrl.execute_command_line("FILLETRAD 4.5");
    assert_eq!(ctrl.get_sysvar("FILLETRAD"), Some(SysVarValue::Float(4.5)));
    assert!((ctrl.aids.fillet_radius - 4.5).abs() < 1e-6);

    // Direct entry without value enters prompt, next input commits value
    ctrl.execute_command_line("TEXTSIZE");
    assert_eq!(ctrl.pending_sysvar_prompt.as_deref(), Some("TEXTSIZE"));
    ctrl.execute_command_line("6.25");
    assert!(ctrl.pending_sysvar_prompt.is_none());
    assert!((ctrl.aids.text_height - 6.25).abs() < 1e-6);

    // SETVAR command & wildcard query
    ctrl.execute_command_line("SETVAR CHAMFERA 3.5");
    assert!((ctrl.aids.chamfer_dist1 - 3.5).abs() < 1e-6);
    let matches = ctrl.list_sysvars("CHAMFER*");
    assert_eq!(matches.len(), 2);

    // OSMODE bitmask roundtrip (Endpoint=1 | Midpoint=2 | Center=4 | Tangent=256 = 263)
    ctrl.execute_command_line("OSMODE 263");
    assert!(ctrl.aids.osnap);
    assert!(ctrl.aids.osnap_modes.endpoint);
    assert!(ctrl.aids.osnap_modes.midpoint);
    assert!(ctrl.aids.osnap_modes.center);
    assert!(ctrl.aids.osnap_modes.tangent);
    assert!(!ctrl.aids.osnap_modes.quadrant);
    assert_eq!(ctrl.get_sysvar("OSMODE"), Some(SysVarValue::Int(263)));

    // Bit 16384 disables OSNAP while preserving individual bits
    ctrl.execute_command_line("OSMODE 16647");
    assert!(!ctrl.aids.osnap);
    assert!(ctrl.aids.osnap_modes.endpoint);

    // Read-only sysvar rejects modification
    assert!(ctrl.set_sysvar("DWGNAME", "NewName").is_err());

    // Fractional annotation scale formatting & parsing
    assert_eq!(format_anno_scale(1.0), "1:1");
    assert_eq!(format_anno_scale(50.0), "1:50");
    assert_eq!(format_anno_scale(0.5), "2:1");
    assert_eq!(format_anno_scale(0.25), "4:1");
    assert!((parse_anno_scale("2:1").unwrap() - 0.5).abs() < 1e-6);
    assert!((parse_anno_scale("1:20").unwrap() - 20.0).abs() < 1e-6);
}

#[test]
fn scr_scripting_engine_samples_pause_resume_and_exports() {
    // All 5 built-in sample scripts execute cleanly with 0 errors
    for sample in built_in_sample_scripts() {
        let mut ctrl = StudioController::new("empty");
        let res = ctrl.run_script_source(sample.name, sample.source);
        assert!(
            res.completed,
            "Sample script '{}' did not complete",
            sample.name
        );
        assert!(
            res.errors.is_empty(),
            "Sample script '{}' had errors: {:?}",
            sample.name,
            res.errors
        );
        if sample.id != "layer-setup" {
            assert!(
                !ctrl.active_doc().studio.current_snapshot().entity_ids.is_empty(),
                "Sample script '{}' created no geometry",
                sample.name
            );
        }
    }

    // PAUSE & RESUME workflow
    let mut ctrl = StudioController::new("empty");
    let script = "; Comment line\nCIRCLE 0,0 10\nPAUSE\nCIRCLE 30,0 15\n";
    let r1 = ctrl.run_script_source("pause-test", script);
    assert!(!r1.completed);
    assert_eq!(r1.paused_at_line, Some(3));
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 1);

    let r2 = ctrl.resume_script_session(false);
    assert!(r2.completed);
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 2);

    // Export history & workflow to .scr
    let hist_scr = export_history_as_script(&["LINE 0,0 10,0".into(), "ZOOM E".into()]);
    assert!(hist_scr.contains("LINE 0,0 10,0"));
    assert!(hist_scr.contains("ZOOM E"));

    let wf_scr = export_workflow_as_script(
        "DemoFlow",
        &[json!({"step": 1, "command": "CIRCLE 0,0 5"})],
    );
    assert!(wf_scr.contains("CIRCLE 0,0 5"));
}

#[test]
fn math_evaluator_transparent_commands_line_undo_close_and_circle_diameter() {
    // Upgraded math evaluator
    assert!((StudioCommandCatalog::eval_numeric("=2^3 + sqrt(16)").unwrap() - 12.0).abs() < 1e-6);
    assert!((StudioCommandCatalog::eval_numeric("atan(1)").unwrap() - 45.0).abs() < 1e-6);
    assert!((StudioCommandCatalog::eval_numeric("asin(0.5)").unwrap() - 30.0).abs() < 1e-6);
    assert!((StudioCommandCatalog::eval_numeric("acos(0.5)").unwrap() - 60.0).abs() < 1e-6);
    assert!((StudioCommandCatalog::eval_numeric("round(3.7) + floor(2.9) + ceil(1.1)").unwrap() - 8.0).abs() < 1e-6);
    assert!((StudioCommandCatalog::eval_numeric("max(3, 9) - min(2, 5)").unwrap() - 7.0).abs() < 1e-6);

    let mut ctrl = StudioController::new("empty");
    let orig_grid = ctrl.aids.grid;

    // LINE + transparent 'GRID + U (undo committed segment) + C (close loop)
    ctrl.execute_command_line("L");
    assert_eq!(ctrl.active_tool, ActiveTool::Line);
    ctrl.execute_command_line("0,0");
    ctrl.execute_command_line("10,0");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 1);

    // Transparent command mid-LINE preserves active tool and tool_points!
    ctrl.execute_command_line("'GRID");
    assert_eq!(ctrl.aids.grid, !orig_grid);
    assert_eq!(ctrl.active_tool, ActiveTool::Line);
    assert_eq!(ctrl.tool_points.len(), 2);

    // Add a 2nd segment then U (Undo) must truly delete that segment!
    ctrl.execute_command_line("10,10");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 2);
    ctrl.execute_command_line("U");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 1);
    assert_eq!(ctrl.tool_points.len(), 2);

    // Add vertex and Close(C) to form closed triangle (3 line segments)
    ctrl.execute_command_line("10,10");
    ctrl.execute_command_line("C");
    assert_eq!(ctrl.active_tool, ActiveTool::Select);
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 3);

    // CIRCLE with Diameter(D) option
    ctrl.execute_command_line("C");
    ctrl.execute_command_line("50,50");
    ctrl.execute_command_line("D");
    ctrl.execute_command_line("20");
    let snap = ctrl.active_doc().studio.current_snapshot();
    let circle_id = snap
        .entity_ids
        .iter()
        .find(|id| snap.objects.get(*id).map(|o| o.short_type()) == Some("Circle"))
        .expect("circle created");
    let r = snap.read(circle_id.clone()).field("Radius").number(0.0);
    assert!((r - 10.0).abs() < 1e-6, "Diameter 20 should yield radius 10, got {r}");
}

#[test]
fn fillet_true_tangent_arc_clipboard_oops_list_layers_and_transforms() {
    let mut ctrl = StudioController::new("empty");
    // Two perpendicular lines meeting at (0,0)
    let l1 = ctrl.commit_line(Vec3::xy(0.0, 0.0), Vec3::xy(20.0, 0.0));
    let l2 = ctrl.commit_line(Vec3::xy(0.0, 0.0), Vec3::xy(0.0, 20.0));
    ctrl.active_doc_mut().studio.selection = vec![l1, l2];

    // Fillet with R=4.0 -> arc must have exact radius ~4.0 and center at (4,4)
    assert!(ctrl.fillet_selection(4.0));
    let snap = ctrl.active_doc().studio.current_snapshot();
    let arc_id = snap
        .entity_ids
        .iter()
        .find(|id| snap.objects.get(*id).map(|o| o.short_type()) == Some("Arc"))
        .expect("fillet arc created");
    let arc_r = snap.read(arc_id.clone()).field("Radius").number(0.0);
    let arc_ctr = snap.read(arc_id.clone()).field("Center").vector(Vec3::ZERO);
    assert!((arc_r - 4.0).abs() < 1e-3, "Expected fillet arc R=4.0, got {arc_r}");
    assert!(
        (arc_ctr.x - 4.0).abs() < 1e-3 && (arc_ctr.y - 4.0).abs() < 1e-3,
        "Expected fillet arc center (4,4), got {arc_ctr:?}"
    );

    // LIST & aggregate metrics
    ctrl.active_doc_mut().studio.selection = vec![arc_id.clone()];
    let report = ctrl.list_selection_report();
    assert!(report.iter().any(|l| l.contains("Arc")));
    let (agg_len, _) = ctrl.selection_aggregate_metrics();
    assert!((agg_len - std::f64::consts::FRAC_PI_2 * 4.0).abs() < 0.05);

    // COPYCLIP + PASTECLIP
    ctrl.execute_command_line("COPYCLIP");
    ctrl.execute_command_line("PASTECLIP 50,50");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 4);

    // ERASE + OOPS
    ctrl.execute_command_line("ERASE");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 3);
    ctrl.execute_command_line("OOPS");
    assert_eq!(ctrl.active_doc().studio.current_snapshot().entity_ids.len(), 4);

    // Layer commands (LAYOFF, LAYON, LAYFRZ, LAYTHW, LAYLCK, LAYULK, LAYMCUR)
    ctrl.create_layer("PIPES", 3);
    ctrl.execute_command_line("LAYOFF PIPES");
    assert!(!ctrl.layer_rows("").iter().find(|r| r.name == "PIPES").unwrap().visible);
    ctrl.execute_command_line("LAYON");
    assert!(ctrl.layer_rows("").iter().find(|r| r.name == "PIPES").unwrap().visible);
    ctrl.execute_command_line("LAYFRZ PIPES");
    assert!(ctrl.layer_rows("").iter().find(|r| r.name == "PIPES").unwrap().frozen);
    ctrl.execute_command_line("LAYTHW");
    assert!(!ctrl.layer_rows("").iter().find(|r| r.name == "PIPES").unwrap().frozen);

    // PolarGuideRay finite length check & GripEditMode Spacebar cycling
    ctrl.aids.ortho = true;
    ctrl.execute_command_line("L");
    ctrl.execute_command_line("0,0");
    ctrl.pointer_move(600.0, 300.0);
    let frame = ctrl.viewport_frame_data(800.0, 600.0);
    if let Some(pg) = frame.polar_guide {
        let seg_len = (pg.end.0 - pg.origin.0).hypot(pg.end.1 - pg.origin.1);
        assert!(seg_len > 100.0 && seg_len.is_finite());
    }
    assert_eq!(ctrl.cycle_grip_edit_mode(), GripEditMode::Move);
    assert_eq!(ctrl.cycle_grip_edit_mode(), GripEditMode::Rotate);

    // PendingUiAction queue for UI-owned dialogs (e.g. SYSVDLG, SCRIPT, UNITS)
    ctrl.cancel_tool();
    ctrl.execute_command_line("SYSVDLG");
    let actions = ctrl.take_pending_ui_actions();
    assert!(actions.contains(&PendingUiAction::OpenDialog("SystemVariables")));

    // recent_commands filters out coordinates & numbers
    let recents = ctrl.recent_commands(10);
    assert!(recents.iter().all(|c| !c.contains(',')));
    assert!(recents.contains(&"SYSVDLG".to_string()));
}
