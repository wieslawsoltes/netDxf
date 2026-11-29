use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::palettes_extra::{
    build_agents_tab_enhanced, build_diagnostics_tab, build_edit_previews_tab,
    build_modules_tab_enhanced, build_references_tab, build_workflows_tab,
    build_workspaces_tab_enhanced,
};
use crate::state::{
    brush_accent, brush_accent_line, brush_bg_card, brush_bg_dock_tabs, brush_bg_dock_title,
    brush_bg_panel, brush_border, brush_border_dock, brush_border_subtle, brush_text_accent,
    brush_text_bright, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{CornerRadius, Thickness};
use ferroui_cad_controls::icons::{cad_icon, dock_icon};
use ferroui_cad_controls::schematic::{
    CadSchematicCanvas, SchematicEdge, SchematicModel, SchematicNode,
};
use ferroui_cad_controls::theme;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{ActiveTool, PaletteId};
use std::collections::BTreeMap;
use std::rc::Rc;

fn palette_icon_name(pid: PaletteId) -> &'static str {
    match pid {
        PaletteId::Properties => "properties",
        PaletteId::Layers => "layers",
        PaletteId::Blocks => "blocks",
        PaletteId::Symbols => "INSERT",
        PaletteId::Explorer => "explorer",
        PaletteId::Graph => "graph",
        PaletteId::References => "workspaces",
        PaletteId::Health => "diagnostics",
        PaletteId::Modules => "BLOCK",
        PaletteId::Workspaces => "workspaces",
        PaletteId::EditPreviews => "edit-previews",
        PaletteId::Workflows => "workflows",
        PaletteId::Diagnostics => "diagnostics",
        PaletteId::Agents => "agent",
    }
}

fn aci_preview_hex(aci: i16) -> u32 {
    match aci.abs() {
        1 => 0xFF3B30,
        2 => 0xFFCC00,
        3 => 0x34C759,
        4 => 0x32ADE6,
        5 => 0x0A84FF,
        6 => 0xBF5AF2,
        7 => 0xF1F5FA,
        8 => 0x8E8E93,
        9 => 0xC7C7CC,
        _ => 0x94CCEB,
    }
}

/// Shadow Studio `28px` Auto-Hide Vertical Edge Rail (`palette-docking.css:54-62`).
pub fn build_auto_hide_rail(state: Rc<StudioAppState>, is_left: bool) -> Element {
    let s = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s.rev.get();
        let active = if is_left {
            s.controller.borrow().secondary_palette
        } else {
            s.controller.borrow().active_palette
        };
        let mut col = stack_panel()
            .orientation(Orientation::Vertical)
            .spacing(4.0)
            .margin(Thickness::new(2.0, 6.0, 2.0, 6.0))
            .horizontal_alignment(HorizontalAlignment::Center);

        for pid in [
            PaletteId::Properties,
            PaletteId::Layers,
            PaletteId::Blocks,
            PaletteId::Explorer,
            PaletteId::Graph,
            PaletteId::References,
            PaletteId::Health,
            PaletteId::Modules,
        ] {
            let s_p = Rc::clone(&s);
            let is_cur = pid == active;
            col = col.child(
                button()
                    .width(24.0)
                    .height(28.0)
                    .padding(Thickness::new(3.0, 4.0, 3.0, 4.0))
                    .background(Some(theme::brush_rgb(if is_cur {
                        theme::COLOR_RAIL_ACTIVE
                    } else {
                        theme::COLOR_RAIL_BTN
                    })))
                    .border_brush(Some(theme::brush_rgb(if is_cur {
                        theme::COLOR_ACCENT
                    } else {
                        0x4C5663
                    })))
                    .border_thickness(Thickness::new(if is_left { 2.0 } else { 1.0 }, 1.0, if is_left { 1.0 } else { 2.0 }, 1.0))
                    .tool_tip_tip(Some(
                        Rc::new(format!("Restore {} Palette", pid.title())) as ferroui_base::BoxedValue,
                    ))
                    .on_click(move |_| {
                        {
                            let mut ctrl = s_p.controller.borrow_mut();
                            ctrl.palette_open = true;
                            if is_left {
                                ctrl.secondary_palette = pid;
                            } else {
                                ctrl.active_palette = pid;
                            }
                        }
                        if is_left {
                            s_p.left_auto_hide.set(false);
                        } else {
                            s_p.right_auto_hide.set(false);
                        }
                        s_p.refresh();
                    })
                    .child(cad_icon(palette_icon_name(pid), 14.0)),
            );
        }

        border()
            .width(28.0)
            .background(Some(theme::brush_rgb(theme::COLOR_RAIL_BG)))
            .border_brush(Some(brush_border_subtle()))
            .border_thickness(Thickness::new(
                if is_left { 0.0 } else { 1.0 },
                0.0,
                if is_left { 1.0 } else { 0.0 },
                0.0,
            ))
            .child(col)
            .into()
    })
}

/// Builds an authentic Shadow Studio Dockable Palette Window (`#2B3037`, `27px` `#3C434D` titlebar
/// with move grip, icon, dock/pin/close buttons, scrollable body, and bottom `.pd-tabs` strip
/// `#20242A` with `2px #62BBF5` active bottom bar).
pub fn build_palette_sidebar(state: Rc<StudioAppState>, is_secondary: bool) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let active = {
            let ctrl = s_dyn.controller.borrow();
            if is_secondary {
                ctrl.secondary_palette
            } else {
                ctrl.active_palette
            }
        };

        let s_dock = Rc::clone(&s_dyn);
        let s_pin = Rc::clone(&s_dyn);
        let s_close = Rc::clone(&s_dyn);
        let title_icon_btn = |name: &'static str, tip: &'static str, cb: Box<dyn Fn()>| {
            button()
                .width(22.0)
                .height(21.0)
                .padding(Thickness::new(3.0, 2.0, 3.0, 2.0))
                .background(Some(theme::brush_argb(0, 0)))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                .tool_tip_tip(Some(Rc::new(tip.to_string()) as ferroui_base::BoxedValue))
                .on_click(move |_| cb())
                .child(dock_icon(name, 13.0, theme::COLOR_TEXT_PRIMARY))
        };

        let header = border()
            .height(27.0)
            .background(Some(brush_bg_dock_title()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(6.0, 0.0, 4.0, 0.0))
            .child(
                grid()
                    .column_definitions("Auto,Auto,*,Auto,Auto,Auto")
                    .child(
                        border()
                            .vertical_alignment(VerticalAlignment::Center)
                            .margin(Thickness::new(0.0, 0.0, 5.0, 0.0))
                            .child(dock_icon("move", 13.0, theme::COLOR_TEXT_MUTED))
                            .grid_column(0),
                    )
                    .child(
                        border()
                            .vertical_alignment(VerticalAlignment::Center)
                            .margin(Thickness::new(0.0, 0.0, 6.0, 0.0))
                            .child(cad_icon(palette_icon_name(active), 14.0))
                            .grid_column(1),
                    )
                    .child(
                        text_block()
                            .grid_column(2)
                            .text(active.title())
                            .font_size(11.0)
                            .foreground(Some(brush_text_bright()))
                            .vertical_alignment(VerticalAlignment::Center),
                    )
                    .child(
                        title_icon_btn(
                            "dock",
                            "Switch Dock Side (Right / Left / Dual)",
                            Box::new(move || {
                                s_dock.controller.borrow_mut().toggle_palette_dock();
                                s_dock.refresh();
                            }),
                        )
                        .grid_column(3),
                    )
                    .child(
                        title_icon_btn(
                            "pin",
                            "Auto-Hide to Edge Rail",
                            Box::new(move || {
                                if is_secondary {
                                    s_pin.left_auto_hide.set(true);
                                } else {
                                    s_pin.right_auto_hide.set(true);
                                }
                            }),
                        )
                        .grid_column(4),
                    )
                    .child(
                        title_icon_btn(
                            "close",
                            "Close Palette Dock",
                            Box::new(move || {
                                s_close.controller.borrow_mut().palette_open = false;
                                s_close.refresh();
                            }),
                        )
                        .grid_column(5),
                    ),
            );

        // Authentic bottom `.pd-tabs` strip (`#20242A`, `2px #62BBF5` bottom accent bar)
        let mut tabs_wrap = wrap_panel();
        for pid in PaletteId::ALL {
            if pid == PaletteId::Agents {
                continue; // Agents has its own dedicated Shadow Agent Dock!
            }
            let s_t = Rc::clone(&s_dyn);
            let is_sel = pid == active;
            tabs_wrap = tabs_wrap.child(
                border()
                    .background(Some(theme::brush_rgb(if is_sel {
                        theme::COLOR_DOCK_TAB_ACTIVE
                    } else {
                        theme::COLOR_DOCK_TAB_STRIP
                    })))
                    .border_brush(Some(if is_sel {
                        theme::brush_rgb(theme::COLOR_DOCK_TAB_ACCENT)
                    } else {
                        brush_border()
                    }))
                    .border_thickness(Thickness::new(0.0, 0.0, 1.0, if is_sel { 2.0 } else { 0.0 }))
                    .child(
                        button()
                            .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
                            .background(Some(theme::brush_argb(0, 0)))
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                            .tool_tip_tip(Some(
                                Rc::new(pid.title().to_string()) as ferroui_base::BoxedValue,
                            ))
                            .on_click(move |_| {
                                let mut ctrl = s_t.controller.borrow_mut();
                                if is_secondary {
                                    ctrl.secondary_palette = pid;
                                } else {
                                    ctrl.active_palette = pid;
                                }
                                drop(ctrl);
                                s_t.refresh();
                            })
                            .child(
                                stack_panel()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(3.0)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .child(cad_icon(palette_icon_name(pid), 11.0))
                                    .child(
                                        text_block()
                                            .text(pid.short_label())
                                            .font_size(10.0)
                                            .foreground(Some(if is_sel {
                                                brush_text_bright()
                                            } else {
                                                brush_text_muted()
                                            })),
                                    ),
                            ),
                    ),
            );
        }

        let bottom_tabs = border()
            .background(Some(brush_bg_dock_tabs()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
            .child(tabs_wrap);

        let body = match active {
            PaletteId::Properties => build_properties_tab(Rc::clone(&s_dyn)),
            PaletteId::Layers => build_layers_tab(Rc::clone(&s_dyn)),
            PaletteId::Blocks => build_blocks_tab(Rc::clone(&s_dyn)),
            PaletteId::Symbols => build_symbols_tab(Rc::clone(&s_dyn)),
            PaletteId::Explorer => build_explorer_tab(Rc::clone(&s_dyn)),
            PaletteId::Graph => build_graph_tab(Rc::clone(&s_dyn)),
            PaletteId::References => build_references_tab(Rc::clone(&s_dyn)),
            PaletteId::Health => build_health_tab(Rc::clone(&s_dyn)),
            PaletteId::Modules => build_modules_tab_enhanced(Rc::clone(&s_dyn)),
            PaletteId::Workspaces => build_workspaces_tab_enhanced(Rc::clone(&s_dyn)),
            PaletteId::EditPreviews => build_edit_previews_tab(Rc::clone(&s_dyn)),
            PaletteId::Workflows => build_workflows_tab(Rc::clone(&s_dyn)),
            PaletteId::Diagnostics => build_diagnostics_tab(Rc::clone(&s_dyn)),
            PaletteId::Agents => build_agents_tab_enhanced(Rc::clone(&s_dyn)),
        };

        border()
            .background(Some(brush_bg_panel()))
            .border_brush(Some(brush_border_dock()))
            .border_thickness(Thickness::uniform(1.0))
            .child(
                grid()
                    .row_definitions("Auto,*,Auto")
                    .child(header.grid_row(0))
                    .child(
                        scroll_viewer()
                            .grid_row(1)
                            .padding(Thickness::uniform(8.0))
                            .child(body),
                    )
                    .child(bottom_tabs.grid_row(2)),
            )
            .into()
    })
}

fn build_properties_tab(state: Rc<StudioAppState>) -> Element {
    let (sel_count, rows, summary) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.active_doc().studio.selection.len(),
            ctrl.selected_property_rows(),
            ctrl.drawing_summary_rows(),
        )
    };

    let mut col = stack_panel().spacing(6.0);
    if sel_count == 0 {
        let mut sum_rows = stack_panel().spacing(2.0);
        for (k, v) in summary {
            sum_rows = sum_rows.child(
                border()
                    .background(Some(brush_bg_card()))
                    .border_brush(Some(brush_border()))
                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
                    .child(
                        grid()
                            .column_definitions("96,*")
                            .child(
                                text_block()
                                    .grid_column(0)
                                    .margin(Thickness::new(0.0, 0.0, 8.0, 0.0))
                                    .text(k)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_muted())),
                            )
                            .child(
                                text_block()
                                    .grid_column(1)
                                    .text(v)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    ),
            );
        }
        col = col
            .child(
                text_block()
                    .text("0 selected objects")
                    .font_size(10.5)
                    .foreground(Some(brush_text_muted())),
            )
            .child(
                expander()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .header("Drawing")
                    .is_expanded(true)
                    .content(sum_rows),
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

    let s_apply = Rc::clone(&state);
    let s_qsel = Rc::clone(&state);
    let s_mlay = Rc::clone(&state);
    let s_del = Rc::clone(&state);
    col = col.child(
        border()
            .background(Some(brush_bg_card()))
            .padding(Thickness::uniform(6.0))
            .child(
                stack_panel()
                    .spacing(4.0)
                    .child(
                        text_block()
                            .text("Edit Selected Property:")
                            .font_size(10.5)
                            .foreground(Some(brush_text_muted())),
                    )
                    .child(text_box().text(state.prop_edit_name.two_way()))
                    .child(text_box().text(state.prop_edit_value.two_way()))
                    .child(
                        wrap_panel()
                            .child(accent_btn("Apply Edit", move || {
                                let k = s_apply.prop_edit_name.get();
                                let v = s_apply.prop_edit_value.get();
                                s_apply.controller.borrow_mut().apply_selected_property(&k, &v);
                                s_apply.refresh();
                            }))
                            .child(chrome_btn("QSelect Similar", move || {
                                s_qsel.controller.borrow_mut().quick_select_similar();
                                s_qsel.refresh();
                            }))
                            .child(chrome_btn("Match Layer", move || {
                                s_mlay.controller.borrow_mut().assign_current_layer_to_selection();
                                s_mlay.refresh();
                            }))
                            .child(chrome_btn("Erase", move || {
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
                        .column_definitions("108,*,Auto")
                        .child(
                            text_block()
                                .grid_column(0)
                                .text(r.property)
                                .font_size(10.5)
                                .foreground(Some(brush_text_muted())),
                        )
                        .child(
                            text_block()
                                .grid_column(1)
                                .text(r.value)
                                .font_size(10.5)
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
    let s_las = Rc::clone(&state);
    let s_flt = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.new_layer_name.two_way()))
                .child(accent_btn("+ Layer", move || {
                    let name = s_add.new_layer_name.get();
                    s_add.controller.borrow_mut().create_layer(&name, 7);
                    s_add.refresh();
                })),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.layer_filter.two_way()))
                .child(chrome_btn("Filter", move || s_flt.refresh())),
        )
        .child(
            wrap_panel()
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
                    s_cap.controller.borrow_mut().capture_layer_state(&format!("State{n}"));
                    s_cap.refresh();
                }))
                .child(chrome_btn("LAS Transfer…", move || {
                    let las = s_las.controller.borrow().export_layer_state_las("State1");
                    s_las.las_payload_input.set(las);
                    s_las.modal.set(StudioModal::LayerStateTransfer);
                })),
        );

    for row in rows {
        let s_cur = Rc::clone(&state);
        let s_vis = Rc::clone(&state);
        let s_frz = Rc::clone(&state);
        let s_lck = Rc::clone(&state);
        let s_col = Rc::clone(&state);
        let n1 = row.name.clone();
        let n2 = row.name.clone();
        let n3 = row.name.clone();
        let n4 = row.name.clone();
        let n5 = row.name.clone();
        let next_aci = match row.color_index {
            1 => 2,
            2 => 3,
            3 => 4,
            4 => 5,
            5 => 6,
            6 => 7,
            _ => 1,
        };
        let aci_hex = aci_preview_hex(row.color_index);
        let swatch = button()
            .width(24.0)
            .height(20.0)
            .padding(Thickness::new(0.0, 0.0, 0.0, 0.0))
            .background(Some(theme::brush_rgb(aci_hex)))
            .border_brush(Some(brush_border_subtle()))
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
            .tool_tip_tip(Some(
                Rc::new(format!("Cycle ACI Color (current ACI {})", row.color_index))
                    as ferroui_base::BoxedValue,
            ))
            .on_click(move |_| {
                s_col.controller.borrow_mut().set_layer_color(&n5, next_aci);
                s_col.refresh();
            });

        let cb_on = check_box()
            .content("On")
            .is_checked(Some(row.visible))
            .font_size(10.0)
            .on_click(move |_| {
                s_vis.controller.borrow_mut().toggle_layer_flag(&n2, "IsVisible");
                s_vis.refresh();
            });
        let cb_frz = check_box()
            .content("Freeze")
            .is_checked(Some(row.frozen))
            .font_size(10.0)
            .on_click(move |_| {
                s_frz.controller.borrow_mut().toggle_layer_flag(&n3, "IsFrozen");
                s_frz.refresh();
            });
        let cb_lck = check_box()
            .content("Lock")
            .is_checked(Some(row.locked))
            .font_size(10.0)
            .on_click(move |_| {
                s_lck.controller.borrow_mut().toggle_layer_flag(&n4, "IsLocked");
                s_lck.refresh();
            });

        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .border_brush(Some(if row.is_current {
                    brush_accent_line()
                } else {
                    brush_border()
                }))
                .border_thickness(Thickness::new(
                    if row.is_current { 3.0 } else { 1.0 },
                    1.0,
                    1.0,
                    1.0,
                ))
                .padding(Thickness::new(6.0, 5.0, 6.0, 5.0))
                .child(
                    stack_panel()
                        .spacing(4.0)
                        .child(
                            grid()
                                .column_definitions("Auto,*,Auto")
                                .child(swatch.margin(Thickness::new(0.0, 0.0, 6.0, 0.0)).grid_column(0))
                                .child(
                                    text_block()
                                        .grid_column(1)
                                        .text(format!("{} ({})", row.name, row.entity_count))
                                        .font_size(11.0)
                                        .foreground(Some(if row.is_current {
                                            brush_text_accent()
                                        } else {
                                            brush_text_primary()
                                        }))
                                        .vertical_alignment(VerticalAlignment::Center),
                                )
                                .child(
                                    chrome_btn(if row.is_current { "✓" } else { "Set" }, move || {
                                        s_cur.controller.borrow_mut().set_current_layer(&n1);
                                        s_cur.refresh();
                                    })
                                    .grid_column(2),
                                ),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(6.0)
                                .child(cb_on)
                                .child(cb_frz)
                                .child(cb_lck),
                        ),
                ),
        );
    }

    if !states.is_empty() {
        col = col.child(muted_header("Saved Layer States"));
        for st in states {
            let s_r = Rc::clone(&state);
            let st_c = st.clone();
            col = col.child(chrome_btn(&format!("Restore '{st}'"), move || {
                s_r.controller.borrow_mut().restore_layer_state(&st_c);
                s_r.refresh();
            }));
        }
    }
    col.into()
}

fn build_blocks_tab(state: Rc<StudioAppState>) -> Element {
    let (blocks, active_bedit) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.block_rows(),
            ctrl.active_doc().studio.active_block.clone(),
        )
    };
    let s_create = Rc::clone(&state);
    let s_mgr = Rc::clone(&state);
    let s_sync = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(160.0).text(state.new_block_name.two_way()))
                .child(accent_btn("Create", move || {
                    let name = s_create.new_block_name.get();
                    s_create.controller.borrow_mut().create_block_from_selection(&name);
                    s_create.refresh();
                })),
        )
        .child(
            wrap_panel()
                .child(chrome_btn("Attributes & Library…", move || {
                    s_mgr.modal.set(StudioModal::BlockManagerDialog);
                }))
                .child(chrome_btn("ATTSYNC", move || {
                    s_sync.controller.borrow_mut().dispatch_catalog_target("ATTSYNC", "*");
                    s_sync.refresh();
                })),
        );

    if let Some(blk) = active_bedit {
        let s_sv = Rc::clone(&state);
        let s_cl = Rc::clone(&state);
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    stack_panel()
                        .spacing(4.0)
                        .child(
                            text_block()
                                .text(format!("Block Editor Active: {blk}"))
                                .font_size(11.0)
                                .foreground(Some(brush_text_accent())),
                        )
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .child(accent_btn("BSAVE", move || {
                                    s_sv.controller.borrow_mut().dispatch_catalog_target("BSAVE", "");
                                    s_sv.refresh();
                                }))
                                .child(chrome_btn("BCLOSE", move || {
                                    s_cl.controller.borrow_mut().dispatch_catalog_target("BCLOSE", "");
                                    s_cl.refresh();
                                })),
                        ),
                ),
        );
    }

    for b in blocks {
        let s_ins = Rc::clone(&state);
        let s_ed = Rc::clone(&state);
        let n1 = b.name.clone();
        let n2 = b.name.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(5.0))
                .child(
                    grid()
                        .column_definitions("*,Auto,Auto")
                        .child(
                            text_block()
                                .grid_column(0)
                                .text(format!("{} ({} ins)", b.name, b.insert_count))
                                .font_size(11.0)
                                .foreground(Some(brush_text_primary()))
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .child(
                            chrome_btn("Insert", move || {
                                let mut ctrl = s_ins.controller.borrow_mut();
                                ctrl.pending_block_name = Some(n1.clone());
                                ctrl.set_tool(ActiveTool::InsertBlock);
                                drop(ctrl);
                                s_ins.refresh();
                            })
                            .grid_column(1),
                        )
                        .child(
                            chrome_btn("BEDIT", move || {
                                s_ed.controller.borrow_mut().dispatch_catalog_target("BEDIT", &n2);
                                s_ed.refresh();
                            })
                            .grid_column(2),
                        ),
                ),
        );
    }
    col.into()
}

fn build_symbols_tab(state: Rc<StudioAppState>) -> Element {
    let filter = state.symbol_filter.get();
    let disc = state.symbol_discipline_filter.get();
    let (all_syms, scale, rot) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.symbol_catalog_rows(&filter),
            ctrl.aids.insert_scale,
            ctrl.aids.insert_rotation_deg,
        )
    };
    let syms: Vec<_> = all_syms
        .into_iter()
        .filter(|s| disc == "All" || s.discipline.eq_ignore_ascii_case(&disc))
        .collect();

    let mut disc_row = wrap_panel();
    for d in ["All", "P&ID", "Electrical", "Piping"] {
        let s = Rc::clone(&state);
        let is_on = disc == d;
        disc_row = disc_row.child(
            button()
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    s.symbol_discipline_filter.set(d.to_string());
                    s.refresh();
                })
                .child(text_block().text(d).font_size(10.0)),
        );
    }

    let s_flt = Rc::clone(&state);
    let s_rot = Rc::clone(&state);
    let s_sc_up = Rc::clone(&state);
    let s_sc_dn = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(6.0)
        .child(disc_row)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(180.0).text(state.symbol_filter.two_way()))
                .child(chrome_btn("Search", move || s_flt.refresh())),
        )
        .child(
            wrap_panel()
                .child(
                    text_block()
                        .text(format!("Scale {scale:.2} · Rot {rot:.0}° "))
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted()))
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .child(chrome_btn("Rot +45°", move || {
                    let mut ctrl = s_rot.controller.borrow_mut();
                    ctrl.aids.insert_rotation_deg = (ctrl.aids.insert_rotation_deg + 45.0) % 360.0;
                    drop(ctrl);
                    s_rot.refresh();
                }))
                .child(chrome_btn("S×2", move || {
                    let mut ctrl = s_sc_up.controller.borrow_mut();
                    ctrl.aids.insert_scale = (ctrl.aids.insert_scale * 2.0).min(20.0);
                    drop(ctrl);
                    s_sc_up.refresh();
                }))
                .child(chrome_btn("S÷2", move || {
                    let mut ctrl = s_sc_dn.controller.borrow_mut();
                    ctrl.aids.insert_scale = (ctrl.aids.insert_scale * 0.5).max(0.25);
                    drop(ctrl);
                    s_sc_dn.refresh();
                })),
        );

    for sym in syms.into_iter().take(40) {
        let s_p = Rc::clone(&state);
        let sid = sym.id.clone();
        col = col.child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(5.0))
                .child(
                    grid()
                        .column_definitions("*,Auto")
                        .child(
                            stack_panel()
                                .grid_column(0)
                                .child(
                                    text_block()
                                        .text(sym.name)
                                        .font_size(11.0)
                                        .foreground(Some(brush_text_primary())),
                                )
                                .child(
                                    text_block()
                                        .text(format!("{} · {} ({} ports)", sym.discipline, sym.category, sym.port_count))
                                        .font_size(9.5)
                                        .foreground(Some(brush_text_muted())),
                                ),
                        )
                        .child(
                            accent_btn("Place", move || {
                                let mut ctrl = s_p.controller.borrow_mut();
                                ctrl.pending_symbol_id = Some(sid.clone());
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
    let (rows, resources) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.explorer_rows(&filter, 60),
            serde_json::to_string_pretty(&ctrl.list_resources_summary()).unwrap_or_default(),
        )
    };
    let s_flt = Rc::clone(&state);
    let s_all = Rc::clone(&state);
    let s_clr = Rc::clone(&state);

    let mut col = stack_panel()
        .spacing(5.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(175.0).text(state.explorer_filter.two_way()))
                .child(chrome_btn("Filter", move || s_flt.refresh())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Select All", move || {
                    s_all.controller.borrow_mut().select_all_visible();
                    s_all.refresh();
                }))
                .child(chrome_btn("Clear Selection", move || {
                    s_clr.controller.borrow_mut().cancel_tool();
                    s_clr.refresh();
                })),
        );

    let tree_mode = state.explorer_tree_mode.get();
    let s_tm = Rc::clone(&state);
    col = col.child(chrome_btn(
        if tree_mode {
            "View: Layer Tree"
        } else {
            "View: Flat List"
        },
        move || s_tm.explorer_tree_mode.update(|v| *v = !*v),
    ));

    if tree_mode {
        let mut by_layer: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for r in rows {
            by_layer.entry(r.layer.clone()).or_default().push(r);
        }
        let mut tv = tree_view();
        for (layer_name, items) in by_layer {
            let mut layer_node = tree_view_item()
                .header(format!("{layer_name} ({})", items.len()))
                .is_expanded(true);
            for r in items.into_iter().take(60) {
                let s_sel = Rc::clone(&state);
                let id_str = r.id.clone();
                let item_btn = button()
                    .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                    .background(Some(if r.selected {
                        brush_accent()
                    } else {
                        theme::brush_argb(0, 0)
                    }))
                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                    .on_click(move |_| {
                        s_sel.controller.borrow_mut().select_and_zoom_object(&id_str);
                        s_sel.refresh();
                    })
                    .child(
                        text_block()
                            .text(format!("{} — {}", r.type_name, r.summary))
                            .font_size(10.5)
                            .foreground(Some(if r.selected {
                                brush_text_bright()
                            } else {
                                brush_text_primary()
                            })),
                    );
                layer_node = layer_node.child(
                    tree_view_item()
                        .min_height(20.0)
                        .padding(Thickness::new(2.0, 1.0, 2.0, 1.0))
                        .header(item_btn),
                );
            }
            tv = tv.child(layer_node);
        }
        col = col.child(tv);
    } else {
        for r in rows {
            let s_sel = Rc::clone(&state);
            let id_str = r.id.clone();
            col = col.child(
                button()
                    .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                    .background(Some(if r.selected {
                        brush_accent()
                    } else {
                        brush_bg_card()
                    }))
                    .foreground(Some(brush_text_primary()))
                    .on_click(move |_| {
                        s_sel.controller.borrow_mut().select_and_zoom_object(&id_str);
                        s_sel.refresh();
                    })
                    .child(
                        text_block()
                            .text(format!("{} [{}] — {}", r.type_name, r.layer, r.summary))
                            .font_size(10.5),
                    ),
            );
        }
    }

    col = col.child(muted_header("Drawing Resources")).child(
        border()
            .background(Some(brush_bg_card()))
            .padding(Thickness::uniform(6.0))
            .child(
                text_block()
                    .text(resources)
                    .font_size(9.5)
                    .foreground(Some(brush_text_muted())),
            ),
    );
    col.into()
}

fn build_graph_tab(state: Rc<StudioAppState>) -> Element {
    let (active_op, overlay_on, out_json) = {
        let ctrl = state.controller.borrow();
        let txt = if ctrl.last_graph_output.is_null() {
            "Choose a Topology Graph operation below to inspect nodes, components, cycles, bridges, or orphans.".to_string()
        } else {
            serde_json::to_string_pretty(&ctrl.last_graph_output).unwrap_or_default()
        };
        (
            ctrl.active_graph_operation.clone(),
            ctrl.aids.graph_overlay,
            txt,
        )
    };

    let s_ov = Rc::clone(&state);
    let mut ops_wrap = wrap_panel();
    for (op, label) in [
        ("summary", "Summary"),
        ("components", "Components"),
        ("orphans", "Orphans"),
        ("cycles", "Cycles"),
        ("bridges", "Bridges"),
        ("dead_ends", "Dead Ends"),
        ("junctions", "Junctions"),
        ("shortest_path", "Path"),
    ] {
        let s = Rc::clone(&state);
        let is_on = active_op == op;
        ops_wrap = ops_wrap.child(
            button()
                .padding(Thickness::new(6.0, 2.5, 6.0, 2.5))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    s.controller.borrow_mut().run_topology_operation(op);
                    s.refresh();
                })
                .child(text_block().text(label).font_size(10.0)),
        );
    }

    // Build live Topology Graph schematic thumbnail (`CadSchematicCanvas`) using Shadow Studio's 12-color palette
    let graph_model = {
        let ctrl = state.controller.borrow();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        if let Some(scene) = ctrl.active_doc().cached_scene.as_ref() {
            for (idx, item) in scene.items.iter().enumerate() {
                let color = theme::GRAPH_COMPONENT_PALETTE[idx % theme::GRAPH_COMPONENT_PALETTE.len()];
                for c in &item.contours {
                    for w in c.points.windows(2) {
                        edges.push(SchematicEdge {
                            x0: w[0].x,
                            y0: w[0].y,
                            x1: w[1].x,
                            y1: w[1].y,
                            color,
                            width: 1.2,
                        });
                    }
                    if let Some(first) = c.points.first() {
                        nodes.push(SchematicNode {
                            x: first.x,
                            y: first.y,
                            radius: 2.8,
                            color,
                            label: None,
                        });
                    }
                    if let Some(last) = c.points.last() {
                        nodes.push(SchematicNode {
                            x: last.x,
                            y: last.y,
                            radius: 2.8,
                            color,
                            label: None,
                        });
                    }
                }
            }
        }
        SchematicModel {
            background: 0x1B2129,
            title: format!("Topology Overview ({} edges · {} nodes)", edges.len(), nodes.len()),
            nodes,
            edges,
            segments: Vec::new(),
            empty_message: "Run topology analysis to inspect graph".to_string(),
        }
    };
    let graph_canvas = CadSchematicCanvas::with_model(graph_model, 140.0);

    stack_panel()
        .spacing(6.0)
        .child(muted_header("Topology Graph Analysis"))
        .child(graph_canvas)
        .child(accent_btn(
            if overlay_on {
                "Overlay: ON"
            } else {
                "Overlay: OFF"
            },
            move || {
                s_ov.controller
                    .borrow_mut()
                    .dispatch_catalog_target("GRAPHOVERLAY", "");
                s_ov.refresh();
            },
        ))
        .child(ops_wrap)
        .child(
            border()
                .background(Some(brush_bg_card()))
                .padding(Thickness::uniform(6.0))
                .child(
                    text_block()
                        .text(out_json)
                        .text_wrapping(ferroui_base::media::TextWrapping::Wrap)
                        .font_size(10.0)
                        .foreground(Some(brush_text_primary())),
                ),
        )
        .into()
}

fn build_health_tab(state: Rc<StudioAppState>) -> Element {
    let (sev_filter, diags) = {
        let ctrl = state.controller.borrow();
        let f = ctrl.health_severity_filter.clone();
        let d = ctrl.health_filtered_diagnostics(&f);
        (f, d)
    };

    let s_run = Rc::clone(&state);
    let s_pu = Rc::clone(&state);
    let mut sev_row = wrap_panel();
    for sev in ["all", "error", "warning", "info"] {
        let s = Rc::clone(&state);
        let is_on = sev_filter == sev;
        sev_row = sev_row.child(
            button()
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .background(Some(if is_on {
                    brush_accent()
                } else {
                    brush_bg_card()
                }))
                .foreground(Some(brush_text_primary()))
                .on_click(move |_| {
                    s.controller.borrow_mut().health_severity_filter = sev.to_string();
                    s.refresh();
                })
                .child(text_block().text(sev.to_uppercase()).font_size(10.0)),
        );
    }

    let mut col = stack_panel()
        .spacing(6.0)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(accent_btn("Run Health Audit", move || {
                    s_run.controller.borrow_mut().run_health_audit();
                    s_run.refresh();
                }))
                .child(chrome_btn("Purge Unused", move || {
                    s_pu.controller.borrow_mut().purge_unused();
                    s_pu.refresh();
                })),
        )
        .child(sev_row);

    if diags.is_empty() {
        col = col.child(
            text_block()
                .text("No matching diagnostics. Click 'Run Health Audit' to scan drawing.")
                .font_size(11.0)
                .foreground(Some(brush_text_muted())),
        );
    } else {
        for (idx, d) in diags.into_iter().enumerate() {
            let s_foc = Rc::clone(&state);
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
                                    .text(d)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_primary())),
                            )
                            .child(
                                chrome_btn("Locate", move || {
                                    s_foc.controller.borrow_mut().focus_health_issue(idx);
                                    s_foc.refresh();
                                })
                                .grid_column(1),
                            ),
                    ),
            );
        }
    }
    col.into()
}
