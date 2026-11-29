use crate::chrome::chrome_btn;
use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_panel, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, StudioAppState,
};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{ActiveTool, PaletteId};
use std::rc::Rc;

/// Builds the full Dockable Palette Sidebar hosting all 10 Shadow CAD Studio palettes.
pub fn build_palette_sidebar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .width(340.0)
        .background(Some(brush_bg_panel()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let active = s_dyn.controller.borrow().active_palette;

            let s_dock = Rc::clone(&s_dyn);
            let s_close = Rc::clone(&s_dyn);
            let header = border()
                .background(Some(brush_bg_chrome()))
                .border_brush(Some(brush_border()))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(8.0, 5.0, 6.0, 5.0))
                .child(
                    grid()
                        .column_definitions("*,Auto,Auto")
                        .child(
                            text_block()
                                .grid_column(0)
                                .text(active.title())
                                .font_size(12.0)
                                .foreground(Some(brush_text_accent()))
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .child(
                            chrome_btn("⇆", move || {
                                s_dock.controller.borrow_mut().toggle_palette_dock();
                                s_dock.refresh();
                            })
                            .grid_column(1),
                        )
                        .child(
                            chrome_btn("×", move || {
                                s_close.controller.borrow_mut().palette_open = false;
                                s_close.refresh();
                            })
                            .grid_column(2),
                        ),
                );

            let mut tabs_wrap = wrap_panel();
            for pid in PaletteId::ALL {
                let s_t = Rc::clone(&s_dyn);
                let is_sel = pid == active;
                tabs_wrap = tabs_wrap.child(
                    button()
                        .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
                        .background(Some(if is_sel {
                            brush_accent()
                        } else {
                            brush_bg_card()
                        }))
                        .foreground(Some(brush_text_primary()))
                        .on_click(move |_| {
                            s_t.controller.borrow_mut().active_palette = pid;
                            s_t.refresh();
                        })
                        .child(text_block().text(pid.short_label()).font_size(10.5)),
                );
            }

            let tab_strip = border()
                .background(Some(brush_bg_chrome()))
                .border_brush(Some(brush_border()))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::uniform(4.0))
                .child(tabs_wrap);

            let body = match active {
                PaletteId::Properties => build_properties_tab(Rc::clone(&s_dyn)),
                PaletteId::Layers => build_layers_tab(Rc::clone(&s_dyn)),
                PaletteId::Blocks => build_blocks_tab(Rc::clone(&s_dyn)),
                PaletteId::Symbols => build_symbols_tab(Rc::clone(&s_dyn)),
                PaletteId::Explorer => build_explorer_tab(Rc::clone(&s_dyn)),
                PaletteId::Graph => build_graph_tab(Rc::clone(&s_dyn)),
                PaletteId::Health => build_health_tab(Rc::clone(&s_dyn)),
                PaletteId::Modules => build_modules_tab(Rc::clone(&s_dyn)),
                PaletteId::Workspaces => build_workspaces_tab(Rc::clone(&s_dyn)),
                PaletteId::Agents => build_agents_tab(Rc::clone(&s_dyn)),
            };

            grid()
                .row_definitions("Auto,Auto,*")
                .child(header.grid_row(0))
                .child(tab_strip.grid_row(1))
                .child(
                    scroll_viewer()
                        .grid_row(2)
                        .padding(Thickness::uniform(8.0))
                        .child(body),
                )
                .into()
        }))
        .into()
}

fn build_properties_tab(state: Rc<StudioAppState>) -> Element {
    let (sel_count, rows) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.active_doc().studio.selection.len(),
            ctrl.selected_property_rows(),
        )
    };

    let mut col = stack_panel().spacing(6.0);
    if sel_count == 0 {
        col = col.child(
            text_block()
                .text("Click any entity in the viewport (or Object Explorer) to inspect and edit its properties.")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        );
        return col.into();
    }

    let header = rows
        .first()
        .map(|r| format!("{} ({}) — {} selected", r.object_type, r.object_id, sel_count))
        .unwrap_or_else(|| format!("{sel_count} selected"));
    col = col.child(
        text_block()
            .text(header)
            .font_size(12.0)
            .foreground(Some(brush_text_accent())),
    );

    // Quick property editor bar
    let s_apply = Rc::clone(&state);
    let s_del = Rc::clone(&state);
    col = col.child(
        border()
            .background(Some(brush_bg_card()))
            .padding(Thickness::uniform(6.0))
            .child(
                stack_panel()
                    .spacing(4.0)
                    .child(text_block().text("Edit Property:").font_size(10.5).foreground(Some(brush_text_muted())))
                    .child(text_box().text(state.prop_edit_name.two_way()))
                    .child(text_box().text(state.prop_edit_value.two_way()))
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(4.0)
                            .child(chrome_btn("Apply Edit", move || {
                                let k = s_apply.prop_edit_name.get();
                                let v = s_apply.prop_edit_value.get();
                                s_apply.controller.borrow_mut().apply_selected_property(&k, &v);
                                s_apply.refresh();
                            }))
                            .child(chrome_btn("Erase Selected", move || {
                                s_del.controller.borrow_mut().delete_selection();
                                s_del.refresh();
                            })),
                    ),
            ),
    );

    for r in rows {
        let s_pick = Rc::clone(&state);
        let prop_name = r.property.clone();
        let prop_val = r.value.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .child(
                    grid()
                        .column_definitions("110,*,Auto")
                        .child(
                            text_block()
                                .grid_column(0)
                                .text(r.property)
                                .font_size(11.0)
                                .foreground(Some(brush_text_muted())),
                        )
                        .child(
                            text_block()
                                .grid_column(1)
                                .text(r.value)
                                .font_size(11.0)
                                .foreground(Some(brush_text_primary())),
                        )
                        .child(
                            chrome_btn("✎", move || {
                                s_pick.prop_edit_name.set(prop_name.clone());
                                s_pick.prop_edit_value.set(prop_val.clone());
                            })
                            .grid_column(2),
                        ),
                ),
        );
    }
    col.into()
}

fn build_layers_tab(state: Rc<StudioAppState>) -> Element {
    let filter = state.layer_filter.get();
    let (rows, states) = {
        let ctrl = state.controller.borrow();
        let st: Vec<String> = ctrl
            .active_doc()
            .captured_layer_states
            .keys()
            .cloned()
            .collect();
        (ctrl.layer_rows(&filter), st)
    };

    let s_add = Rc::clone(&state);
    let s_iso = Rc::clone(&state);
    let s_uniso = Rc::clone(&state);
    let s_cap = Rc::clone(&state);
    let s_flt = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(190.0).text(state.new_layer_name.two_way()))
                .child(chrome_btn("+ Layer", move || {
                    let name = s_add.new_layer_name.get();
                    s_add.controller.borrow_mut().create_layer(&name, 7);
                    s_add.refresh();
                })),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(190.0).text(state.layer_filter.two_way()))
                .child(chrome_btn("Filter", move || s_flt.refresh())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Isolate", move || {
                    s_iso.controller.borrow_mut().isolate_selected_layers();
                    s_iso.refresh();
                }))
                .child(chrome_btn("Unisolate", move || {
                    s_uniso.controller.borrow_mut().unisolate_layers();
                    s_uniso.refresh();
                }))
                .child(chrome_btn("Save State", move || {
                    let n = s_cap.controller.borrow().active_doc().captured_layer_states.len() + 1;
                    s_cap
                        .controller
                        .borrow_mut()
                        .capture_layer_state(&format!("State{n}"));
                    s_cap.refresh();
                })),
        );

    for l in rows {
        let name_cur = l.name.clone();
        let name_vis = l.name.clone();
        let name_frz = l.name.clone();
        let name_lck = l.name.clone();
        let s_c = Rc::clone(&state);
        let s_v = Rc::clone(&state);
        let s_f = Rc::clone(&state);
        let s_l = Rc::clone(&state);
        let badge = if l.is_current { "★" } else { " " };
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .child(
                    stack_panel()
                        .spacing(3.0)
                        .child(
                            text_block()
                                .text(format!("{badge} {}  ({} entities)", l.name, l.entity_count))
                                .font_size(11.5)
                                .foreground(Some(if l.is_current {
                                    brush_text_accent()
                                } else {
                                    brush_text_primary()
                                })),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(3.0)
                                .child(chrome_btn("Current", move || {
                                    s_c.controller.borrow_mut().set_current_layer(&name_cur);
                                    s_c.refresh();
                                }))
                                .child(chrome_btn(if l.visible { "On" } else { "Off" }, move || {
                                    s_v.controller
                                        .borrow_mut()
                                        .toggle_layer_flag(&name_vis, "IsVisible");
                                    s_v.refresh();
                                }))
                                .child(chrome_btn(if l.frozen { "Frozen" } else { "Thaw" }, move || {
                                    s_f.controller
                                        .borrow_mut()
                                        .toggle_layer_flag(&name_frz, "IsFrozen");
                                    s_f.refresh();
                                }))
                                .child(chrome_btn(if l.locked { "Locked" } else { "Open" }, move || {
                                    s_l.controller
                                        .borrow_mut()
                                        .toggle_layer_flag(&name_lck, "IsLocked");
                                    s_l.refresh();
                                })),
                        ),
                ),
        );
    }

    if !states.is_empty() {
        col = col.child(
            text_block()
                .text("Saved Layer States:")
                .font_size(11.0)
                .foreground(Some(brush_text_accent())),
        );
        for st_name in states {
            let s_r = Rc::clone(&state);
            let n = st_name.clone();
            col = col.child(chrome_btn(&format!("Restore '{st_name}'"), move || {
                s_r.controller.borrow_mut().restore_layer_state(&n);
                s_r.refresh();
            }));
        }
    }
    col.into()
}

fn build_blocks_tab(state: Rc<StudioAppState>) -> Element {
    let (blocks, active_block) = {
        let ctrl = state.controller.borrow();
        (ctrl.block_rows(), ctrl.active_doc().studio.active_block.clone())
    };
    let s_create = Rc::clone(&state);
    let s_bsave = Rc::clone(&state);
    let s_bclose = Rc::clone(&state);
    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.new_block_name.two_way()))
                .child(chrome_btn("+ Block", move || {
                    let n = s_create.new_block_name.get();
                    s_create.controller.borrow_mut().create_block_from_selection(&n);
                    s_create.refresh();
                })),
        );

    if let Some(ref b) = active_block {
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    stack_panel()
                        .spacing(4.0)
                        .child(
                            text_block()
                                .text(format!("Editing Block: {b}"))
                                .font_size(11.5)
                                .foreground(Some(brush_text_accent())),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .child(chrome_btn("BSAVE", move || {
                                    s_bsave.controller.borrow_mut().dispatch_catalog_target("BSAVE", "");
                                    s_bsave.refresh();
                                }))
                                .child(chrome_btn("BCLOSE", move || {
                                    s_bclose.controller.borrow_mut().dispatch_catalog_target("BCLOSE", "");
                                    s_bclose.refresh();
                                })),
                        ),
                ),
        );
    }

    if blocks.is_empty() {
        col = col.child(
            text_block()
                .text("No named blocks in drawing. Select entities and click '+ Block' or open the 'blocks' sample.")
                .font_size(11.0)
                .foreground(Some(brush_text_muted())),
        );
    }

    for blk in blocks {
        let s_ins = Rc::clone(&state);
        let s_ed = Rc::clone(&state);
        let b1 = blk.name.clone();
        let b2 = blk.name.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    stack_panel()
                        .spacing(4.0)
                        .child(
                            text_block()
                                .text(format!(
                                    "{} ({} ents, {} inserts)",
                                    blk.name, blk.entity_count, blk.insert_count
                                ))
                                .font_size(11.5)
                                .foreground(Some(brush_text_primary())),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .child(chrome_btn("Insert...", move || {
                                    let mut ctrl = s_ins.controller.borrow_mut();
                                    ctrl.pending_block_name = Some(b1.clone());
                                    ctrl.set_tool(ActiveTool::InsertBlock);
                                    drop(ctrl);
                                    s_ins.refresh();
                                }))
                                .child(chrome_btn("BEDIT", move || {
                                    s_ed.controller
                                        .borrow_mut()
                                        .dispatch_catalog_target("BEDIT", &b2);
                                    s_ed.refresh();
                                })),
                        ),
                ),
        );
    }
    col.into()
}

fn build_symbols_tab(state: Rc<StudioAppState>) -> Element {
    let filter = state.symbol_filter.get();
    let symbols = state.controller.borrow().symbol_catalog_rows(&filter);
    let s_flt = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(200.0).text(state.symbol_filter.two_way()))
                .child(chrome_btn("Filter", move || s_flt.refresh())),
        )
        .child(
            text_block()
                .text(format!(
                    "{} discipline symbols (click Place, then click canvas):",
                    symbols.len()
                ))
                .font_size(10.5)
                .foreground(Some(brush_text_muted())),
        );

    for sym in symbols.into_iter().take(40) {
        let s_p = Rc::clone(&state);
        let id = sym.id.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .child(
                    grid()
                        .column_definitions("*,Auto")
                        .child(
                            stack_panel()
                                .grid_column(0)
                                .child(
                                    text_block()
                                        .text(sym.name)
                                        .font_size(11.5)
                                        .foreground(Some(brush_text_primary())),
                                )
                                .child(
                                    text_block()
                                        .text(format!(
                                            "{} · {} ({} ports)",
                                            sym.discipline, sym.category, sym.port_count
                                        ))
                                        .font_size(10.0)
                                        .foreground(Some(brush_text_muted())),
                                ),
                        )
                        .child(
                            chrome_btn("Place", move || {
                                let mut ctrl = s_p.controller.borrow_mut();
                                ctrl.pending_symbol_id = Some(id.clone());
                                ctrl.set_tool(ActiveTool::InsertSymbol);
                                drop(ctrl);
                                s_p.refresh();
                            })
                            .grid_column(1),
                        ),
                ),
        );
    }
    col.into()
}

fn build_explorer_tab(state: Rc<StudioAppState>) -> Element {
    let filter = state.explorer_filter.get();
    let rows = state.controller.borrow().explorer_rows(&filter, 80);
    let s_flt = Rc::clone(&state);
    let mut col = stack_panel()
        .spacing(5.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(200.0).text(state.explorer_filter.two_way()))
                .child(chrome_btn("Filter", move || s_flt.refresh())),
        )
        .child(
            text_block()
                .text(format!("Showing {} entities:", rows.len()))
                .font_size(10.5)
                .foreground(Some(brush_text_muted())),
        );

    for r in rows {
        let s_sel = Rc::clone(&state);
        let oid = r.id.clone();
        col = col.child(
            button()
                .background(Some(if r.selected {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .on_click(move |_| {
                    s_sel.controller.borrow_mut().select_and_zoom_object(&oid);
                    s_sel.refresh();
                })
                .child(
                    text_block()
                        .text(format!("{} [{}] · {}", r.type_name, r.layer, r.summary))
                        .font_size(11.0),
                ),
        );
    }
    col.into()
}

fn build_graph_tab(state: Rc<StudioAppState>) -> Element {
    let (overlay, graph_json) = {
        let ctrl = state.controller.borrow();
        let pretty = if ctrl.last_graph_output.is_null() {
            "Click 'Analyze Graph' to inspect topology, reference neighborhood, and orphans."
                .to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_graph_output).unwrap_or_default()
        };
        (ctrl.aids.graph_overlay, pretty)
    };

    let s_ref = Rc::clone(&state);
    let s_ov = Rc::clone(&state);

    stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Analyze Graph", move || {
                    s_ref.controller.borrow_mut().refresh_graph_summary();
                    s_ref.refresh();
                }))
                .child(chrome_btn(
                    if overlay { "Overlay: ON" } else { "Overlay: OFF" },
                    move || {
                        let mut ctrl = s_ov.controller.borrow_mut();
                        ctrl.aids.graph_overlay = !ctrl.aids.graph_overlay;
                        drop(ctrl);
                        s_ov.refresh();
                    },
                )),
        )
        .child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    text_block()
                        .text(graph_json)
                        .font_size(10.5)
                        .foreground(Some(brush_text_primary())),
                ),
        )
        .into()
}

fn build_health_tab(state: Rc<StudioAppState>) -> Element {
    let diags = state.controller.borrow().last_health_diagnostics.clone();
    let s_run = Rc::clone(&state);
    let s_purge = Rc::clone(&state);

    let mut col = stack_panel().spacing(6.0).child(
        stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .child(chrome_btn("Run Health Audit", move || {
                s_run.controller.borrow_mut().run_health_audit();
                s_run.refresh();
            }))
            .child(chrome_btn("Purge Unused", move || {
                let n = s_purge.controller.borrow_mut().purge_unused();
                s_purge
                    .controller
                    .borrow_mut()
                    .log_info(format!("Purged {n} unused objects."));
                s_purge.refresh();
            })),
    );

    if diags.is_empty() {
        col = col.child(
            text_block()
                .text("No diagnostics reported. Click 'Run Health Audit' to scan for duplicates, tiny gaps, and integrity issues.")
                .font_size(11.0)
                .foreground(Some(brush_text_muted())),
        );
    } else {
        for d in diags {
            col = col.child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(6.0))
                    .child(
                        text_block()
                            .text(d)
                            .font_size(11.0)
                            .foreground(Some(brush_text_primary())),
                    ),
            );
        }
    }
    col.into()
}

fn build_modules_tab(state: Rc<StudioAppState>) -> Element {
    let (modules, output) = {
        let ctrl = state.controller.borrow();
        let pretty = if ctrl.last_module_output.is_null() {
            "Select a discipline module and click Analyze to run schedules & connectivity."
                .to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_module_output).unwrap_or_default()
        };
        (ctrl.module_rows(), pretty)
    };

    let mut col = stack_panel().spacing(6.0);
    for m in modules {
        let s_tog = Rc::clone(&state);
        let s_run = Rc::clone(&state);
        let id1 = m.id.clone();
        let id2 = m.id.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    stack_panel()
                        .spacing(4.0)
                        .child(
                            text_block()
                                .text(format!(
                                    "{} [{}]",
                                    m.name,
                                    if m.enabled { "ENABLED" } else { "DISABLED" }
                                ))
                                .font_size(11.5)
                                .foreground(Some(brush_text_accent())),
                        )
                        .child(
                            text_block()
                                .text(m.description)
                                .font_size(10.0)
                                .foreground(Some(brush_text_muted())),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .child(chrome_btn(
                                    if m.enabled { "Disable" } else { "Enable" },
                                    move || {
                                        s_tog.controller.borrow_mut().toggle_module(&id1);
                                        s_tog.refresh();
                                    },
                                ))
                                .child(chrome_btn("Analyze & Schedule", move || {
                                    s_run.controller.borrow_mut().run_module_analysis(&id2);
                                    s_run.refresh();
                                })),
                        ),
                ),
        );
    }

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

fn build_workspaces_tab(state: Rc<StudioAppState>) -> Element {
    let (branches, profiles, active_ws) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.snapshot_branch_names(),
            ctrl.workspace_profiles.clone(),
            ctrl.active_workspace_name.clone(),
        )
    };
    let s_snap = Rc::clone(&state);
    let s_ws_save = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            text_block()
                .text("Immutable Drawing Snapshots")
                .font_size(11.5)
                .foreground(Some(brush_text_accent())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.new_snapshot_name.two_way()))
                .child(chrome_btn("Retain", move || {
                    let n = s_snap.new_snapshot_name.get();
                    s_snap.controller.borrow_mut().retain_snapshot_branch(&n);
                    s_snap.refresh();
                })),
        );

    for (name, rev, ents) in branches {
        let s_res = Rc::clone(&state);
        let s_del = Rc::clone(&state);
        let n1 = name.clone();
        let n2 = name.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(5.0))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .child(
                            text_block()
                                .text(format!("{name} (r{rev}, {ents} ents)"))
                                .font_size(11.0)
                                .foreground(Some(brush_text_primary())),
                        )
                        .child(chrome_btn("Restore", move || {
                            s_res.controller.borrow_mut().restore_snapshot_branch(&n1);
                            s_res.refresh();
                        }))
                        .child(chrome_btn("×", move || {
                            s_del.controller.borrow_mut().delete_snapshot_branch(&n2);
                            s_del.refresh();
                        })),
                ),
        );
    }

    col = col
        .child(
            text_block()
                .text("UI Workspace Profiles")
                .font_size(11.5)
                .foreground(Some(brush_text_accent())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.new_workspace_name.two_way()))
                .child(chrome_btn("Save UI", move || {
                    let n = s_ws_save.new_workspace_name.get();
                    s_ws_save.controller.borrow_mut().save_workspace_profile(n);
                    s_ws_save.refresh();
                })),
        );

    for p in profiles {
        let s_ap = Rc::clone(&state);
        let pname = p.name.clone();
        let is_cur = pname == active_ws;
        col = col.child(
            button()
                .background(Some(if is_cur {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                .on_click(move |_| {
                    s_ap.controller.borrow_mut().apply_workspace_profile(&pname);
                    s_ap.refresh();
                })
                .child(text_block().text(p.name).font_size(11.0)),
        );
    }
    col.into()
}

fn build_agents_tab(state: Rc<StudioAppState>) -> Element {
    let (messages, approvals, receipts_count, last_mcp, ext_status) = {
        let ctrl = state.controller.borrow();
        let msgs: Vec<(String, String)> = ctrl
            .agent_session
            .messages
            .iter()
            .rev()
            .take(12)
            .rev()
            .map(|m| {
                let text = m
                    .content
                    .iter()
                    .map(|c| {
                        if !c.text.is_empty() {
                            c.text.clone()
                        } else if let Some(ref name) = c.name {
                            format!("[tool_use: {name}]")
                        } else {
                            c.kind.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                (m.role.clone(), text)
            })
            .collect();
        let apps: Vec<(String, String, Option<bool>)> = ctrl
            .agent_session
            .approvals
            .iter()
            .map(|a| (a.id.clone(), a.tool.clone(), a.approved))
            .collect();
        (
            msgs,
            apps,
            ctrl.agent_session.receipts.len(),
            ctrl.last_mcp_result.clone(),
            ctrl.external_agent_status.clone(),
        )
    };

    let s_send = Rc::clone(&state);
    let s_mcp = Rc::clone(&state);
    let s_conn = Rc::clone(&state);
    let s_disc = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            text_block()
                .text(format!("Shadow AI Agent · {receipts_count} tool receipts"))
                .font_size(11.5)
                .foreground(Some(brush_text_accent())),
        )
        .child(
            stack_panel()
                .spacing(4.0)
                .child(text_box().text(state.agent_prompt_input.two_way()))
                .child(chrome_btn("Send Prompt (or /tool <name> <json>)", move || {
                    let p = s_send.agent_prompt_input.get();
                    s_send.controller.borrow_mut().send_agent_prompt(&p);
                    s_send.agent_prompt_input.set(String::new());
                    s_send.refresh();
                })),
        );

    // Approvals queue
    for (aid, tool, status) in approvals {
        if status.is_none() {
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
                                    .text(format!("Approval Required: {tool}"))
                                    .font_size(11.0)
                                    .foreground(Some(brush_text_accent())),
                            )
                            .child(
                                stack_panel()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(4.0)
                                    .child(chrome_btn("Approve", move || {
                                        s_ok.controller
                                            .borrow_mut()
                                            .approve_agent_request(&a1, true);
                                        s_ok.refresh();
                                    }))
                                    .child(chrome_btn("Deny", move || {
                                        s_no.controller
                                            .borrow_mut()
                                            .approve_agent_request(&a2, false);
                                        s_no.refresh();
                                    })),
                            ),
                    ),
            );
        }
    }

    // Transcript preview
    if !messages.is_empty() {
        let mut tbox = stack_panel().spacing(3.0);
        for (role, text) in messages {
            let short: String = text.chars().take(180).collect();
            tbox = tbox.child(
                border()
                    .background(Some(brush_bg_card()))
                    .padding(Thickness::uniform(5.0))
                    .child(
                        text_block()
                            .text(format!("[{role}] {short}"))
                            .font_size(10.5)
                            .foreground(Some(brush_text_primary())),
                    ),
            );
        }
        col = col.child(tbox);
    }

    // Direct MCP Tool Runner
    col = col
        .child(
            text_block()
                .text("Direct MCP Tool Runner (22 standard tools)")
                .font_size(11.5)
                .foreground(Some(brush_text_accent())),
        )
        .child(text_box().text(state.mcp_tool_name.two_way()))
        .child(text_box().text(state.mcp_args_input.two_way()))
        .child(chrome_btn("Invoke MCP Tool", move || {
            let tool = s_mcp.mcp_tool_name.get();
            let args = s_mcp.mcp_args_input.get();
            if let Err(e) = s_mcp.controller.borrow_mut().run_mcp_tool(&tool, &args) {
                s_mcp.controller.borrow_mut().log_error(e);
            }
            s_mcp.refresh();
        }));

    if !last_mcp.is_empty() {
        let snippet: String = last_mcp.chars().take(600).collect();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    text_block()
                        .text(snippet)
                        .font_size(10.0)
                        .foreground(Some(brush_text_primary())),
                ),
        );
    }

    // External stdio JSON-RPC host connection
    col = col
        .child(
            text_block()
                .text(format!("External Host: {ext_status}"))
                .font_size(10.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.external_host_path.two_way()))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Connect RPC Host", move || {
                    let exe = s_conn.external_host_path.get();
                    if let Err(e) = s_conn
                        .controller
                        .borrow_mut()
                        .connect_external_agent_host(&exe)
                    {
                        s_conn.controller.borrow_mut().log_error(e);
                    }
                    s_conn.refresh();
                }))
                .child(chrome_btn("Disconnect", move || {
                    s_disc
                        .controller
                        .borrow_mut()
                        .disconnect_external_agent_host();
                    s_disc.refresh();
                })),
        );

    col.into()
}
