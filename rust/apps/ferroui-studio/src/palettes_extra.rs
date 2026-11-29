//! Additional Shadow CAD Studio palettes & sub-panels:
//! - Reference Dependency Graph (`References`)
//! - Edit Previews & Visual Diff (`EditPreviews`)
//! - Workflow Recorder & Replay (`Workflows`)
//! - Render Diagnostics (`Diagnostics`)
//! - Enhanced 4-tab Discipline Modules (`Modules`)
//! - Enhanced Branches / Merge / Retained Snapshots / UI Profiles (`Workspaces`)
//! - Enhanced 5-tab AI Agents & MCP (`Agents`)

use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::state::{
    brush_accent, brush_bg_card, brush_text_accent, brush_text_muted, brush_text_primary,
    StudioAppState, StudioModal,
};
use ferroui_base::layout::Orientation;
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf_shadow_agents::AgentPermissionMode;
use std::rc::Rc;

pub fn build_references_tab(state: Rc<StudioAppState>) -> Element {
    let (active_op, out_json) = {
        let ctrl = state.controller.borrow();
        let txt = if ctrl.last_reference_graph_output.is_null() {
            "Select an entity (or enter a root ID) and click Explore or Impact.".to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_reference_graph_output).unwrap_or_default()
        };
        (ctrl.active_ref_operation.clone(), txt)
    };

    let mut op_row = wrap_panel();
    for (op, label) in [
        ("explore", "Explore"),
        ("impact", "Impact"),
        ("cycles", "Cycles"),
        ("path", "Path"),
    ] {
        let s = Rc::clone(&state);
        let is_on = active_op == op;
        op_row = op_row.child(
            button()
                .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    let root = s.ref_root_input.get();
                    s.controller.borrow_mut().run_reference_graph_query(op, &root);
                    s.refresh();
                })
                .child(text_block().text(label).font_size(10.5)),
        );
    }

    stack_panel()
        .spacing(6.0)
        .child(muted_header("Object Reference Dependency Graph"))
        .child(text_box().text(state.ref_root_input.two_way()))
        .child(op_row)
        .child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    text_block()
                        .text(out_json)
                        .font_size(10.0)
                        .foreground(Some(brush_text_primary())),
                ),
        )
        .into()
}

pub fn build_edit_previews_tab(state: Rc<StudioAppState>) -> Element {
    let preview_info = {
        let ctrl = state.controller.borrow();
        ctrl.active_edit_preview.as_ref().map(|p| {
            (
                p.label.clone(),
                p.added_ids.len(),
                p.changed_ids.len(),
                p.removed_ids.len(),
                serde_json::to_string_pretty(&p.summary_json).unwrap_or_default(),
            )
        })
    };

    let s_stage = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    let s_disc = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(muted_header("Staged Edit Previews & Diff Overlay"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Stage Move (+10,+10)", move || {
                    s_stage.controller.borrow_mut().create_move_edit_preview(10.0, 10.0);
                    s_stage.refresh();
                })),
        );

    if let Some((label, add, chg, rem, summary)) = preview_info {
        col = col
            .child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(8.0))
                    .child(
                        stack_panel()
                            .spacing(4.0)
                            .child(
                                text_block()
                                    .text(label)
                                    .font_size(11.5)
                                    .foreground(Some(brush_text_accent())),
                            )
                            .child(
                                text_block()
                                    .text(format!("+{add} added · ~{chg} changed (amber) · -{rem} removed"))
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_muted())),
                            )
                            .child(
                                stack_panel()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(4.0)
                                    .child(accent_btn("Apply as One Edit", move || {
                                        s_apply.controller.borrow_mut().apply_active_edit_preview();
                                        s_apply.refresh();
                                    }))
                                    .child(chrome_btn("Discard", move || {
                                        s_disc.controller.borrow_mut().discard_active_edit_preview();
                                        s_disc.refresh();
                                    })),
                            ),
                    ),
            )
            .child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(6.0))
                    .child(
                        text_block()
                            .text(summary)
                            .font_size(10.0)
                            .foreground(Some(brush_text_primary())),
                    ),
            );
    } else {
        col = col.child(
            text_block()
                .text("No active edit preview. Select entities and click 'Stage Move (+10,+10)' (or right-click viewport) to inspect a visual diff overlay before committing.")
                .font_size(11.0)
                .foreground(Some(brush_text_muted())),
        );
    }
    col.into()
}

pub fn build_workflows_tab(state: Rc<StudioAppState>) -> Element {
    let status_txt = {
        let ctrl = state.controller.borrow();
        if ctrl.last_workflow_status.is_null() {
            "Workflow recorder idle. Click Start to record deterministic CAD steps.".to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_workflow_status).unwrap_or_default()
        }
    };

    let s_start = Rc::clone(&state);
    let s_stop = Rc::clone(&state);
    let s_exp = Rc::clone(&state);
    let s_rt = Rc::clone(&state);

    stack_panel()
        .spacing(6.0)
        .child(muted_header("Workflow Recorder & Regression Replay"))
        .child(text_box().text(state.workflow_name_input.two_way()))
        .child(
            wrap_panel()
                .child(accent_btn("Start", move || {
                    let name = s_start.workflow_name_input.get();
                    s_start.controller.borrow_mut().workflow_start_recording(&name);
                    s_start.refresh();
                }))
                .child(chrome_btn("Stop", move || {
                    s_stop.controller.borrow_mut().workflow_stop_recording();
                    s_stop.refresh();
                }))
                .child(chrome_btn("Export JSON", move || {
                    let _ = s_exp.controller.borrow_mut().workflow_export_json();
                    s_exp.refresh();
                }))
                .child(chrome_btn("Round-Trip", move || {
                    s_rt.controller.borrow_mut().workflow_roundtrip_check();
                    s_rt.refresh();
                })),
        )
        .child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    text_block()
                        .text(status_txt)
                        .font_size(10.0)
                        .foreground(Some(brush_text_primary())),
                ),
        )
        .into()
}

pub fn build_diagnostics_tab(state: Rc<StudioAppState>) -> Element {
    let lines = {
        let mut ctrl = state.controller.borrow_mut();
        if ctrl.last_diagnostics_report.is_empty() {
            ctrl.refresh_diagnostics_report()
        } else {
            ctrl.last_diagnostics_report.clone()
        }
    };

    let s_ref = Rc::clone(&state);
    let s_shx = Rc::clone(&state);
    let mut col = stack_panel()
        .spacing(6.0)
        .child(muted_header("Render Diagnostics & Telemetry"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Refresh Telemetry", move || {
                    s_ref.controller.borrow_mut().refresh_diagnostics_report();
                    s_ref.refresh();
                }))
                .child(chrome_btn("Load SHX Font…", move || {
                    s_shx.modal.set(StudioModal::OpenFile);
                })),
        );

    for line in lines {
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .child(
                    text_block()
                        .text(line)
                        .font_size(10.5)
                        .foreground(Some(brush_text_primary())),
                ),
        );
    }
    col.into()
}

pub fn build_modules_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let (modules, active_mod, subtab, output) = {
        let ctrl = state.controller.borrow();
        let out = if ctrl.last_module_output.is_null() {
            "Select a discipline and sub-view below to inspect Schedules, Validation, or Connectivity.".to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_module_output).unwrap_or_default()
        };
        (
            ctrl.module_rows(),
            ctrl.active_module_id.clone(),
            ctrl.active_module_subtab.clone(),
            out,
        )
    };

    let mut col = stack_panel()
        .spacing(6.0)
        .child(muted_header("Discipline Modules (P&ID · Electrical · Piping)"));

    // Discipline selector pills
    let mut disc_row = wrap_panel();
    for m in &modules {
        let s = Rc::clone(&state);
        let id = m.id.clone();
        let is_on = active_mod == m.id;
        disc_row = disc_row.child(
            button()
                .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    let mut ctrl = s.controller.borrow_mut();
                    ctrl.active_module_id = id.clone();
                    ctrl.run_module_analysis(&id);
                    drop(ctrl);
                    s.refresh();
                })
                .child(text_block().text(m.name.clone()).font_size(10.5)),
        );
    }
    col = col.child(disc_row);

    // 4 Structured Sub-tabs: Schedules, Validation, Connectivity, Symbols
    let mut sub_row = wrap_panel();
    for (key, label) in [
        ("schedules", "Schedules"),
        ("validation", "Validation"),
        ("connectivity", "Connectivity"),
        ("symbols", "Symbols"),
    ] {
        let s = Rc::clone(&state);
        let is_on = subtab == key;
        sub_row = sub_row.child(
            button()
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    let mut ctrl = s.controller.borrow_mut();
                    ctrl.active_module_subtab = key.to_string();
                    let mid = ctrl.active_module_id.clone();
                    if key == "symbols" {
                        ctrl.open_palette(netdxf_shadow_studio_ui::PaletteId::Symbols);
                    } else {
                        ctrl.run_module_analysis(&mid);
                    }
                    drop(ctrl);
                    s.refresh();
                })
                .child(text_block().text(label).font_size(10.0)),
        );
    }
    col = col.child(sub_row);

    // Export CSV action
    let s_csv = Rc::clone(&state);
    let active_mod_c = active_mod.clone();
    col = col.child(
        stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .child(chrome_btn("Export Schedule CSV", move || {
                let res = s_csv
                    .controller
                    .borrow_mut()
                    .export_schedule_csv(&active_mod_c, std::path::Path::new("schedule.csv"));
                if let Err(e) = res {
                    s_csv.controller.borrow_mut().log_error(e);
                }
                s_csv.refresh();
            })),
    );

    col = col.child(
        border()
            .background(Some(brush_bg_card()))
            .padding(Thickness::uniform(6.0))
            .child(
                text_block()
                    .text(output)
                    .font_size(10.0)
                    .foreground(Some(brush_text_primary())),
            ),
    );
    col.into()
}

pub fn build_workspaces_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let (branches, profiles, active_ws, ro_rev) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.snapshot_branch_names(),
            ctrl.workspace_profiles.clone(),
            ctrl.active_workspace_name.clone(),
            ctrl.readonly_snapshot_rev,
        )
    };

    let s_fork = Rc::clone(&state);
    let s_ret = Rc::clone(&state);
    let s_save_ws = Rc::clone(&state);
    let s_tr = Rc::clone(&state);
    let s_exit_ro = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(muted_header("Immutable Branches & Snapshots"));

    if let Some(rev) = ro_rev {
        col = col.child(accent_btn(&format!("Exit Read-Only r{rev}"), move || {
            s_exit_ro.controller.borrow_mut().exit_readonly_snapshot();
            s_exit_ro.refresh();
        }));
    }

    col = col
        .child(text_box().text(state.new_snapshot_name.two_way()))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(accent_btn("Fork Branch", move || {
                    let name = s_fork.new_snapshot_name.get();
                    s_fork.controller.borrow_mut().fork_workspace_branch(&name);
                    s_fork.refresh();
                }))
                .child(chrome_btn("Retain Snapshot", move || {
                    let name = s_ret.new_snapshot_name.get();
                    s_ret.controller.borrow_mut().retain_snapshot_branch(&name);
                    s_ret.refresh();
                })),
        );

    for (name, rev, _count) in branches {
        let s_sw = Rc::clone(&state);
        let s_ro = Rc::clone(&state);
        let s_mg = Rc::clone(&state);
        let s_del = Rc::clone(&state);
        let n1 = name.clone();
        let n2 = name.clone();
        let n3 = name.clone();
        let n4 = name.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(5.0))
                .child(
                    stack_panel()
                        .spacing(3.0)
                        .child(
                            text_block()
                                .text(format!("{name} (r{rev})"))
                                .font_size(11.0)
                                .foreground(Some(brush_text_primary())),
                        )
                        .child(
                            wrap_panel()
                                .child(chrome_btn("Switch", move || {
                                    s_sw.controller.borrow_mut().switch_workspace_branch(&n1);
                                    s_sw.refresh();
                                }))
                                .child(chrome_btn("View R/O", move || {
                                    s_ro.controller.borrow_mut().view_retained_snapshot(&n2);
                                    s_ro.refresh();
                                }))
                                .child(chrome_btn("Merge", move || {
                                    let _ = s_mg.controller.borrow().preview_branch_merge(&n3);
                                    s_mg.controller.borrow_mut().apply_branch_merge(&n3);
                                    s_mg.refresh();
                                }))
                                .child(chrome_btn("Del", move || {
                                    s_del.controller.borrow_mut().delete_snapshot_branch(&n4);
                                    s_del.refresh();
                                })),
                        ),
                ),
        );
    }

    col = col
        .child(muted_header("UI Workspace Layouts"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(160.0).text(state.new_workspace_name.two_way()))
                .child(chrome_btn("Save", move || {
                    let name = s_save_ws.new_workspace_name.get();
                    s_save_ws.controller.borrow_mut().save_workspace_profile(name);
                    s_save_ws.persist_preferences();
                    s_save_ws.refresh();
                }))
                .child(chrome_btn("JSON…", move || {
                    let json = s_tr.controller.borrow().export_ui_workspaces_json();
                    s_tr.transfer_json_input.set(json);
                    s_tr.modal.set(StudioModal::WorkspaceTransfer);
                })),
        );

    for p in profiles {
        let s_ap = Rc::clone(&state);
        let pname = p.name.clone();
        let is_cur = pname == active_ws;
        col = col.child(
            button()
                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                .background(Some(if is_cur {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    s_ap.controller.borrow_mut().apply_workspace_profile(&pname);
                    s_ap.refresh();
                })
                .child(
                    text_block()
                        .text(if p.preset {
                            format!("★ {}", p.name)
                        } else {
                            p.name
                        })
                        .font_size(11.0),
                ),
        );
    }
    col.into()
}

pub fn build_agents_tab_enhanced(state: Rc<StudioAppState>) -> Element {
    let (subtab, transcript, approvals, ref_chips, mcp_tools, mcp_res, ext_status, perm_mode) = {
        let ctrl = state.controller.borrow();
        let tr: Vec<(String, String)> = ctrl
            .agent_session
            .transcript()
            .iter()
            .rev()
            .take(10)
            .rev()
            .map(|e| {
                let body = e
                    .content
                    .iter()
                    .map(|c| {
                        if let Some(ref tool) = c.name {
                            format!(
                                "[tool:{tool}] {} {}",
                                c.arguments.as_deref().unwrap_or(""),
                                c.text
                            )
                        } else {
                            c.text.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                (e.role.clone(), body)
            })
            .collect();
        let apps: Vec<(String, String)> = ctrl
            .agent_session
            .approvals
            .iter()
            .filter(|a| a.approved.is_none())
            .map(|a| (a.id.clone(), a.tool.clone()))
            .collect();
        (
            ctrl.active_agent_subtab.clone(),
            tr,
            apps,
            ctrl.agent_reference_chips(),
            ctrl.mcp_tool_catalog_list(),
            ctrl.last_mcp_result.clone(),
            ctrl.external_agent_status.clone(),
            ctrl.agent_session.options.permission_mode,
        )
    };

    let mut col = stack_panel()
        .spacing(6.0)
        .child(muted_header("Shadow AI Agents & MCP"));

    // 5 sub-tabs matching original Agent Workspace
    let mut tabs_row = wrap_panel();
    for (key, label) in [
        ("conversation", "Chat"),
        ("mcp", "MCP (22)"),
        ("local", "Local RPC"),
        ("context", "Context"),
        ("settings", "Settings"),
    ] {
        let s = Rc::clone(&state);
        let is_on = subtab == key;
        tabs_row = tabs_row.child(
            button()
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    s.controller.borrow_mut().active_agent_subtab = key.to_string();
                    s.refresh();
                })
                .child(text_block().text(label).font_size(10.0)),
        );
    }
    col = col.child(tabs_row);

    match subtab.as_str() {
        "mcp" => {
            let s_run = Rc::clone(&state);
            col = col
                .child(text_box().text(state.mcp_tool_name.two_way()))
                .child(text_box().text(state.mcp_args_input.two_way()))
                .child(accent_btn("Invoke MCP Tool", move || {
                    let tool = s_run.mcp_tool_name.get();
                    let args_s = s_run.mcp_args_input.get();
                    let res = s_run.controller.borrow_mut().run_mcp_tool(&tool, &args_s);
                    if let Err(e) = res {
                        s_run.controller.borrow_mut().log_error(e);
                    }
                    s_run.refresh();
                }));
            if !mcp_res.is_empty() {
                col = col.child(
                    border()
                        .background(Some(brush_bg_card()))
                        .padding(Thickness::uniform(6.0))
                        .child(
                            text_block()
                                .text(mcp_res)
                                .font_size(9.5)
                                .foreground(Some(brush_text_primary())),
                        ),
                );
            }
            col = col.child(muted_header("Clickable MCP Tool Catalog"));
            let mut cat_wrap = wrap_panel();
            for (name, _desc) in mcp_tools {
                let s_pick = Rc::clone(&state);
                let n = name.clone();
                cat_wrap = cat_wrap.child(chrome_btn(&name, move || {
                    s_pick.mcp_tool_name.set(n.clone());
                    let _ = s_pick.controller.borrow_mut().run_mcp_tool(&n, "{}");
                    s_pick.refresh();
                }));
            }
            col = col.child(cat_wrap);
        }
        "local" => {
            let s_conn = Rc::clone(&state);
            let s_disc = Rc::clone(&state);
            col = col
                .child(
                    text_block()
                        .text(format!("Host status: {ext_status}"))
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted())),
                )
                .child(text_box().text(state.external_host_path.two_way()))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .child(accent_btn("Spawn stdio RPC Host", move || {
                            let bin = s_conn.external_host_path.get();
                            let res = s_conn
                                .controller
                                .borrow_mut()
                                .connect_external_agent_host(&bin);
                            if let Err(e) = res {
                                s_conn.controller.borrow_mut().log_error(e);
                            }
                            s_conn.refresh();
                        }))
                        .child(chrome_btn("Disconnect", move || {
                            s_disc.controller.borrow_mut().disconnect_external_agent_host();
                            s_disc.refresh();
                        })),
                );
        }
        "context" => {
            let s_att = Rc::clone(&state);
            let s_clr = Rc::clone(&state);
            col = col
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .child(accent_btn("Attach Selected @Refs", move || {
                            s_att.controller.borrow_mut().attach_selection_to_agent();
                            s_att.refresh();
                        }))
                        .child(chrome_btn("Clear All", move || {
                            s_clr.controller.borrow_mut().clear_agent_references();
                            s_clr.refresh();
                        })),
                );
            if ref_chips.is_empty() {
                col = col.child(
                    text_block()
                        .text("No drawing object references attached yet. Select objects in the viewport and click Attach.")
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted())),
                );
            } else {
                for (oid, label, stale) in ref_chips {
                    let s_rm = Rc::clone(&state);
                    col = col.child(
                        border()
                            .background(Some(brush_bg_card()))
                            .padding(Thickness::uniform(5.0))
                            .child(
                                grid()
                                    .column_definitions("*,Auto")
                                    .child(
                                        text_block()
                                            .grid_column(0)
                                            .text(label)
                                            .font_size(10.5)
                                            .foreground(Some(if stale {
                                                brush_text_muted()
                                            } else {
                                                brush_text_accent()
                                            })),
                                    )
                                    .child(
                                        chrome_btn("×", move || {
                                            s_rm.controller.borrow_mut().remove_agent_reference(&oid);
                                            s_rm.refresh();
                                        })
                                        .grid_column(1),
                                    ),
                            ),
                    );
                }
            }
        }
        "settings" => {
            col = col.child(
                text_block()
                    .text(format!("Current permission mode: {perm_mode:?}"))
                    .font_size(11.0)
                    .foreground(Some(brush_text_primary())),
            );
            for (label, mode) in [
                ("Read Only (Safe Inspection)", AgentPermissionMode::ReadOnly),
                ("Workspace Write (Approve Edits)", AgentPermissionMode::WorkspaceWrite),
                ("Full Access (Autonomous)", AgentPermissionMode::FullAccess),
            ] {
                let s = Rc::clone(&state);
                let is_on = perm_mode == mode;
                col = col.child(
                    button()
                        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                        .background(Some(if is_on {
                            brush_accent()
                        } else {
                            brush_bg_card()
                        }))
                        .foreground(Some(brush_text_primary()))
                        .on_click(move |_| {
                            s.controller.borrow_mut().set_agent_permission_mode(mode);
                            s.refresh();
                        })
                        .child(text_block().text(label).font_size(10.5)),
                );
            }
        }
        _ => {
            // Conversation tab with starter chips, attached @ref chips, prompt box, approvals, transcript
            let mut starters = wrap_panel();
            for prompt in [
                "Summarize drawing stats",
                "Check drawing health & orphans",
                "List layers and blocks",
            ] {
                let s = Rc::clone(&state);
                starters = starters.child(chrome_btn(prompt, move || {
                    s.controller.borrow_mut().send_agent_prompt(prompt);
                    s.refresh();
                }));
            }
            let s_send = Rc::clone(&state);
            let s_att = Rc::clone(&state);
            col = col
                .child(starters)
                .child(text_box().text(state.agent_prompt_input.two_way()))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .child(accent_btn("Send Prompt", move || {
                            let p = s_send.agent_prompt_input.get();
                            if !p.trim().is_empty() {
                                s_send.controller.borrow_mut().send_agent_prompt(&p);
                                s_send.agent_prompt_input.set(String::new());
                                s_send.refresh();
                            }
                        }))
                        .child(chrome_btn(&format!("+ @Ref ({})", ref_chips.len()), move || {
                            s_att.controller.borrow_mut().attach_selection_to_agent();
                            s_att.refresh();
                        })),
                );

            for (aid, tool_name) in approvals {
                let s_ok = Rc::clone(&state);
                let s_no = Rc::clone(&state);
                let a1 = aid.clone();
                let a2 = aid.clone();
                col = col.child(
                    border()
                        .background(Some(brush_bg_card()))
                        .padding(Thickness::uniform(6.0))
                        .child(
                            stack_panel()
                                .spacing(4.0)
                                .child(
                                    text_block()
                                        .text(format!("Approval Required: {tool_name}"))
                                        .font_size(11.0)
                                        .foreground(Some(brush_text_accent())),
                                )
                                .child(
                                    stack_panel()
                                        .orientation(Orientation::Horizontal)
                                        .spacing(4.0)
                                        .child(accent_btn("Approve", move || {
                                            s_ok.controller.borrow_mut().approve_agent_request(&a1, true);
                                            s_ok.refresh();
                                        }))
                                        .child(chrome_btn("Deny", move || {
                                            s_no.controller.borrow_mut().approve_agent_request(&a2, false);
                                            s_no.refresh();
                                        })),
                                ),
                        ),
                );
            }

            for (role, text) in transcript {
                col = col.child(
                    border()
                        .background(Some(brush_bg_card()))
                        .padding(Thickness::uniform(5.0))
                        .child(
                            text_block()
                                .text(format!("[{role}] {text}"))
                                .font_size(10.5)
                                .foreground(Some(brush_text_primary())),
                        ),
                );
            }
        }
    }

    col.into()
}
