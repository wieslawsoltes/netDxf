//! Additional Shadow CAD Studio palettes & sub-panels:
//! - Reference Dependency Graph (`References`)
//! - Edit Previews & Visual Diff (`EditPreviews`)
//! - Workflow Recorder & Replay (`Workflows`)
//! - Render Diagnostics (`Diagnostics`)
//! - Enhanced 4-tab Discipline Modules (`Modules`)
//! - Enhanced Branches / Merge / Retained Snapshots / UI Profiles (`Workspaces`)
//! - Enhanced 5-tab AI Agents & MCP (`Agents`)

use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::grids::{build_table3_treedatagrid, flatten_json_to_table_rows, TableRow3};
use crate::state::{
    brush_bg_agent, brush_bg_agent_panel, brush_bg_card, brush_border, brush_text_accent,
    brush_text_bright, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::TextWrapping;
use ferroui_base::{BoxedValue, CornerRadius, Thickness};
use ferroui_cad_controls::icons::{agent_icon, cad_icon};
use ferroui_cad_controls::schematic::{
    CadSchematicCanvas, SchematicEdge, SchematicModel, SchematicNode, SchematicSegment,
};
use ferroui_cad_controls::theme;
use ferroui_controls::{Control, GridLength, GridUnitType, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use netdxf_shadow_agents::AgentPermissionMode;
use std::rc::Rc;

pub fn build_references_tab(state: Rc<StudioAppState>) -> Element {
    let s_ops = Rc::clone(&state);
    let s_body = Rc::clone(&state);

    let top = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(muted_header("Object Reference Dependency Graph"))
        .child(
            text_box()
                .placeholder_text("Root object ID (blank = selected/document)…")
                .height(24.0)
                .font_size(11.0)
                .text(state.ref_root_input.two_way()),
        )
        .child(dynamic(move || -> Element {
            let _ = s_ops.rev.get();
            let active_op = s_ops.controller.borrow().active_ref_operation.clone();
            let mut op_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
            for (op, label) in [
                ("explore", "Explore"),
                ("impact", "Impact"),
                ("cycles", "Cycles"),
                ("path", "Path"),
            ] {
                let s = Rc::clone(&s_ops);
                let is_on = active_op == op;
                if is_on {
                    op_row = op_row.child(accent_btn(label, move || {
                        let root = s.ref_root_input.get_untracked();
                        if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                            ctrl.run_reference_graph_query(op, &root);
                        }
                        s.refresh();
                    }));
                } else {
                    op_row = op_row.child(chrome_btn(label, move || {
                        let root = s.ref_root_input.get_untracked();
                        if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                            ctrl.run_reference_graph_query(op, &root);
                        }
                        s.refresh();
                    }));
                }
            }
            op_row.into()
        }));

    let body = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let (rows, ref_model) = {
            let ctrl = s_body.controller.borrow();
            let rows = if ctrl.last_reference_graph_output.is_null() {
                vec![Rc::new(TableRow3 {
                    key: "hint".into(),
                    col1: "Status".into(),
                    col2: "Idle".into(),
                    col3: "Click Explore, Impact, Cycles, or Path above.".into(),
                })]
            } else {
                flatten_json_to_table_rows(&ctrl.last_reference_graph_output, 200)
            };
            let layers = ctrl.layer_rows("");
            let blocks = ctrl.block_rows();
            let mut nodes = vec![SchematicNode {
                x: 0.0,
                y: 100.0,
                radius: 5.5,
                color: theme::COLOR_ACCENT,
                label: Some("Document".to_string()),
            }];
            let mut edges = Vec::new();
            for (i, l) in layers.iter().take(6).enumerate() {
                let nx = -60.0 + i as f64 * 26.0;
                let ny = 48.0;
                nodes.push(SchematicNode {
                    x: nx,
                    y: ny,
                    radius: 4.0,
                    color: theme::TONE_RESOURCE,
                    label: Some(l.name.chars().take(10).collect()),
                });
                edges.push(SchematicEdge {
                    x0: 0.0,
                    y0: 100.0,
                    x1: nx,
                    y1: ny,
                    color: 0x52647A,
                    width: 1.1,
                });
            }
            for (i, b) in blocks.iter().take(5).enumerate() {
                let nx = -50.0 + i as f64 * 28.0;
                let ny = 4.0;
                nodes.push(SchematicNode {
                    x: nx,
                    y: ny,
                    radius: 4.0,
                    color: theme::TONE_MODIFY,
                    label: Some(b.name.chars().take(10).collect()),
                });
                edges.push(SchematicEdge {
                    x0: 0.0,
                    y0: 48.0,
                    x1: nx,
                    y1: ny,
                    color: 0x6C5E44,
                    width: 1.0,
                });
            }
            let model = SchematicModel {
                background: 0x1B2129,
                title: format!(
                    "Reference DAG ({} layers · {} blocks)",
                    layers.len(),
                    blocks.len()
                ),
                nodes,
                edges,
                segments: Vec::new(),
                empty_message: "Run Explore or Cycles to build DAG".to_string(),
            };
            (rows, model)
        };

        grid()
            .row_definitions("Auto,*")
            .child(
                border()
                    .grid_row(0)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
                    .child(CadSchematicCanvas::with_model(ref_model, 118.0)),
            )
            .child(border().grid_row(1).child(build_table3_treedatagrid(
                ("Group", "Object / Field", "Value"),
                (
                    GridLength::from_pixels(72.0),
                    GridLength::from_pixels(96.0),
                    GridLength::new(1.6, GridUnitType::Star),
                ),
                rows,
                None,
            )))
            .into()
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(body)
        .into()
}

pub fn build_edit_previews_tab(state: Rc<StudioAppState>) -> Element {
    let s_stage = Rc::clone(&state);
    let s_body = Rc::clone(&state);

    let top = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(muted_header("Staged Edit Previews & Diff Overlay"))
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(accent_btn("Stage Move (+10,+10)", move || {
                    if let Ok(mut ctrl) = s_stage.controller.try_borrow_mut() {
                        ctrl.create_move_edit_preview(10.0, 10.0);
                    }
                    s_stage.refresh();
                })),
        );

    let body = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let preview_info = {
            let ctrl = s_body.controller.borrow();
            ctrl.active_edit_preview.as_ref().map(|p| {
                (
                    p.label.clone(),
                    p.added_ids.len(),
                    p.changed_ids.len(),
                    p.removed_ids.len(),
                    flatten_json_to_table_rows(&p.summary_json, 160),
                    p.changed_ids.clone(),
                )
            })
        };

        let Some((label, add, chg, rem, rows, preview_changed)) = preview_info else {
            return text_block()
                .text("No active edit preview. Select entities and click 'Stage Move (+10,+10)' (or right-click viewport) to inspect a visual diff overlay before committing.")
                .font_size(11.0)
                .foreground(Some(brush_text_muted()))
                .into();
        };

        let (before_model, after_model) = {
            let ctrl = s_body.controller.borrow();
            let mut before_segs = Vec::new();
            let mut after_segs = Vec::new();
            let preview_ref = ctrl.active_edit_preview.as_ref();
            let removed_set = preview_ref.map(|p| &p.removed_ids);
            let mut upserted_ids = std::collections::BTreeSet::new();
            if let Some(p) = preview_ref {
                for ch in &p.patch.changes {
                    if ch.after.is_some() {
                        upserted_ids.insert(ch.id.clone());
                    }
                }
            }
            if let Some(scene) = ctrl.active_doc().cached_scene.as_ref() {
                for item in &scene.items {
                    let is_chg = preview_changed.contains(&item.entity);
                    let is_rem = removed_set.is_some_and(|s| s.contains(&item.entity));
                    let is_up = upserted_ids.contains(&item.entity);
                    for c in &item.contours {
                        for w in c.points.windows(2) {
                            before_segs.push(SchematicSegment {
                                x0: w[0].x,
                                y0: w[0].y,
                                x1: w[1].x,
                                y1: w[1].y,
                                color: if is_rem {
                                    0xF87171
                                } else if is_chg {
                                    0xFFBA49
                                } else {
                                    0x6F7E91
                                },
                                width: if is_chg || is_rem { 1.8 } else { 1.0 },
                            });
                            if !is_rem && !is_up {
                                after_segs.push(SchematicSegment {
                                    x0: w[0].x,
                                    y0: w[0].y,
                                    x1: w[1].x,
                                    y1: w[1].y,
                                    color: 0x6F7E91,
                                    width: 1.0,
                                });
                            }
                        }
                    }
                }
            }
            // Extract actual staged `after` geometry from `p.patch.changes`
            if let Some(p) = preview_ref {
                let mut temp_snap = (*ctrl.active_doc().studio.current_snapshot()).clone();
                for ch in &p.patch.changes {
                    if let Some(up) = ch.after.as_ref() {
                        temp_snap.objects.insert(up.id.clone(), std::sync::Arc::new(up.clone()));
                    }
                }
                for ch in &p.patch.changes {
                    let Some(up) = ch.after.as_ref() else {
                        continue;
                    };
                    let r = temp_snap.read(up.id.clone());
                    let color = 0x9AD3B0;
                    match up.short_type() {
                        "Line" => {
                            let s = r.field("StartPoint").vector(netdxf_shadow::Vec3::ZERO);
                            let e = r.field("EndPoint").vector(netdxf_shadow::Vec3::ZERO);
                            after_segs.push(SchematicSegment {
                                x0: s.x,
                                y0: s.y,
                                x1: e.x,
                                y1: e.y,
                                color,
                                width: 1.9,
                            });
                        }
                        "Circle" | "Arc" => {
                            let c = r.field("Center").vector(netdxf_shadow::Vec3::ZERO);
                            let rad = r.field("Radius").number(0.0).max(0.1);
                            let (sa, ea) = if up.short_type() == "Arc" {
                                (
                                    r.field("StartAngle").number(0.0).to_radians(),
                                    r.field("EndAngle").number(90.0).to_radians(),
                                )
                            } else {
                                (0.0, std::f64::consts::TAU)
                            };
                            let mut sweep = (ea - sa).rem_euclid(std::f64::consts::TAU);
                            if sweep < 1e-6 {
                                sweep = std::f64::consts::TAU;
                            }
                            let steps = 20usize;
                            for i in 0..steps {
                                let a0 = sa + sweep * (i as f64 / steps as f64);
                                let a1 = sa + sweep * ((i + 1) as f64 / steps as f64);
                                after_segs.push(SchematicSegment {
                                    x0: c.x + rad * a0.cos(),
                                    y0: c.y + rad * a0.sin(),
                                    x1: c.x + rad * a1.cos(),
                                    y1: c.y + rad * a1.sin(),
                                    color,
                                    width: 1.9,
                                });
                            }
                        }
                        "Polyline2D" | "LwPolyline" | "Polyline3D" => {
                            let pts: Vec<netdxf_shadow::Vec3> = r
                                .field("Vertexes")
                                .items()
                                .iter()
                                .map(|v| {
                                    if v.field("Position").exists() {
                                        v.field("Position").vector(netdxf_shadow::Vec3::ZERO)
                                    } else {
                                        v.vector(netdxf_shadow::Vec3::ZERO)
                                    }
                                })
                                .collect();
                            for w in pts.windows(2) {
                                after_segs.push(SchematicSegment {
                                    x0: w[0].x,
                                    y0: w[0].y,
                                    x1: w[1].x,
                                    y1: w[1].y,
                                    color,
                                    width: 1.9,
                                });
                            }
                            if r.field("IsClosed").boolean(false) && pts.len() >= 3 {
                                let a = pts[pts.len() - 1];
                                let b = pts[0];
                                after_segs.push(SchematicSegment {
                                    x0: a.x,
                                    y0: a.y,
                                    x1: b.x,
                                    y1: b.y,
                                    color,
                                    width: 1.9,
                                });
                            }
                        }
                        _ => {
                            if up.properties.contains_key("Position") {
                                let pt = r.field("Position").vector(netdxf_shadow::Vec3::ZERO);
                                after_segs.push(SchematicSegment {
                                    x0: pt.x - 2.0,
                                    y0: pt.y,
                                    x1: pt.x + 2.0,
                                    y1: pt.y,
                                    color,
                                    width: 1.8,
                                });
                                after_segs.push(SchematicSegment {
                                    x0: pt.x,
                                    y0: pt.y - 2.0,
                                    x1: pt.x,
                                    y1: pt.y + 2.0,
                                    color,
                                    width: 1.8,
                                });
                            }
                        }
                    }
                }
            }
            (
                SchematicModel {
                    background: 0x1B2129,
                    title: "Before".to_string(),
                    nodes: Vec::new(),
                    edges: Vec::new(),
                    segments: before_segs,
                    empty_message: "No geometry".to_string(),
                },
                SchematicModel {
                    background: 0x1B2129,
                    title: "After (Staged Diff)".to_string(),
                    nodes: Vec::new(),
                    edges: Vec::new(),
                    segments: after_segs,
                    empty_message: "No geometry".to_string(),
                },
            )
        };

        let s_apply = Rc::clone(&s_body);
        let s_disc = Rc::clone(&s_body);
        let summary_card = border()
            .grid_row(0)
            .background(Some(brush_bg_card()))
            .padding(Thickness::uniform(6.0))
            .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
            .child(
                stack_panel()
                    .spacing(4.0)
                    .child(
                        text_block()
                            .text(label)
                            .font_size(11.0)
                            .foreground(Some(brush_text_accent())),
                    )
                    .child(
                        text_block()
                            .text(format!(
                                "+{add} added · ~{chg} changed (amber) · -{rem} removed"
                            ))
                            .font_size(10.5)
                            .foreground(Some(brush_text_muted())),
                    )
                    .child(
                        grid()
                            .column_definitions("*,6,*")
                            .child(
                                border()
                                    .grid_column(0)
                                    .child(CadSchematicCanvas::with_model(before_model, 96.0)),
                            )
                            .child(
                                border()
                                    .grid_column(2)
                                    .child(CadSchematicCanvas::with_model(after_model, 96.0)),
                            ),
                    )
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(4.0)
                            .child(accent_btn("Apply as One Edit", move || {
                                if let Ok(mut ctrl) = s_apply.controller.try_borrow_mut() {
                                    ctrl.apply_active_edit_preview();
                                }
                                s_apply.refresh();
                            }))
                            .child(chrome_btn("Discard", move || {
                                if let Ok(mut ctrl) = s_disc.controller.try_borrow_mut() {
                                    ctrl.discard_active_edit_preview();
                                }
                                s_disc.refresh();
                            })),
                    ),
            );

        grid()
            .row_definitions("Auto,*")
            .child(summary_card)
            .child(border().grid_row(1).child(build_table3_treedatagrid(
                ("Section", "Field", "Value"),
                (
                    GridLength::from_pixels(72.0),
                    GridLength::from_pixels(88.0),
                    GridLength::new(1.6, GridUnitType::Star),
                ),
                rows,
                None,
            )))
            .into()
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(body)
        .into()
}

pub fn build_workflows_tab(state: Rc<StudioAppState>) -> Element {
    let s_start = Rc::clone(&state);
    let s_stop = Rc::clone(&state);
    let s_replay = Rc::clone(&state);
    let s_scr = Rc::clone(&state);
    let s_exp = Rc::clone(&state);
    let s_rt = Rc::clone(&state);
    let s_rec_badge = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let top = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(dynamic(move || -> Element {
            let _ = s_rec_badge.rev.get();
            let (rec, n) = {
                let c = s_rec_badge.controller.borrow();
                (c.workflow_recording, c.recorded_workflow_steps.len())
            };
            let label = if rec {
                format!("● RECORDING WORKFLOW ({n} step(s))")
            } else {
                format!("Workflow Recorder & Replay ({n} recorded step(s))")
            };
            text_block()
                .text(label)
                .font_size(10.5)
                .foreground(Some(if rec {
                    theme::brush_rgb(theme::COLOR_CMD_ERR)
                } else {
                    brush_text_muted()
                }))
                .into()
        }))
        .child(
            text_box()
                .placeholder_text("Workflow name…")
                .height(24.0)
                .font_size(11.0)
                .text(state.workflow_name_input.two_way()),
        )
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .line_spacing(4.0)
                .child(accent_btn("Start", move || {
                    let name = s_start.workflow_name_input.get_untracked();
                    if let Ok(mut ctrl) = s_start.controller.try_borrow_mut() {
                        ctrl.workflow_start_recording(&name);
                    }
                    s_start.refresh();
                }))
                .child(chrome_btn("Stop", move || {
                    if let Ok(mut ctrl) = s_stop.controller.try_borrow_mut() {
                        ctrl.workflow_stop_recording();
                    }
                    s_stop.refresh();
                }))
                .child(accent_btn("Replay", move || {
                    let (wf_name, scr) = {
                        let c = s_replay.controller.borrow();
                        (
                            c.workflow_name.clone(),
                            netdxf_shadow_studio_ui::export_workflow_as_script(
                                &c.workflow_name,
                                &c.recorded_workflow_steps,
                            ),
                        )
                    };
                    let was_rec = s_replay.controller.borrow().workflow_recording;
                    if was_rec {
                        s_replay.controller.borrow_mut().workflow_recording = false;
                    }
                    let res = s_replay
                        .controller
                        .borrow_mut()
                        .run_script_source(&format!("workflow:{wf_name}"), &scr);
                    s_replay.drain_pending_ui_actions();
                    if was_rec {
                        s_replay.controller.borrow_mut().workflow_recording = true;
                    }
                    s_replay.controller.borrow_mut().toast_message = Some(format!(
                        "Replayed workflow '{wf_name}': {} command(s), {} error(s).",
                        res.commands_executed,
                        res.errors.len()
                    ));
                    s_replay.refresh();
                }))
                .child(chrome_btn("Export .scr", move || {
                    let scr = {
                        let c = s_scr.controller.borrow();
                        netdxf_shadow_studio_ui::export_workflow_as_script(
                            &c.workflow_name,
                            &c.recorded_workflow_steps,
                        )
                    };
                    s_scr.script_text.set(scr);
                    s_scr
                        .script_status_summary
                        .set("Loaded recorded workflow into Script Runner (.scr).".to_string());
                    s_scr.modal.set(StudioModal::ScriptRunner);
                }))
                .child(chrome_btn("Export JSON…", move || {
                    if let Ok(mut ctrl) = s_exp.controller.try_borrow_mut() {
                        let json = ctrl.workflow_export_json();
                        ctrl.write_agent_file("workflows/recorded-session.json", json);
                        ctrl.toast_message = Some(
                            "Exported workflow JSON to Agent Files (workflows/recorded-session.json)."
                                .to_string(),
                        );
                    }
                    s_exp.save_file_as_native(Some("workflow-json"));
                    s_exp.refresh();
                }))
                .child(chrome_btn("Round-Trip", move || {
                    if let Ok(mut ctrl) = s_rt.controller.try_borrow_mut() {
                        ctrl.workflow_roundtrip_check();
                    }
                    s_rt.refresh();
                })),
        );

    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let rows = {
            let ctrl = s_grid.controller.borrow();
            if ctrl.last_workflow_status.is_null() {
                vec![Rc::new(TableRow3 {
                    key: "idle".into(),
                    col1: "Status".into(),
                    col2: "Idle".into(),
                    col3: "Click Start to record deterministic CAD workflow steps.".into(),
                })]
            } else {
                flatten_json_to_table_rows(&ctrl.last_workflow_status, 160)
            }
        };
        build_table3_treedatagrid(
            ("Section", "Step / Key", "Status / Value"),
            (
                GridLength::from_pixels(72.0),
                GridLength::from_pixels(92.0),
                GridLength::new(1.6, GridUnitType::Star),
            ),
            rows,
            None,
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(grid_host)
        .into()
}

pub fn build_diagnostics_tab(state: Rc<StudioAppState>) -> Element {
    let s_ref = Rc::clone(&state);
    let s_shx = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let top = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(muted_header("Render Diagnostics & Telemetry"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(accent_btn("Refresh Telemetry", move || {
                    if let Ok(mut ctrl) = s_ref.controller.try_borrow_mut() {
                        ctrl.refresh_diagnostics_report();
                    }
                    s_ref.refresh();
                }))
                .child(chrome_btn("Load SHX Font…", move || {
                    s_shx.open_shx_font_native();
                })),
        );

    // Strictly immutable borrow() inside dynamic (no borrow_mut() re-entrancy hazard!)
    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let rows: Vec<Rc<TableRow3>> = {
            let ctrl = s_grid.controller.borrow();
            let mut out = Vec::new();
            for (k, v) in ctrl.drawing_summary_rows() {
                out.push(Rc::new(TableRow3 {
                    key: k.clone(),
                    col1: "Drawing".into(),
                    col2: k,
                    col3: v,
                }));
            }
            for (i, line) in ctrl.last_diagnostics_report.iter().enumerate() {
                let (k, v) = line
                    .split_once(':')
                    .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                    .unwrap_or_else(|| (format!("Metric {}", i + 1), line.clone()));
                out.push(Rc::new(TableRow3 {
                    key: format!("diag-{i}"),
                    col1: "Render".into(),
                    col2: k,
                    col3: v,
                }));
            }
            out
        };
        build_table3_treedatagrid(
            ("Category", "Metric", "Value"),
            (
                GridLength::from_pixels(64.0),
                GridLength::from_pixels(100.0),
                GridLength::new(1.5, GridUnitType::Star),
            ),
            rows,
            None,
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(grid_host)
        .into()
}

pub fn build_modules_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let s_hdr = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let top = border().grid_row(0).child(dynamic(move || -> Element {
        let _ = s_hdr.rev.get();
        let (modules, active_mod, subtab) = {
            let ctrl = s_hdr.controller.borrow();
            (
                ctrl.module_rows(),
                ctrl.active_module_id.clone(),
                ctrl.active_module_subtab.clone(),
            )
        };

        let mut disc_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
        for m in &modules {
            let s = Rc::clone(&s_hdr);
            let s_tog = Rc::clone(&s_hdr);
            let id = m.id.clone();
            let id_t = m.id.clone();
            let is_on = active_mod == m.id;
            let status_dot = if m.enabled { "●" } else { "○" };
            let name_btn = button()
                .height(22.0)
                .min_height(0.0)
                .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                .class(if is_on { "cad-accent-btn" } else { "cad-chrome-btn" })
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::new(theme::RADIUS_SM, 0.0, 0.0, theme::RADIUS_SM))
                .on_click(move |_| {
                    if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                        ctrl.active_module_id = id.clone();
                        ctrl.run_module_analysis(&id);
                    }
                    s.refresh();
                })
                .child(
                    text_block()
                        .text(format!("{status_dot} {}", m.name))
                        .font_size(10.5)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(if is_on {
                            brush_text_bright()
                        } else if m.enabled {
                            brush_text_primary()
                        } else {
                            brush_text_muted()
                        })),
                );
            let power_btn = button()
                .width(22.0)
                .height(22.0)
                .min_height(0.0)
                .padding(Thickness::uniform(0.0))
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .class("cad-chrome-btn")
                .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0))
                .corner_radius(CornerRadius::new(0.0, theme::RADIUS_SM, theme::RADIUS_SM, 0.0))
                .tool_tip_tip(Some(Rc::new(format!(
                    "{} {} module",
                    if m.enabled { "Disable" } else { "Enable" },
                    m.name
                )) as BoxedValue))
                .on_click(move |_| {
                    if let Ok(mut ctrl) = s_tog.controller.try_borrow_mut() {
                        ctrl.toggle_module(&id_t);
                    }
                    s_tog.refresh();
                })
                .child(
                    text_block()
                        .text(if m.enabled { "✓" } else { "○" })
                        .font_size(10.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(if m.enabled {
                            theme::brush_rgb(theme::COLOR_STATUS_LOCAL)
                        } else {
                            brush_text_muted()
                        })),
                );
            disc_row = disc_row.child(
                stack_panel()
                    .orientation(Orientation::Horizontal)
                    .spacing(0.0)
                    .child(name_btn)
                    .child(power_btn),
            );
        }

        let mut sub_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
        for (key, label) in [
            ("schedules", "Schedules"),
            ("validation", "Validation"),
            ("connectivity", "Connectivity"),
            ("symbols", "Symbols"),
        ] {
            let s = Rc::clone(&s_hdr);
            let is_on = subtab == key;
            let btn_el = if is_on {
                accent_btn(label, move || {
                    if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                        ctrl.active_module_subtab = key.to_string();
                        let mid = ctrl.active_module_id.clone();
                        if key == "symbols" {
                            ctrl.open_palette(netdxf_shadow_studio_ui::PaletteId::Symbols);
                        } else {
                            ctrl.run_module_analysis(&mid);
                        }
                    }
                    if key == "symbols" {
                        s.sync_dock_active_palette();
                    }
                    s.refresh();
                })
            } else {
                chrome_btn(label, move || {
                    if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                        ctrl.active_module_subtab = key.to_string();
                        let mid = ctrl.active_module_id.clone();
                        if key == "symbols" {
                            ctrl.open_palette(netdxf_shadow_studio_ui::PaletteId::Symbols);
                        } else {
                            ctrl.run_module_analysis(&mid);
                        }
                    }
                    if key == "symbols" {
                        s.sync_dock_active_palette();
                    }
                    s.refresh();
                })
            };
            sub_row = sub_row.child(btn_el);
        }

        let s_csv = Rc::clone(&s_hdr);
        let active_mod_c = active_mod.clone();
        stack_panel()
            .spacing(4.0)
            .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
            .child(muted_header("Discipline Modules (P&ID · Electrical · Piping)"))
            .child(disc_row)
            .child(sub_row)
            .child(chrome_btn("Export Schedule CSV…", move || {
                if let Ok(mut ctrl) = s_csv.controller.try_borrow_mut() {
                    ctrl.active_module_id = active_mod_c.clone();
                }
                s_csv.save_file_as_native(Some("csv"));
            }))
            .into()
    }));

    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let rows = {
            let ctrl = s_grid.controller.borrow();
            if ctrl.last_module_output.is_null() {
                vec![Rc::new(TableRow3 {
                    key: "idle".into(),
                    col1: "Module".into(),
                    col2: "Ready".into(),
                    col3: "Select a discipline and sub-view above to run analysis.".into(),
                })]
            } else {
                flatten_json_to_table_rows(&ctrl.last_module_output, 250)
            }
        };
        build_table3_treedatagrid(
            ("Section", "Item / Tag", "Details"),
            (
                GridLength::from_pixels(72.0),
                GridLength::from_pixels(92.0),
                GridLength::new(1.8, GridUnitType::Star),
            ),
            rows,
            None,
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(grid_host)
        .into()
}

pub fn build_workspaces_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let merge_preview_banner = signal(String::new());
    let s_fork = Rc::clone(&state);
    let s_ret = Rc::clone(&state);
    let s_save_ws = Rc::clone(&state);
    let s_tr = Rc::clone(&state);
    let s_body = Rc::clone(&state);

    let top = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(muted_header("Immutable Branches & UI Workspaces"))
        .child(
            grid()
                .column_definitions("*,Auto,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .child(
                            text_box()
                                .placeholder_text("Branch / snapshot name…")
                                .height(24.0)
                                .font_size(11.0)
                                .text(state.new_snapshot_name.two_way()),
                        ),
                )
                .child(border().grid_column(1).margin(Thickness::new(0.0, 0.0, 4.0, 0.0)).child(
                    accent_btn("Fork", move || {
                        let name = s_fork.new_snapshot_name.get_untracked();
                        if let Ok(mut ctrl) = s_fork.controller.try_borrow_mut() {
                            ctrl.fork_workspace_branch(&name);
                        }
                        s_fork.refresh();
                    }),
                ))
                .child(border().grid_column(2).child(chrome_btn("Retain", move || {
                    let name = s_ret.new_snapshot_name.get_untracked();
                    if let Ok(mut ctrl) = s_ret.controller.try_borrow_mut() {
                        ctrl.retain_snapshot_branch(&name);
                    }
                    s_ret.refresh();
                }))),
        )
        .child(
            grid()
                .column_definitions("*,Auto,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .child(
                            text_box()
                                .placeholder_text("Workspace profile name…")
                                .height(24.0)
                                .font_size(11.0)
                                .text(state.new_workspace_name.two_way()),
                        ),
                )
                .child(border().grid_column(1).margin(Thickness::new(0.0, 0.0, 4.0, 0.0)).child(
                    chrome_btn("Save WS", move || {
                        let name = s_save_ws.new_workspace_name.get_untracked();
                        if let Ok(mut ctrl) = s_save_ws.controller.try_borrow_mut() {
                            ctrl.save_workspace_profile(name);
                        }
                        s_save_ws.persist_preferences();
                        s_save_ws.refresh();
                    }),
                ))
                .child(border().grid_column(2).child(chrome_btn("JSON…", move || {
                    let json = s_tr.controller.borrow().export_ui_workspaces_json();
                    s_tr.transfer_json_input.set(json);
                    s_tr.modal.set(StudioModal::WorkspaceTransfer);
                }))),
        );

    let body = scroll_viewer().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let banner = merge_preview_banner.get();
        let (branches, profiles, active_ws, ro_rev) = {
            let ctrl = s_body.controller.borrow();
            (
                ctrl.snapshot_branch_names(),
                ctrl.workspace_profiles.clone(),
                ctrl.active_workspace_name.clone(),
                ctrl.readonly_snapshot_rev,
            )
        };

        let mut col = stack_panel().spacing(5.0);
        if let Some(rev) = ro_rev {
            let s_ex = Rc::clone(&s_body);
            col = col.child(accent_btn(&format!("Exit Read-Only r{rev}"), move || {
                if let Ok(mut ctrl) = s_ex.controller.try_borrow_mut() {
                    ctrl.exit_readonly_snapshot();
                }
                s_ex.refresh();
            }));
        }

        if !banner.is_empty() {
            col = col.child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(6.0))
                    .child(
                        text_block()
                            .text(banner)
                            .font_size(10.5)
                            .foreground(Some(brush_text_accent())),
                    ),
            );
        }

        for (name, rev, count) in branches {
            let s_sw = Rc::clone(&s_body);
            let s_ro = Rc::clone(&s_body);
            let s_prv = Rc::clone(&s_body);
            let s_mg = Rc::clone(&s_body);
            let s_del = Rc::clone(&s_body);
            let mb = merge_preview_banner;
            let n1 = name.clone();
            let n2 = name.clone();
            let n3 = name.clone();
            let n4 = name.clone();
            let n5 = name.clone();
            col = col.child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(5.0))
                    .child(
                        stack_panel()
                            .spacing(3.0)
                            .child(
                                text_block()
                                    .text(format!("{name} · r{rev} · {count} entities"))
                                    .font_size(11.0)
                                    .foreground(Some(brush_text_primary())),
                            )
                            .child(
                                wrap_panel()
                                    .item_spacing(4.0)
                                    .child(chrome_btn("Switch", move || {
                                        if let Ok(mut ctrl) = s_sw.controller.try_borrow_mut() {
                                            ctrl.switch_workspace_branch(&n1);
                                        }
                                        s_sw.refresh();
                                    }))
                                    .child(chrome_btn("View R/O", move || {
                                        if let Ok(mut ctrl) = s_ro.controller.try_borrow_mut() {
                                            ctrl.view_retained_snapshot(&n2);
                                        }
                                        s_ro.refresh();
                                    }))
                                    .child(chrome_btn("Preview Merge", move || {
                                        let summary = s_prv.controller.borrow().preview_branch_merge(&n3);
                                        mb.set(format!("Merge Preview '{n3}': {summary}"));
                                    }))
                                    .child(accent_btn("Apply Merge", move || {
                                        if let Ok(mut ctrl) = s_mg.controller.try_borrow_mut() {
                                            ctrl.apply_branch_merge(&n4);
                                        }
                                        s_mg.refresh();
                                    }))
                                    .child(chrome_btn("Del", move || {
                                        if let Ok(mut ctrl) = s_del.controller.try_borrow_mut() {
                                            ctrl.delete_snapshot_branch(&n5);
                                        }
                                        s_del.refresh();
                                    })),
                            ),
                    ),
            );
        }

        col = col.child(muted_header("UI Workspace Profiles"));
        for p in profiles {
            let s_ap = Rc::clone(&s_body);
            let s_rm = Rc::clone(&s_body);
            let pname = p.name.clone();
            let pname_rm = p.name.clone();
            let is_cur = pname == active_ws;
            let mut row = stack_panel().orientation(Orientation::Horizontal).spacing(4.0);
            let lbl = if p.preset {
                format!("★ {}", p.name)
            } else {
                p.name.clone()
            };
            if is_cur {
                row = row.child(accent_btn(&lbl, move || {
                    if let Ok(mut ctrl) = s_ap.controller.try_borrow_mut() {
                        ctrl.apply_workspace_profile(&pname);
                    }
                    s_ap.sync_dock_layout();
                    s_ap.refresh();
                }));
            } else {
                row = row.child(chrome_btn(&lbl, move || {
                    if let Ok(mut ctrl) = s_ap.controller.try_borrow_mut() {
                        ctrl.apply_workspace_profile(&pname);
                    }
                    s_ap.sync_dock_layout();
                    s_ap.refresh();
                }));
            }
            if !p.preset {
                row = row.child(chrome_btn("×", move || {
                    if let Ok(mut ctrl) = s_rm.controller.try_borrow_mut() {
                        ctrl.delete_workspace_profile(&pname_rm);
                    }
                    s_rm.persist_preferences();
                    s_rm.refresh();
                }));
            }
            col = col.child(row);
        }
        col.into()
    }));

    grid()
        .row_definitions("Auto,*")
        .child(top)
        .child(body)
        .into()
}

/// Focus-safe 7-tab Shadow Agent workspace (`Chat`, `MCP (22)`, `Files`, `Local RPC`,
/// `Context`, `Efficiency`, `Settings`) with persistent composer `TextBox`es outside `dynamic`,
/// Enter-to-send, real `New Thread` reset, role-styled Fluent chat bubbles, inline Edit Preview
/// diff approval card, and `TreeDataGrid` MCP/Efficiency tables.
/// Converts compact JSON blobs in assistant/tool messages into crisp readable lines.
fn format_agent_body_readable(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        let rows = flatten_json_to_table_rows(&val, 16);
        if !rows.is_empty() {
            return rows
                .into_iter()
                .map(|r| {
                    if r.col1.is_empty() || r.col1 == "Info" {
                        format!("• {}: {}", r.col2, r.col3)
                    } else {
                        format!("• {} · {}: {}", r.col1, r.col2, r.col3)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
    }
    trimmed.to_string()
}

fn agent_action_card(
    icon: Element,
    title: &str,
    subtitle: &str,
    on_click: impl Fn() + 'static,
) -> Element {
    button()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .vertical_content_alignment(VerticalAlignment::Center)
        .min_height(0.0)
        .padding(Thickness::new(9.0, 8.0, 10.0, 8.0))
        .class("cad-chrome-btn")
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
        .on_click(move |_| on_click())
        .child(
            grid()
                .column_definitions("Auto,*")
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .child(
                    border()
                        .grid_column(0)
                        .width(28.0)
                        .height(28.0)
                        .margin(Thickness::new(0.0, 0.0, 9.0, 0.0))
                        .background(Some(theme::brush_rgb(0x1E2F42)))
                        .border_brush(Some(theme::brush_rgb(theme::COLOR_AGENT_EDGE)))
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(icon),
                )
                .child(
                    stack_panel()
                        .grid_column(1)
                        .spacing(2.0)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(
                            text_block()
                                .text(title.to_string())
                                .font_size(11.0)
                                .text_wrapping(TextWrapping::Wrap)
                                .foreground(Some(brush_text_bright())),
                        )
                        .child(
                            text_block()
                                .text(subtitle.to_string())
                                .font_size(10.0)
                                .text_wrapping(TextWrapping::Wrap)
                                .foreground(Some(brush_text_muted())),
                        ),
                ),
        )
        .into()
}

pub fn build_agents_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let s_tabs = Rc::clone(&state);
    let s_body = Rc::clone(&state);
    let s_send_enter = Rc::clone(&state);
    let s_send_btn = Rc::clone(&state);
    let s_att_btn = Rc::clone(&state);
    let s_comp_bar = Rc::clone(&state);

    let vis_chat = signal(true);
    let vis_mcp = signal(false);
    let vis_files = signal(false);
    let vis_host = signal(false);
    {
        let s_eff = Rc::clone(&state);
        effect(move || {
            let _ = s_eff.rev.get();
            let st = s_eff.controller.borrow().active_agent_subtab.clone();
            let c = st == "conversation" || st.is_empty();
            let m = st == "mcp";
            let f = st == "files";
            let h = st == "local" || st == "host";
            if vis_chat.get_untracked() != c {
                vis_chat.set(c);
            }
            if vis_mcp.get_untracked() != m {
                vis_mcp.set(m);
            }
            if vis_files.get_untracked() != f {
                vis_files.set(f);
            }
            if vis_host.get_untracked() != h {
                vis_host.set(h);
            }
        });
    }

    // Compact non-clipping Fluent Pivot tab strip (fits all 6 tabs inside 260px!)
    let subtab_bar = border()
        .grid_row(0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .border_brush(Some(theme::brush_rgb(theme::COLOR_BORDER_SUBTLE)))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .child(dynamic(move || -> Element {
            let _ = s_tabs.rev.get();
            let subtab = s_tabs.controller.borrow().active_agent_subtab.clone();
            let mut tabs_row = wrap_panel().item_spacing(1.0).line_spacing(2.0);
            for (key, label) in [
                ("conversation", "Chat"),
                ("mcp", "Tools"),
                ("files", "Files"),
                ("context", "Context"),
                ("efficiency", "Metrics"),
                ("local", "Host"),
            ] {
                let s = Rc::clone(&s_tabs);
                let is_on = subtab == key || (key == "local" && subtab == "host");
                tabs_row = tabs_row.child(
                    border()
                        .border_brush(Some(if is_on {
                            theme::brush_rgb(theme::COLOR_ACCENT)
                        } else {
                            theme::brush_argb(0, 0)
                        }))
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 2.0))
                        .child(
                            button()
                                .height(24.0)
                                .min_height(0.0)
                                .padding(Thickness::new(5.0, 0.0, 5.0, 0.0))
                                .horizontal_content_alignment(HorizontalAlignment::Center)
                                .vertical_content_alignment(VerticalAlignment::Center)
                                .class("cad-icon-btn")
                                .on_click(move |_| {
                                    if let Ok(mut c) = s.controller.try_borrow_mut() {
                                        c.active_agent_subtab = key.to_string();
                                    }
                                    s.refresh();
                                })
                                .child(
                                    text_block()
                                        .text(label)
                                        .font_size(10.0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .foreground(Some(if is_on {
                                            brush_text_accent()
                                        } else {
                                            brush_text_muted()
                                        })),
                                ),
                        ),
                );
            }
            tabs_row.into()
        }));

    // Persistent focus-safe inputs for Tools, Files, and Host tabs (NEVER unmounted during typing!)
    let s_mcp_run = Rc::clone(&state);
    let persistent_mcp_inputs = border()
        .is_visible(vis_mcp)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .child(
            stack_panel()
                .spacing(5.0)
                .child(
                    text_box()
                        .height(25.0)
                        .font_size(11.0)
                        .placeholder_text("MCP tool name (e.g. shadow.drawing.stats)")
                        .text(state.mcp_tool_name.two_way()),
                )
                .child(
                    text_box()
                        .height(25.0)
                        .font_size(11.0)
                        .placeholder_text("JSON arguments (e.g. {})")
                        .text(state.mcp_args_input.two_way()),
                )
                .child(accent_btn("Run MCP Tool", move || {
                    let tool = s_mcp_run.mcp_tool_name.get_untracked();
                    let args_s = s_mcp_run.mcp_args_input.get_untracked();
                    if let Ok(mut ctrl) = s_mcp_run.controller.try_borrow_mut()
                        && let Err(e) = ctrl.run_mcp_tool(&tool, &args_s)
                    {
                        ctrl.log_error(e);
                    }
                    s_mcp_run.refresh();
                })),
        );

    let s_file_save = Rc::clone(&state);
    let s_file_rep = Rc::clone(&state);
    let persistent_files_inputs = border()
        .is_visible(vis_files)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .child(
            stack_panel()
                .spacing(5.0)
                .child(muted_header("Agent Workspace Files & CAD Reports"))
                .child(
                    text_box()
                        .height(25.0)
                        .font_size(11.0)
                        .placeholder_text("Workspace path (e.g. reports/drawing-audit.md)")
                        .text(state.agent_file_path.two_way()),
                )
                .child(
                    text_box()
                        .height(86.0)
                        .font_size(10.5)
                        .class("cad-multiline")
                        .accepts_return(true)
                        .text_wrapping(TextWrapping::Wrap)
                        .placeholder_text("Markdown or JSON report content…")
                        .text(state.agent_file_content.two_way()),
                )
                .child(
                    wrap_panel()
                        .item_spacing(4.0)
                        .line_spacing(4.0)
                        .child(accent_btn("Save File", move || {
                            let p = s_file_save.agent_file_path.get_untracked();
                            let c = s_file_save.agent_file_content.get_untracked();
                            if let Ok(mut ctrl) = s_file_save.controller.try_borrow_mut() {
                                ctrl.write_agent_file(&p, c);
                            }
                            s_file_save.refresh();
                        }))
                        .child(chrome_btn("Generate Audit Report", move || {
                            let md = s_file_rep.controller.borrow().generate_drawing_audit_markdown();
                            let path = "reports/drawing-audit.md".to_string();
                            s_file_rep.agent_file_path.set(path.clone());
                            s_file_rep.agent_file_content.set(md.clone());
                            if let Ok(mut ctrl) = s_file_rep.controller.try_borrow_mut() {
                                ctrl.write_agent_file(&path, md);
                            }
                            s_file_rep.refresh();
                        })),
                ),
        );

    let s_host_conn = Rc::clone(&state);
    let s_host_disc = Rc::clone(&state);
    let persistent_host_inputs = border()
        .is_visible(vis_host)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .child(
            stack_panel()
                .spacing(6.0)
                .child(
                    text_box()
                        .height(25.0)
                        .font_size(11.0)
                        .placeholder_text("Path to stdio JSON-RPC agent host binary…")
                        .text(state.external_host_path.two_way()),
                )
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(5.0)
                        .child(accent_btn("Connect RPC Host", move || {
                            let bin = s_host_conn.external_host_path.get_untracked();
                            if let Ok(mut ctrl) = s_host_conn.controller.try_borrow_mut()
                                && let Err(e) = ctrl.connect_external_agent_host(&bin)
                            {
                                ctrl.log_error(e);
                            }
                            s_host_conn.refresh();
                        }))
                        .child(chrome_btn("Disconnect", move || {
                            if let Ok(mut ctrl) = s_host_disc.controller.try_borrow_mut() {
                                ctrl.disconnect_external_agent_host();
                            }
                            s_host_disc.refresh();
                        })),
                ),
        );

    let persistent_subtab_editors = stack_panel()
        .grid_row(1)
        .spacing(0.0)
        .child(persistent_mcp_inputs)
        .child(persistent_files_inputs)
        .child(persistent_host_inputs);

    // Persistent Modern Fluent Composer Card (mounted ONCE outside dynamic so typing NEVER drops focus!)
    let composer_controls = dynamic(move || -> Element {
        let _ = s_comp_bar.rev.get();
        let (perm_mode, ref_cnt, mcp_tools) = {
            let ctrl = s_comp_bar.controller.borrow();
            (
                ctrl.agent_session.options.permission_mode,
                ctrl.attached_agent_references.len(),
                ctrl.mcp_tool_catalog_list(),
            )
        };

        // Permission mode quick flyout
        let perm_fly = MenuFlyout::new();
        perm_fly.set_placement(PlacementMode::TopEdgeAlignedLeft);
        for (lbl, mode) in [
            ("Read Only (Inspect)", AgentPermissionMode::ReadOnly),
            ("Workspace (Approve Edits)", AgentPermissionMode::WorkspaceWrite),
            ("Full Access (Auto)", AgentPermissionMode::FullAccess),
        ] {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new(format!(
                "{} {lbl}",
                if perm_mode == mode { "●" } else { "○" }
            ))));
            let s_p = Rc::clone(&s_comp_bar);
            mi.click(move |_, _| {
                if let Ok(mut ctrl) = s_p.controller.try_borrow_mut() {
                    ctrl.set_agent_permission_mode(mode);
                }
                s_p.refresh();
            });
            perm_fly.items().add(Some(Control::boxed(mi)));
        }
        let perm_short = match perm_mode {
            AgentPermissionMode::ReadOnly => "Safe",
            AgentPermissionMode::WorkspaceWrite => "Preview",
            AgentPermissionMode::FullAccess => "Auto",
        };

        // Slash MCP Tools picker flyout (all registered MCP tools)
        let slash_fly = MenuFlyout::new();
        slash_fly.set_placement(PlacementMode::TopEdgeAlignedLeft);
        for (tname, _desc) in mcp_tools.into_iter() {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new(format!("/{tname}"))));
            let s_t = Rc::clone(&s_comp_bar);
            let tc = tname.clone();
            mi.click(move |_, _| {
                if let Ok(mut ctrl) = s_t.controller.try_borrow_mut() {
                    ctrl.send_agent_prompt(&format!("/tool {tc} {{}}"));
                }
                s_t.refresh();
            });
            slash_fly.items().add(Some(Control::boxed(mi)));
        }

        let s_att = Rc::clone(&s_att_btn);
        let s_send = Rc::clone(&s_send_btn);
        grid()
            .column_definitions("Auto,Auto,Auto,*,Auto")
            .child(
                button()
                    .grid_column(0)
                    .height(23.0)
                    .min_height(0.0)
                    .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                    .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                    .horizontal_content_alignment(HorizontalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .class("cad-chrome-btn")
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new("Agent Permission Mode".to_string()) as BoxedValue))
                    .flyout(Some(perm_fly.upcast()))
                    .child(
                        text_block()
                            .text(format!("{perm_short} ▲"))
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(brush_text_primary())),
                    ),
            )
            .child(
                button()
                    .grid_column(1)
                    .height(23.0)
                    .min_height(0.0)
                    .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                    .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                    .horizontal_content_alignment(HorizontalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .class("cad-chrome-btn")
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new("Insert & Run MCP CAD Tool".to_string()) as BoxedValue))
                    .flyout(Some(slash_fly.upcast()))
                    .child(
                        text_block()
                            .text("/ Tools")
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(brush_text_accent())),
                    ),
            )
            .child(
                button()
                    .grid_column(2)
                    .height(23.0)
                    .min_height(0.0)
                    .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                    .horizontal_content_alignment(HorizontalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .class("cad-chrome-btn")
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new("Attach Selected Entities as @Ref".to_string()) as BoxedValue))
                    .on_click(move |_| {
                        if let Ok(mut ctrl) = s_att.controller.try_borrow_mut() {
                            ctrl.attach_selection_to_agent();
                        }
                        s_att.refresh();
                    })
                    .child(
                        text_block()
                            .text(if ref_cnt > 0 {
                                format!("@Sel ({ref_cnt})")
                            } else {
                                "+ @Sel".to_string()
                            })
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(if ref_cnt > 0 {
                                brush_text_accent()
                            } else {
                                brush_text_primary()
                            })),
                    ),
            )
            .child(
                button()
                    .grid_column(4)
                    .height(23.0)
                    .min_height(0.0)
                    .padding(Thickness::new(10.0, 0.0, 10.0, 0.0))
                    .horizontal_content_alignment(HorizontalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .class("cad-accent-btn")
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new("Send Prompt (Enter)".to_string()) as BoxedValue))
                    .on_click(move |_| {
                        let p = s_send.agent_prompt_input.get_untracked();
                        if !p.trim().is_empty() {
                            if let Ok(mut ctrl) = s_send.controller.try_borrow_mut() {
                                ctrl.send_agent_prompt(&p);
                            }
                            s_send.agent_prompt_input.set(String::new());
                            s_send.refresh();
                        }
                    })
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(4.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .child(
                                text_block()
                                    .text("Send")
                                    .font_size(10.5)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .foreground(Some(brush_text_bright())),
                            )
                            .child(agent_icon("send", 11.0, theme::COLOR_TEXT_BRIGHT)),
                    ),
            )
            .into()
    });

    let chat_composer = border()
        .grid_row(3)
        .is_visible(vis_chat)
        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
        .background(Some(brush_bg_agent_panel()))
        .border_brush(Some(theme::brush_rgb(theme::COLOR_AGENT_EDGE)))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
        .padding(Thickness::uniform(7.0))
        .child(
            stack_panel()
                .spacing(6.0)
                .child(
                    text_box()
                        .min_height(32.0)
                        .padding(Thickness::new(8.0, 5.0, 8.0, 5.0))
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .text_wrapping(TextWrapping::Wrap)
                        .placeholder_text("Ask about drawing, layers, or /tool …")
                        .font_size(11.0)
                        .background(Some(theme::brush_rgb(0x1B2027)))
                        .border_brush(Some(theme::brush_rgb(0x313946)))
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .text(state.agent_prompt_input.two_way())
                        .with(move |tb| {
                            let se = Rc::clone(&s_send_enter);
                            let _ = tb.add_handler_with(
                                InputElement::key_down_event(),
                                move |_, e| {
                                    if e.key == Key::Return {
                                        let p = se.agent_prompt_input.get_untracked();
                                        if !p.trim().is_empty() {
                                            if let Ok(mut ctrl) = se.controller.try_borrow_mut() {
                                                ctrl.send_agent_prompt(&p);
                                            }
                                            se.agent_prompt_input.set(String::new());
                                            se.refresh();
                                            e.set_handled(true);
                                        }
                                    }
                                },
                                RoutingStrategies::TUNNEL,
                                false,
                            );
                        }),
                )
                .child(composer_controls),
        );

    let tab_body = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let (
            subtab,
            transcript,
            approvals,
            ref_chips,
            mcp_tools,
            mcp_res,
            ext_status,
            perm_mode,
            active_ep,
            files,
            eff_rows,
            doc_stats,
        ) = {
            let ctrl = s_body.controller.borrow();
            let tr: Vec<(String, String, String)> = ctrl
                .agent_session
                .transcript()
                .iter()
                .rev()
                .take(24)
                .rev()
                .map(|e| {
                    let has_tool = e.content.iter().any(|c| c.name.is_some());
                    let tool_name = e
                        .content
                        .iter()
                        .find_map(|c| c.name.clone())
                        .unwrap_or_default();
                    let body = e
                        .content
                        .iter()
                        .map(|c| format_agent_body_readable(&c.text))
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let kind = if has_tool {
                        if body.is_empty() && !e.role.eq_ignore_ascii_case("user") {
                            "tool_call".to_string()
                        } else {
                            "tool_result".to_string()
                        }
                    } else if e.role.eq_ignore_ascii_case("user") {
                        "user".to_string()
                    } else if e.role.eq_ignore_ascii_case("tool") {
                        "tool_result".to_string()
                    } else {
                        "assistant".to_string()
                    };
                    let display_body = if body.is_empty() && !tool_name.is_empty() {
                        format!("Invoked {tool_name}")
                    } else {
                        body
                    };
                    (kind, tool_name, display_body)
                })
                .collect();
            let apps: Vec<(String, String)> = ctrl
                .agent_session
                .approvals
                .iter()
                .filter(|a| a.approved.is_none())
                .map(|a| (a.id.clone(), a.tool.clone()))
                .collect();
            let ep_label = ctrl.active_edit_preview.as_ref().map(|e| e.label.clone());
            let doc = ctrl.active_doc();
            let snap = doc.studio.current_snapshot();
            let stats = (
                doc.title.clone(),
                snap.entity_ids.len(),
                doc.studio.layers().len(),
                doc.studio.selection.len(),
            );
            (
                ctrl.active_agent_subtab.clone(),
                tr,
                apps,
                ctrl.agent_reference_chips(),
                ctrl.mcp_tool_catalog_list(),
                ctrl.last_mcp_result.clone(),
                ctrl.external_agent_status.clone(),
                ctrl.agent_session.options.permission_mode,
                ep_label,
                ctrl.list_agent_files(),
                ctrl.agent_efficiency_rows(),
                stats,
            )
        };

        match subtab.as_str() {
            "mcp" => {
                let s_pick = Rc::clone(&s_body);
                let mut res_host = stack_panel().spacing(4.0);
                if !mcp_res.is_empty()
                    && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&mcp_res)
                {
                    let res_rows = flatten_json_to_table_rows(&parsed, 120);
                    res_host = res_host.child(
                        border()
                            .height(118.0)
                            .margin(Thickness::new(0.0, 0.0, 0.0, 5.0))
                            .child(build_table3_treedatagrid(
                                ("Section", "Key", "Value"),
                                (
                                    GridLength::from_pixels(68.0),
                                    GridLength::from_pixels(92.0),
                                    GridLength::new(1.5, GridUnitType::Star),
                                ),
                                res_rows,
                                None,
                            )),
                    );
                }
                let tool_rows: Vec<Rc<TableRow3>> = mcp_tools
                    .into_iter()
                    .map(|(name, desc)| {
                        let cat = name.split('.').nth(1).unwrap_or("core").to_string();
                        Rc::new(TableRow3 {
                            key: name.clone(),
                            col1: name,
                            col2: cat,
                            col3: desc,
                        })
                    })
                    .collect();
                grid()
                    .row_definitions("Auto,*")
                    .child(res_host.grid_row(0))
                    .child(
                        border().grid_row(1).child(build_table3_treedatagrid(
                            ("MCP Tool (click to select)", "Area", "Description"),
                            (
                                GridLength::new(1.4, GridUnitType::Star),
                                GridLength::from_pixels(58.0),
                                GridLength::new(1.4, GridUnitType::Star),
                            ),
                            tool_rows,
                            Some(Rc::new(move |n| {
                                s_pick.mcp_tool_name.set(n.clone());
                                if s_pick.mcp_args_input.get_untracked().trim().is_empty() {
                                    s_pick.mcp_args_input.set("{}".to_string());
                                }
                                if let Ok(mut ctrl) = s_pick.controller.try_borrow_mut() {
                                    ctrl.toast_message = Some(format!(
                                        "Selected MCP tool '{n}'. Review JSON args and click Run MCP Tool."
                                    ));
                                }
                            })),
                        )),
                    )
                    .into()
            }
            "files" => {
                let s_pick = Rc::clone(&s_body);
                let file_rows: Vec<Rc<TableRow3>> = files
                    .into_iter()
                    .map(|(path, bytes)| Rc::new(TableRow3 {
                        key: path.clone(),
                        col1: path,
                        col2: format!("{bytes} B"),
                        col3: "Note".into(),
                    }))
                    .collect();
                grid()
                    .row_definitions("Auto,*")
                    .child(muted_header("Workspace Files (click to inspect)").grid_row(0))
                    .child(
                        border().grid_row(1).child(build_table3_treedatagrid(
                            ("Path", "Size", "Kind"),
                            (
                                GridLength::new(1.9, GridUnitType::Star),
                                GridLength::from_pixels(54.0),
                                GridLength::from_pixels(64.0),
                            ),
                            file_rows,
                            Some(Rc::new(move |path| {
                                s_pick.agent_file_path.set(path.clone());
                                let content = s_pick
                                    .controller
                                    .borrow()
                                    .agent_virtual_files
                                    .get(&path)
                                    .cloned()
                                    .unwrap_or_default();
                                s_pick.agent_file_content.set(content);
                            })),
                        )),
                    )
                    .into()
            }
            "efficiency" => {
                let rows: Vec<Rc<TableRow3>> = eff_rows
                    .into_iter()
                    .map(|(cat, metric, val)| Rc::new(TableRow3 {
                        key: metric.clone(),
                        col1: cat,
                        col2: metric,
                        col3: val,
                    }))
                    .collect();
                grid()
                    .row_definitions("Auto,*")
                    .child(muted_header("Agent Session Telemetry & Efficiency").grid_row(0))
                    .child(
                        border().grid_row(1).child(build_table3_treedatagrid(
                            ("Scope", "Metric", "Value"),
                            (
                                GridLength::from_pixels(68.0),
                                GridLength::from_pixels(118.0),
                                GridLength::new(1.4, GridUnitType::Star),
                            ),
                            rows,
                            None,
                        )),
                    )
                    .into()
            }
            "local" | "host" => {
                border()
                    .background(Some(brush_bg_card()))
                    .border_brush(Some(brush_border()))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                    .padding(Thickness::uniform(8.0))
                    .vertical_alignment(VerticalAlignment::Top)
                    .child(
                        stack_panel()
                            .spacing(4.0)
                            .child(muted_header("Local Stdio JSON-RPC Agent Host"))
                            .child(
                                text_block()
                                    .text(format!("Status: {ext_status}"))
                                    .font_size(10.5)
                                    .text_wrapping(TextWrapping::Wrap)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    )
                    .into()
            }
            "context" => {
                let s_att = Rc::clone(&s_body);
                let s_clr = Rc::clone(&s_body);
                let mut col = stack_panel().spacing(6.0).child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(5.0)
                        .child(accent_btn("Attach Selection", move || {
                            if let Ok(mut ctrl) = s_att.controller.try_borrow_mut() {
                                ctrl.attach_selection_to_agent();
                            }
                            s_att.refresh();
                        }))
                        .child(chrome_btn("Clear All", move || {
                            if let Ok(mut ctrl) = s_clr.controller.try_borrow_mut() {
                                ctrl.clear_agent_references();
                            }
                            s_clr.refresh();
                        })),
                );
                if ref_chips.is_empty() {
                    col = col.child(
                        border()
                            .background(Some(brush_bg_card()))
                            .border_brush(Some(brush_border()))
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                            .padding(Thickness::uniform(10.0))
                            .child(
                                text_block()
                                    .text("No drawing entities attached yet. Select entities in the viewport and click Attach Selection to pin live @Ref handles into your prompt context.")
                                    .font_size(10.5)
                                    .text_wrapping(TextWrapping::Wrap)
                                    .foreground(Some(brush_text_muted())),
                            ),
                    );
                } else {
                    for (oid, label, stale) in ref_chips {
                        let s_rm = Rc::clone(&s_body);
                        col = col.child(
                            border()
                                .background(Some(brush_bg_card()))
                                .border_brush(Some(brush_border()))
                                .border_thickness(Thickness::uniform(1.0))
                                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                                .padding(Thickness::new(8.0, 5.0, 6.0, 5.0))
                                .child(
                                    grid()
                                        .column_definitions("*,Auto")
                                        .child(
                                            text_block()
                                                .grid_column(0)
                                                .text(label)
                                                .font_size(10.5)
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .foreground(Some(if stale {
                                                    brush_text_muted()
                                                } else {
                                                    brush_text_accent()
                                                })),
                                        )
                                        .child(
                                            chrome_btn("×", move || {
                                                if let Ok(mut ctrl) = s_rm.controller.try_borrow_mut() {
                                                    ctrl.remove_agent_reference(&oid);
                                                }
                                                s_rm.refresh();
                                            })
                                            .grid_column(1),
                                        ),
                                ),
                        );
                    }
                }
                scroll_viewer().child(col).into()
            }
            "settings" => {
                let s_back = Rc::clone(&s_body);
                let mut col = stack_panel()
                    .spacing(6.0)
                    .margin(Thickness::new(0.0, 0.0, 4.0, 4.0))
                    .child(
                        grid()
                            .column_definitions("*,Auto")
                            .child(
                                border()
                                    .grid_column(0)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .child(muted_header("Agent Permissions & Safety")),
                            )
                            .child(
                                chrome_btn("← Chat", move || {
                                    if let Ok(mut c) = s_back.controller.try_borrow_mut() {
                                        c.active_agent_subtab = "conversation".to_string();
                                    }
                                    s_back.refresh();
                                })
                                .grid_column(1),
                            ),
                    );
                for (label, desc, mode) in [
                    (
                        "Read Only (Safe Inspection)",
                        "Allows inspection, stats, graph & health audits without modifying geometry.",
                        AgentPermissionMode::ReadOnly,
                    ),
                    (
                        "Workspace Write (Approve Edits)",
                        "Stages edits as reversible Visual Diff Previews for explicit user approval.",
                        AgentPermissionMode::WorkspaceWrite,
                    ),
                    (
                        "Full Access (Autonomous)",
                        "Executes CAD tool mutations directly with full Undo stack protection.",
                        AgentPermissionMode::FullAccess,
                    ),
                ] {
                    let s = Rc::clone(&s_body);
                    let is_on = perm_mode == mode;
                    col = col.child(
                        button()
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .horizontal_content_alignment(HorizontalAlignment::Stretch)
                            .vertical_content_alignment(VerticalAlignment::Center)
                            .min_height(0.0)
                            .padding(Thickness::new(10.0, 8.0, 10.0, 8.0))
                            .class(if is_on { "cad-accent-btn" } else { "cad-chrome-btn" })
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                            .on_click(move |_| {
                                if let Ok(mut ctrl) = s.controller.try_borrow_mut() {
                                    ctrl.set_agent_permission_mode(mode);
                                }
                                s.refresh();
                            })
                            .child(
                                stack_panel()
                                    .spacing(2.0)
                                    .horizontal_alignment(HorizontalAlignment::Stretch)
                                    .child(
                                        text_block()
                                            .text(label)
                                            .font_size(11.0)
                                            .text_wrapping(TextWrapping::Wrap)
                                            .foreground(Some(brush_text_bright())),
                                    )
                                    .child(
                                        text_block()
                                            .text(desc)
                                            .font_size(10.0)
                                            .text_wrapping(TextWrapping::Wrap)
                                            .foreground(Some(if is_on {
                                                brush_text_bright()
                                            } else {
                                                brush_text_muted()
                                            })),
                                    ),
                            ),
                    );
                }
                scroll_viewer().child(col).into()
            }
            _ => {
                let mut col = stack_panel()
                    .spacing(8.0)
                    .margin(Thickness::new(0.0, 0.0, 4.0, 4.0));

                // Attached @Ref pills strip (when present)
                if !ref_chips.is_empty() {
                    let mut chip_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
                    for (oid, label, stale) in ref_chips {
                        let s_rm = Rc::clone(&s_body);
                        chip_row = chip_row.child(chrome_btn(
                            &format!("{label}{} ×", if stale { " !" } else { "" }),
                            move || {
                                if let Ok(mut ctrl) = s_rm.controller.try_borrow_mut() {
                                    ctrl.remove_agent_reference(&oid);
                                }
                                s_rm.refresh();
                            },
                        ));
                    }
                    col = col.child(chip_row);
                }

                // Inline Pending Edit Preview Card
                if let Some(ep_label) = active_ep {
                    let s_ap = Rc::clone(&s_body);
                    let s_dc = Rc::clone(&s_body);
                    col = col.child(
                        border()
                            .background(Some(theme::brush_rgb(theme::COLOR_INFO_BG)))
                            .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                            .padding(Thickness::uniform(8.0))
                            .child(
                                stack_panel()
                                    .spacing(5.0)
                                    .child(
                                        text_block()
                                            .text(format!("Staged Edit Preview · {ep_label}"))
                                            .font_size(11.0)
                                            .foreground(Some(brush_text_bright())),
                                    )
                                    .child(
                                        stack_panel()
                                            .orientation(Orientation::Horizontal)
                                            .spacing(5.0)
                                            .child(accent_btn("Apply Diff", move || {
                                                if let Ok(mut ctrl) = s_ap.controller.try_borrow_mut() {
                                                    ctrl.apply_active_edit_preview();
                                                }
                                                s_ap.refresh();
                                            }))
                                            .child(chrome_btn("Discard", move || {
                                                if let Ok(mut ctrl) = s_dc.controller.try_borrow_mut() {
                                                    ctrl.discard_active_edit_preview();
                                                }
                                                s_dc.refresh();
                                            })),
                                    ),
                            ),
                    );
                }

                // Pending Tool Approval Cards
                for (aid, tool_name) in approvals {
                    let s_ok = Rc::clone(&s_body);
                    let s_no = Rc::clone(&s_body);
                    let a1 = aid.clone();
                    let a2 = aid.clone();
                    col = col.child(
                        border()
                            .background(Some(brush_bg_card()))
                            .border_brush(Some(theme::brush_rgb(theme::COLOR_VIEW_NOTICE_BORDER)))
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                            .padding(Thickness::uniform(8.0))
                            .child(
                                stack_panel()
                                    .spacing(5.0)
                                    .child(
                                        text_block()
                                            .text(format!("Approval Required · {tool_name}"))
                                            .font_size(11.0)
                                            .foreground(Some(brush_text_accent())),
                                    )
                                    .child(
                                        stack_panel()
                                            .orientation(Orientation::Horizontal)
                                            .spacing(5.0)
                                            .child(accent_btn("Approve", move || {
                                                if let Ok(mut ctrl) = s_ok.controller.try_borrow_mut() {
                                                    ctrl.approve_agent_request(&a1, true);
                                                }
                                                s_ok.refresh();
                                            }))
                                            .child(chrome_btn("Deny", move || {
                                                if let Ok(mut ctrl) = s_no.controller.try_borrow_mut() {
                                                    ctrl.approve_agent_request(&a2, false);
                                                }
                                                s_no.refresh();
                                            })),
                                    ),
                            ),
                    );
                }

                if transcript.is_empty() {
                    // Rich Fluent WinUI 3 Welcome Hero & Structured CAD Action Cards
                    let (doc_title, ent_cnt, lay_cnt, sel_cnt) = doc_stats;
                    let hero = border()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .background(Some(theme::brush_linear_v(0x262F3D, 0x202630)))
                        .border_brush(Some(theme::brush_rgb(theme::COLOR_AGENT_EDGE)))
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                        .padding(Thickness::new(10.0, 10.0, 10.0, 10.0))
                        .child(
                            stack_panel()
                                .spacing(8.0)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .child(
                                    grid()
                                        .column_definitions("Auto,*")
                                        .horizontal_alignment(HorizontalAlignment::Stretch)
                                        .child(
                                            border()
                                                .grid_column(0)
                                                .width(30.0)
                                                .height(30.0)
                                                .margin(Thickness::new(0.0, 0.0, 9.0, 0.0))
                                                .background(Some(theme::brush_rgb(0x1E2F42)))
                                                .border_brush(Some(theme::brush_rgb(
                                                    theme::COLOR_AGENT_EDGE,
                                                )))
                                                .border_thickness(Thickness::uniform(1.0))
                                                .corner_radius(CornerRadius::uniform(
                                                    theme::RADIUS_MD,
                                                ))
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .child(agent_icon(
                                                    "agent",
                                                    17.0,
                                                    theme::COLOR_AGENT_ACCENT,
                                                )),
                                        )
                                        .child(
                                            stack_panel()
                                                .grid_column(1)
                                                .spacing(2.0)
                                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .child(
                                                    text_block()
                                                        .text("Shadow CAD Assistant")
                                                        .font_size(12.5)
                                                        .text_wrapping(TextWrapping::Wrap)
                                                        .foreground(Some(brush_text_bright())),
                                                )
                                                .child(
                                                    text_block()
                                                        .text("22 MCP CAD tools · Non-destructive diff previews")
                                                        .font_size(10.0)
                                                        .text_wrapping(TextWrapping::Wrap)
                                                        .foreground(Some(brush_text_muted())),
                                                ),
                                        ),
                                )
                                .child(
                                    wrap_panel()
                                        .item_spacing(5.0)
                                        .line_spacing(4.0)
                                        .child(
                                            border()
                                                .height(20.0)
                                                .background(Some(theme::brush_rgb(0x1B232E)))
                                                .border_brush(Some(theme::brush_rgb(0x334155)))
                                                .border_thickness(Thickness::uniform(1.0))
                                                .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                                                .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                                                .child(
                                                    text_block()
                                                        .text(doc_title)
                                                        .font_size(10.0)
                                                        .vertical_alignment(VerticalAlignment::Center)
                                                        .foreground(Some(brush_text_accent())),
                                                ),
                                        )
                                        .child(
                                            border()
                                                .height(20.0)
                                                .background(Some(theme::brush_rgb(0x1B232E)))
                                                .border_brush(Some(theme::brush_rgb(0x334155)))
                                                .border_thickness(Thickness::uniform(1.0))
                                                .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                                                .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                                                .child(
                                                    text_block()
                                                        .text(format!(
                                                            "{ent_cnt} ents · {lay_cnt} layers · {sel_cnt} sel"
                                                        ))
                                                        .font_size(10.0)
                                                        .vertical_alignment(VerticalAlignment::Center)
                                                        .foreground(Some(brush_text_primary())),
                                                ),
                                        ),
                                ),
                        );
                    col = col.child(hero);

                    let s1 = Rc::clone(&s_body);
                    let s2 = Rc::clone(&s_body);
                    let s3 = Rc::clone(&s_body);
                    let s4 = Rc::clone(&s_body);
                    col = col
                        .child(muted_header("Suggested CAD Actions"))
                        .child(agent_action_card(
                            cad_icon("diagnostics", 14.0),
                            "Drawing Summary & Stats",
                            "Inspect entity counts, bounding extents, layers, and blocks.",
                            move || {
                                if let Ok(mut ctrl) = s1.controller.try_borrow_mut() {
                                    ctrl.send_agent_prompt("Summarize drawing stats");
                                }
                                s1.refresh();
                            },
                        ))
                        .child(agent_action_card(
                            cad_icon("mod-validate", 14.0),
                            "Health & Purge Audit",
                            "Detect tiny gaps, zero-length geometry, orphans, and unused layers.",
                            move || {
                                if let Ok(mut ctrl) = s2.controller.try_borrow_mut() {
                                    ctrl.send_agent_prompt("Check drawing health & orphans");
                                }
                                s2.refresh();
                            },
                        ))
                        .child(agent_action_card(
                            cad_icon("layers", 14.0),
                            "Layer & Block Inventory",
                            "Review active layer standards, visibility flags, and block definitions.",
                            move || {
                                if let Ok(mut ctrl) = s3.controller.try_borrow_mut() {
                                    ctrl.send_agent_prompt("List layers and blocks");
                                }
                                s3.refresh();
                            },
                        ))
                        .child(agent_action_card(
                            agent_icon("file", 14.0, theme::COLOR_ACCENT),
                            "Generate Markdown Audit Report",
                            "Build a structured CAD review report in the Agent Files workspace.",
                            move || {
                                let md = s4.controller.borrow().generate_drawing_audit_markdown();
                                let path = "reports/drawing-audit.md".to_string();
                                s4.agent_file_path.set(path.clone());
                                s4.agent_file_content.set(md.clone());
                                if let Ok(mut ctrl) = s4.controller.try_borrow_mut() {
                                    ctrl.write_agent_file(&path, md);
                                    ctrl.active_agent_subtab = "files".to_string();
                                }
                                s4.refresh();
                            },
                        ));
                } else {
                    for (kind, tool_name, text) in transcript {
                        let (bubble_bg, accent_bar, role_label, badge_fg) = match kind.as_str() {
                            "user" => (
                                theme::brush_rgb(0x1F3A54),
                                theme::brush_rgb(theme::COLOR_ACCENT),
                                "YOU".to_string(),
                                brush_text_accent(),
                            ),
                            "tool_call" => (
                                theme::brush_rgb(0x212936),
                                theme::brush_rgb(0x5B9BD5),
                                format!("TOOL CALL · {tool_name}"),
                                theme::brush_rgb(0x7CC4FA),
                            ),
                            "tool_result" => (
                                theme::brush_rgb(0x192826),
                                theme::brush_rgb(theme::COLOR_STATUS_LOCAL),
                                if tool_name.is_empty() {
                                    "MCP RESULT".to_string()
                                } else {
                                    format!("MCP RESULT · {tool_name}")
                                },
                                theme::brush_rgb(theme::COLOR_STATUS_LOCAL),
                            ),
                            _ => (
                                brush_bg_card(),
                                theme::brush_rgb(0x64748B),
                                "SHADOW AGENT".to_string(),
                                brush_text_bright(),
                            ),
                        };
                        col = col.child(
                            border()
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .background(Some(bubble_bg))
                                .border_brush(Some(accent_bar))
                                .border_thickness(Thickness::new(3.0, 1.0, 1.0, 1.0))
                                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                                .padding(Thickness::new(9.0, 6.0, 9.0, 7.0))
                                .child(
                                    stack_panel()
                                        .spacing(3.0)
                                        .horizontal_alignment(HorizontalAlignment::Stretch)
                                        .child(
                                            text_block()
                                                .text(role_label)
                                                .font_size(9.5)
                                                .text_wrapping(TextWrapping::Wrap)
                                                .foreground(Some(badge_fg)),
                                        )
                                        .child(
                                            text_block()
                                                .text(text)
                                                .font_size(10.5)
                                                .text_wrapping(TextWrapping::Wrap)
                                                .foreground(Some(brush_text_primary())),
                                        ),
                                ),
                        );
                    }
                }
                scroll_viewer().child(col).into()
            }
        }
    }));

    grid()
        .row_definitions("Auto,Auto,*,Auto")
        .child(subtab_bar)
        .child(persistent_subtab_editors)
        .child(tab_body)
        .child(chat_composer)
        .into()
}

/// Independent Shadow Studio Agent Dock body hosted inside a native `FerroDock` `ToolDock`
/// with persistent header (`⚙` Settings + `+ New`) & focus-safe Fluent workspace.
pub fn build_independent_agent_dock(state: Rc<StudioAppState>) -> Element {
    let s_new = Rc::clone(&state);
    let s_set = Rc::clone(&state);

    let toolbar = border()
        .height(34.0)
        .background(Some(theme::brush_linear_v(0x283241, 0x202630)))
        .border_brush(Some(theme::brush_rgb(theme::COLOR_AGENT_EDGE)))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(10.0, 0.0, 8.0, 0.0))
        .child(
            grid()
                .column_definitions("Auto,*,Auto,Auto")
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(agent_icon("agent", 15.0, theme::COLOR_AGENT_ACCENT))
                        .child(
                            border()
                                .width(7.0)
                                .height(7.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .background(Some(theme::brush_rgb(theme::COLOR_STATUS_LOCAL)))
                                .corner_radius(CornerRadius::uniform(4.0)),
                        )
                        .child(
                            text_block()
                                .text("CAD Copilot · Local MCP")
                                .font_size(10.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_bright())),
                        )
                        .grid_column(0),
                )
                .child(
                    button()
                        .width(24.0)
                        .height(22.0)
                        .min_height(0.0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .padding(Thickness::uniform(0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(
                            Rc::new("Agent Permissions & Settings".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            if let Ok(mut ctrl) = s_set.controller.try_borrow_mut() {
                                ctrl.active_agent_subtab = if ctrl.active_agent_subtab == "settings"
                                {
                                    "conversation".to_string()
                                } else {
                                    "settings".to_string()
                                };
                            }
                            s_set.refresh();
                        })
                        .child(agent_icon("settings", 12.5, theme::COLOR_TEXT_PRIMARY))
                        .grid_column(2),
                )
                .child(
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(
                            Rc::new("Start New Agent Conversation Thread".to_string())
                                as BoxedValue,
                        ))
                        .on_click(move |_| {
                            if let Ok(mut ctrl) = s_new.controller.try_borrow_mut() {
                                ctrl.reset_agent_conversation();
                                ctrl.active_agent_subtab = "conversation".to_string();
                            }
                            s_new.refresh();
                        })
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .child(agent_icon("plus", 12.0, theme::COLOR_AGENT_TEXT))
                                .child(
                                    text_block()
                                        .text("New")
                                        .font_size(10.5)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .foreground(Some(brush_text_bright())),
                                ),
                        )
                        .grid_column(3),
                ),
        );

    border()
        .background(Some(brush_bg_agent()))
        .child(
            grid()
                .row_definitions("Auto,*")
                .child(toolbar.grid_row(0))
                .child(
                    border()
                        .grid_row(1)
                        .padding(Thickness::uniform(8.0))
                        .child(build_agents_tab_enhanced(state)),
                ),
        )
        .into()
}
