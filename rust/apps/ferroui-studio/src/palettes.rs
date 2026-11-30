//! Docked CAD Palettes powered by built-in FerroUI `TreeDataGrid` and `ColorPicker`.
//!
//! All filter/input `TextBox`es live outside reactive `dynamic(...)` regions so typing never
//! loses keyboard focus, and every tabular/hierarchical palette fills its dock pane with a
//! virtualized, column-resizable, sortable `TreeDataGrid`.

use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::grids::{
    build_explorer_treedatagrid, build_health_treedatagrid, build_layers_treedatagrid,
    build_properties_treedatagrid, build_table3_treedatagrid, cad_color_picker,
    flatten_json_to_table_rows, ExplorerTreeNode, HealthGridRow, LayerGridRow, PropTreeNode,
    TableRow3,
};
use crate::palettes_extra::{
    build_agents_tab_enhanced, build_diagnostics_tab, build_edit_previews_tab,
    build_modules_tab_enhanced, build_references_tab, build_workflows_tab,
    build_workspaces_tab_enhanced,
};
use crate::state::{
    brush_bg_card, brush_bg_panel, brush_border, brush_text_accent, brush_text_bright,
    brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_base::{CornerRadius, Thickness};
use ferroui_cad_controls::schematic::{
    CadSchematicCanvas, SchematicEdge, SchematicModel, SchematicNode,
};
use ferroui_cad_controls::theme;
use ferroui_controls::{Control, GridLength, GridUnitType, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{ActiveTool, PaletteId};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Renders the reactive body of a single CAD palette inside a `FerroDock` `Tool` tab.
///
/// Primary `TreeDataGrid` palettes mount directly in a full-height `Grid` (no outer
/// `ScrollViewer` wrapping) so virtualized grids scroll natively and filter `TextBox`es
/// keep focus across keystrokes and `state.rev` updates.
pub fn build_palette_body_for_dock(state: Rc<StudioAppState>, pid: PaletteId) -> Element {
    let body: Element = match pid {
        PaletteId::Properties => build_properties_palette(Rc::clone(&state)),
        PaletteId::Layers => build_layers_palette(Rc::clone(&state)),
        PaletteId::Blocks => build_blocks_palette(Rc::clone(&state)),
        PaletteId::Symbols => build_symbols_palette(Rc::clone(&state)),
        PaletteId::Explorer => build_explorer_palette(Rc::clone(&state)),
        PaletteId::Graph => build_graph_palette(Rc::clone(&state)),
        PaletteId::Health => build_health_palette(Rc::clone(&state)),
        PaletteId::References => build_references_tab(Rc::clone(&state)),
        PaletteId::Modules => build_modules_tab_enhanced(Rc::clone(&state)),
        PaletteId::Workspaces => build_workspaces_tab_enhanced(Rc::clone(&state)),
        PaletteId::EditPreviews => build_edit_previews_tab(Rc::clone(&state)),
        PaletteId::Workflows => build_workflows_tab(Rc::clone(&state)),
        PaletteId::Diagnostics => build_diagnostics_tab(Rc::clone(&state)),
        PaletteId::Agents => build_agents_tab_enhanced(Rc::clone(&state)),
    };

    border()
        .background(Some(brush_bg_panel()))
        .padding(Thickness::uniform(6.0))
        .child(body)
        .into()
}

// =============================================================================
// 1. Properties Inspector (Categorized Inline-Editable TreeDataGrid + Type Filter + ColorPicker)
// =============================================================================

fn build_properties_palette(state: Rc<StudioAppState>) -> Element {
    let s_hdr = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    let s_tree = Rc::clone(&state);

    let prop_name_box = text_box()
        .placeholder_text("Property")
        .height(24.0)
        .font_size(11.0)
        .text(state.prop_edit_name.two_way());
    let prop_val_box = text_box()
        .placeholder_text("Value (or dbl-click cell)")
        .height(24.0)
        .font_size(11.0)
        .text(state.prop_edit_value.two_way());

    // Persistent quick-edit strip (mounted outside dynamic so TextBoxes keep focus)
    let edit_strip = border()
        .grid_row(1)
        .background(Some(brush_bg_card()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .padding(Thickness::uniform(4.0))
        .margin(Thickness::new(0.0, 4.0, 0.0, 4.0))
        .child(
            grid()
                .column_definitions("*,*,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 3.0, 0.0))
                        .child(prop_name_box),
                )
                .child(
                    border()
                        .grid_column(1)
                        .margin(Thickness::new(2.0, 0.0, 3.0, 0.0))
                        .child(prop_val_box),
                )
                .child(
                    border().grid_column(2).child(accent_btn("Apply", move || {
                        let k = s_apply.prop_edit_name.get_untracked();
                        let v = s_apply.prop_edit_value.get_untracked();
                        let tf = s_apply.prop_type_filter.get_untracked();
                        if !k.trim().is_empty() {
                            if let Ok(mut ctrl) = s_apply.controller.try_borrow_mut() {
                                ctrl.apply_selected_property_filtered(k.trim(), v.trim(), Some(&tf));
                            }
                            s_apply.refresh();
                        }
                    })),
                ),
        );

    let header_bar = border().grid_row(0).child(dynamic(move || -> Element {
        let _ = s_hdr.rev.get();
        let active_tf = s_hdr.prop_type_filter.get();
        let (sel_count, type_counts, primary_argb, layers, linetypes) = {
            let ctrl = s_hdr.controller.borrow();
            (
                ctrl.active_doc().studio.selection.len(),
                ctrl.selected_type_counts(),
                ctrl.selected_primary_color_argb(),
                ctrl.active_doc().studio.layers(),
                ctrl.all_linetype_names(),
            )
        };

        // Interactive Object-Type Filter MenuFlyout (All (N), Line (k), Circle (m)...)
        let type_fly = MenuFlyout::new();
        type_fly.set_placement(PlacementMode::Bottom);
        {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new(format!(
                "{} All ({sel_count})",
                if active_tf.eq_ignore_ascii_case("all") { "●" } else { "○" }
            ))));
            let s_t = Rc::clone(&s_hdr);
            mi.click(move |_, _| s_t.prop_type_filter.set("All".to_string()));
            type_fly.items().add(Some(Control::boxed(mi)));
        }
        for (ty, cnt) in &type_counts {
            let mi = MenuItem::new();
            let chosen = active_tf.eq_ignore_ascii_case(ty);
            mi.set_header(Some(Rc::new(format!(
                "{} {ty} ({cnt})",
                if chosen { "●" } else { "○" }
            ))));
            let s_t = Rc::clone(&s_hdr);
            let ty_c = ty.clone();
            mi.click(move |_, _| s_t.prop_type_filter.set(ty_c.clone()));
            type_fly.items().add(Some(Control::boxed(mi)));
        }
        let type_label = if sel_count == 0 {
            "No Selection (Drawing)".to_string()
        } else if active_tf.eq_ignore_ascii_case("all") {
            format!("All ({sel_count}) ▾")
        } else {
            let cnt = type_counts
                .iter()
                .find(|(t, _)| t.eq_ignore_ascii_case(&active_tf))
                .map(|(_, c)| *c)
                .unwrap_or(sel_count);
            format!("{active_tf} ({cnt}) ▾")
        };

        let layer_fly = MenuFlyout::new();
        layer_fly.set_placement(PlacementMode::Bottom);
        for lname in layers {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new(lname.clone())));
            let s_l = Rc::clone(&s_hdr);
            mi.click(move |_, _| {
                let tf = s_l.prop_type_filter.get_untracked();
                if let Ok(mut ctrl) = s_l.controller.try_borrow_mut() {
                    ctrl.apply_selected_property_filtered("Layer", &lname, Some(&tf));
                }
                s_l.refresh();
            });
            layer_fly.items().add(Some(Control::boxed(mi)));
        }

        let lt_fly = MenuFlyout::new();
        lt_fly.set_placement(PlacementMode::Bottom);
        for lt in linetypes {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new(lt.clone())));
            let s_lt = Rc::clone(&s_hdr);
            mi.click(move |_, _| {
                if let Ok(mut ctrl) = s_lt.controller.try_borrow_mut() {
                    ctrl.apply_selected_linetype(&lt);
                }
                s_lt.refresh();
            });
            lt_fly.items().add(Some(Control::boxed(mi)));
        }

        let s_all = Rc::clone(&s_hdr);
        let s_clr_sel = Rc::clone(&s_hdr);
        let s_clr = Rc::clone(&s_hdr);
        stack_panel()
            .spacing(4.0)
            .child(
                grid()
                    .column_definitions("*,Auto,Auto")
                    .child(
                        button()
                            .grid_column(0)
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .horizontal_content_alignment(HorizontalAlignment::Left)
                            .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                            .class("cad-chrome-btn")
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                            .flyout(Some(type_fly.upcast()))
                            .child(
                                text_block()
                                    .text(type_label)
                                    .font_size(11.0)
                                    .foreground(Some(if sel_count > 0 {
                                        brush_text_accent()
                                    } else {
                                        brush_text_bright()
                                    })),
                            ),
                    )
                    .child(
                        border()
                            .grid_column(1)
                            .margin(Thickness::new(4.0, 0.0, 0.0, 0.0))
                            .child(chrome_btn("All", move || {
                                if let Ok(mut ctrl) = s_all.controller.try_borrow_mut() {
                                    ctrl.dispatch_catalog_target("SELECTALL", "");
                                }
                                s_all.refresh();
                            })),
                    )
                    .child(
                        border()
                            .grid_column(2)
                            .margin(Thickness::new(3.0, 0.0, 0.0, 0.0))
                            .child(chrome_btn("Clear", move || {
                                if let Ok(mut ctrl) = s_clr_sel.controller.try_borrow_mut() {
                                    ctrl.active_doc_mut().studio.selection.clear();
                                }
                                s_clr_sel.prop_type_filter.set("All".to_string());
                                s_clr_sel.refresh();
                            })),
                    ),
            )
            .child(
                wrap_panel()
                    .item_spacing(4.0)
                    .child(cad_color_picker(primary_argb, move |r, g, b| {
                        if let Ok(mut ctrl) = s_clr.controller.try_borrow_mut()
                            && ctrl.apply_selected_color_rgb(r, g, b) == 0
                        {
                            let layer = ctrl.active_doc().current_layer.clone();
                            ctrl.set_layer_color_rgb(&layer, r, g, b);
                        }
                        s_clr.refresh();
                    }))
                    .child(
                        button()
                            .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
                            .class("cad-chrome-btn")
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                            .flyout(Some(layer_fly.upcast()))
                            .child(
                                text_block()
                                    .text("Layer ▾")
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    )
                    .child(
                        button()
                            .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
                            .class("cad-chrome-btn")
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                            .flyout(Some(lt_fly.upcast()))
                            .child(
                                text_block()
                                    .text("Linetype ▾")
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    ),
            )
            .into()
    }));

    let grid_host = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_tree.rev.get();
        let active_tf = s_tree.prop_type_filter.get();
        let (sel_count, prop_rows, summary) = {
            let ctrl = s_tree.controller.borrow();
            (
                ctrl.active_doc().studio.selection.len(),
                ctrl.selected_property_rows_filtered(Some(&active_tf)),
                ctrl.drawing_summary_rows(),
            )
        };

        if sel_count == 0 {
            let children: Vec<Rc<PropTreeNode>> = summary
                .into_iter()
                .map(|(k, v)| {
                    Rc::new(PropTreeNode {
                        label: k,
                        value: RefCell::new(v),
                        writable: false,
                        is_category: false,
                        children: Vec::new(),
                    })
                })
                .collect();
            let root = Rc::new(PropTreeNode {
                label: "Drawing".into(),
                value: RefCell::new(format!("{} fields", children.len())),
                writable: false,
                is_category: true,
                children,
            });
            return build_properties_treedatagrid(
                vec![root],
                Rc::new(|_, _, _| {}),
                Rc::new(|_, _| {}),
            );
        }

        let mut grouped: BTreeMap<String, Vec<Rc<PropTreeNode>>> = BTreeMap::new();
        for r in prop_rows {
            grouped
                .entry(r.category.clone())
                .or_default()
                .push(Rc::new(PropTreeNode {
                    label: r.property,
                    value: RefCell::new(r.value),
                    writable: r.writable,
                    is_category: false,
                    children: Vec::new(),
                }));
        }
        let mut roots = Vec::with_capacity(grouped.len());
        let order = ["General", "Geometry", "Text", "Pattern", "Block / Dim", "Misc"];
        for cat in order {
            if let Some(children) = grouped.remove(cat) {
                let cnt = children.len();
                roots.push(Rc::new(PropTreeNode {
                    label: cat.to_string(),
                    value: RefCell::new(format!("{cnt}")),
                    writable: false,
                    is_category: true,
                    children,
                }));
            }
        }
        for (cat, children) in grouped {
            let cnt = children.len();
            roots.push(Rc::new(PropTreeNode {
                label: cat,
                value: RefCell::new(format!("{cnt}")),
                writable: false,
                is_category: true,
                children,
            }));
        }

        let s_pick = Rc::clone(&s_tree);
        let s_edit = Rc::clone(&s_tree);
        build_properties_treedatagrid(
            roots,
            Rc::new(move |prop, val, writable| {
                s_pick.prop_edit_name.set(prop);
                s_pick.prop_edit_value.set(val);
                if !writable
                    && let Ok(mut ctrl) = s_pick.controller.try_borrow_mut()
                {
                    ctrl.log_info("Selected read-only property (inspect only).");
                }
            }),
            Rc::new(move |prop, next_val| {
                let tf = s_edit.prop_type_filter.get_untracked();
                if let Ok(mut ctrl) = s_edit.controller.try_borrow_mut() {
                    ctrl.apply_selected_property_filtered(&prop, &next_val, Some(&tf));
                }
                s_edit.refresh();
            }),
        )
    }));

    grid()
        .row_definitions("Auto,Auto,*")
        .child(header_bar)
        .child(edit_strip)
        .child(grid_host)
        .into()
}

// =============================================================================
// 2. Layer Properties Manager (Filter Presets + Full TreeDataGrid + Flyout Pickers)
// =============================================================================

fn build_layers_palette(state: Rc<StudioAppState>) -> Element {
    let selected_layer = signal(
        state
            .controller
            .borrow()
            .active_doc()
            .current_layer
            .clone(),
    );

    let s_new = Rc::clone(&state);
    let s_new_enter = Rc::clone(&state);
    let s_iso = Rc::clone(&state);
    let s_uniso = Rc::clone(&state);
    let s_flt = Rc::clone(&state);
    let s_st = Rc::clone(&state);
    let s_cur = Rc::clone(&state);
    let s_del = Rc::clone(&state);
    let s_style = Rc::clone(&state);
    let s_presets = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let sel_cur = selected_layer;
    let sel_del = selected_layer;
    let sel_style = selected_layer;

    // Persistent toolbar + filter + new layer inputs (mounted outside dynamic so focus persists)
    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(chrome_btn("Set Current", move || {
                    let name = sel_cur.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_cur.controller.try_borrow_mut() {
                            ctrl.set_current_layer(&name);
                        }
                        s_cur.refresh();
                    }
                }))
                .child(chrome_btn("Isolate", move || {
                    if let Ok(mut ctrl) = s_iso.controller.try_borrow_mut() {
                        ctrl.isolate_selected_layers();
                    }
                    s_iso.refresh();
                }))
                .child(chrome_btn("Unisolate", move || {
                    if let Ok(mut ctrl) = s_uniso.controller.try_borrow_mut() {
                        ctrl.unisolate_layers();
                    }
                    s_uniso.refresh();
                }))
                .child(chrome_btn("Delete", move || {
                    let name = sel_del.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_del.controller.try_borrow_mut() {
                            ctrl.delete_layer(&name);
                        }
                        s_del.refresh();
                    }
                }))
                .child(chrome_btn("Filters…", move || {
                    s_flt.modal.set(StudioModal::LayerFilters);
                }))
                .child(chrome_btn("States…", move || {
                    s_st.modal.set(StudioModal::LayerStateTransfer);
                })),
        )
        .child(
            grid()
                .column_definitions("*,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .child(
                            text_box()
                                .placeholder_text("New layer name (Enter)…")
                                .height(24.0)
                                .font_size(11.0)
                                .text(state.new_layer_name.two_way())
                                .with(move |tb| {
                                    let se = Rc::clone(&s_new_enter);
                                    let _ = tb.add_handler_with(
                                        InputElement::key_down_event(),
                                        move |_, e| {
                                            if e.key == Key::Return {
                                                let name = se.new_layer_name.get_untracked();
                                                if !name.trim().is_empty() {
                                                    if let Ok(mut ctrl) = se.controller.try_borrow_mut() {
                                                        ctrl.create_layer(name.trim(), 7);
                                                    }
                                                    se.new_layer_name.set(String::new());
                                                    se.refresh();
                                                    e.set_handled(true);
                                                }
                                            }
                                        },
                                        RoutingStrategies::TUNNEL,
                                        false,
                                    );
                                }),
                        ),
                )
                .child(border().grid_column(1).child(accent_btn("+ Layer", move || {
                    let name = s_new.new_layer_name.get_untracked();
                    if !name.trim().is_empty() {
                        if let Ok(mut ctrl) = s_new.controller.try_borrow_mut() {
                            ctrl.create_layer(name.trim(), 7);
                        }
                        s_new.new_layer_name.set(String::new());
                        s_new.refresh();
                    }
                }))),
        )
        .child(
            text_box()
                .placeholder_text("Filter layers by name…")
                .height(24.0)
                .font_size(11.0)
                .text(state.layer_filter.two_way()),
        )
        .child(dynamic(move || -> Element {
            let cur_preset = s_presets.layer_filter_preset.get();
            let mut row = wrap_panel().item_spacing(3.0);
            for preset in ["All", "Used", "Unused", "Frozen", "Locked"] {
                let s_p = Rc::clone(&s_presets);
                let active = cur_preset == preset;
                row = row.child(
                    button()
                        .height(21.0)
                        .padding(Thickness::new(6.0, 1.0, 6.0, 1.0))
                        .class(if active { "cad-accent-btn" } else { "cad-chrome-btn" })
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .on_click(move |_| s_p.layer_filter_preset.set(preset.to_string()))
                        .child(
                            text_block()
                                .text(preset)
                                .font_size(10.0)
                                .foreground(Some(if active {
                                    brush_text_bright()
                                } else {
                                    brush_text_muted()
                                })),
                        ),
                );
            }
            row.into()
        }));

    // Reactive selected-layer style bar: live ColorPicker + Linetype / Lineweight / Transparency flyouts
    let style_bar = border()
        .grid_row(1)
        .background(Some(brush_bg_card()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(dynamic(move || -> Element {
            let _ = s_style.rev.get();
            let name = sel_style.get();
            let (cur_argb, linetypes) = {
                let ctrl = s_style.controller.borrow();
                let argb = ctrl
                    .layer_rows("")
                    .into_iter()
                    .find(|r| r.name.eq_ignore_ascii_case(&name))
                    .map(|r| r.color_argb)
                    .unwrap_or(0xFFE4_E8EF);
                (argb, ctrl.all_linetype_names())
            };

            let lt_fly = MenuFlyout::new();
            lt_fly.set_placement(PlacementMode::Bottom);
            for lt in linetypes {
                if lt.eq_ignore_ascii_case("ByLayer") {
                    continue;
                }
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(lt.clone())));
                let s_l = Rc::clone(&s_style);
                let n_c = name.clone();
                mi.click(move |_, _| {
                    if let Ok(mut ctrl) = s_l.controller.try_borrow_mut() {
                        ctrl.set_layer_linetype(&n_c, &lt);
                    }
                    s_l.refresh();
                });
                lt_fly.items().add(Some(Control::boxed(mi)));
            }

            let lw_fly = MenuFlyout::new();
            lw_fly.set_placement(PlacementMode::Bottom);
            for &(lbl, raw) in netdxf_shadow_studio_ui::StudioController::all_lineweight_options() {
                if raw == -1 || raw == -2 {
                    continue;
                }
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(lbl.to_string())));
                let s_w = Rc::clone(&s_style);
                let n_c = name.clone();
                mi.click(move |_, _| {
                    if let Ok(mut ctrl) = s_w.controller.try_borrow_mut() {
                        ctrl.set_layer_lineweight(&n_c, raw);
                    }
                    s_w.refresh();
                });
                lw_fly.items().add(Some(Control::boxed(mi)));
            }

            let tr_fly = MenuFlyout::new();
            tr_fly.set_placement(PlacementMode::Bottom);
            for pct in [0i16, 15, 30, 50, 70, 90] {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(format!("{pct}%"))));
                let s_t = Rc::clone(&s_style);
                let n_c = name.clone();
                mi.click(move |_, _| {
                    if let Ok(mut ctrl) = s_t.controller.try_borrow_mut() {
                        ctrl.set_layer_transparency(&n_c, pct);
                    }
                    s_t.refresh();
                });
                tr_fly.items().add(Some(Control::boxed(mi)));
            }

            let s_clr = Rc::clone(&s_style);
            let n_clr = name.clone();
            wrap_panel()
                .item_spacing(5.0)
                .child(
                    text_block()
                        .text(format!("Layer: {name}"))
                        .font_size(10.5)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_accent())),
                )
                .child(cad_color_picker(cur_argb, move |r, g, b| {
                    if !n_clr.is_empty() {
                        if let Ok(mut ctrl) = s_clr.controller.try_borrow_mut() {
                            ctrl.set_layer_color_rgb(&n_clr, r, g, b);
                        }
                        s_clr.refresh();
                    }
                }))
                .child(
                    button()
                        .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(lt_fly.upcast()))
                        .child(
                            text_block()
                                .text("Linetype ▾")
                                .font_size(10.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    button()
                        .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(lw_fly.upcast()))
                        .child(
                            text_block()
                                .text("Lwt ▾")
                                .font_size(10.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    button()
                        .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(tr_fly.upcast()))
                        .child(
                            text_block()
                                .text("Transp ▾")
                                .font_size(10.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .into()
        }));

    let grid_host = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let q = s_grid.layer_filter.get();
        let preset = s_grid.layer_filter_preset.get();
        let rows: Vec<Rc<LayerGridRow>> = {
            let ctrl = s_grid.controller.borrow();
            ctrl.layer_rows(&q)
                .into_iter()
                .filter(|r| match preset.as_str() {
                    "Used" => r.entity_count > 0,
                    "Unused" => r.entity_count == 0,
                    "Frozen" => r.frozen,
                    "Locked" => r.locked,
                    _ => true,
                })
                .map(|r| {
                    Rc::new(LayerGridRow {
                        status: if r.is_current { "✓".into() } else { String::new() },
                        name: r.name,
                        on: Cell::new(r.visible),
                        frozen: Cell::new(r.frozen),
                        locked: Cell::new(r.locked),
                        plot: Cell::new(r.plot),
                        color_argb: r.color_argb,
                        color_label: format!("ACI {}", r.color_index.unsigned_abs()),
                        linetype: r.linetype,
                        lineweight: r.lineweight,
                        transparency_text: format!("{}%", r.transparency),
                        entity_count: r.entity_count as i64,
                    })
                })
                .collect()
        };

        let sel_cb = selected_layer;
        let s_tog = Rc::clone(&s_grid);
        build_layers_treedatagrid(
            rows,
            Rc::new(move |layer_name| {
                sel_cb.set(layer_name);
            }),
            Rc::new(move |layer_name, prop| {
                if let Ok(mut ctrl) = s_tog.controller.try_borrow_mut() {
                    if prop == "Plot" {
                        let cur_plot = ctrl
                            .layer_rows("")
                            .into_iter()
                            .find(|l| l.name.eq_ignore_ascii_case(&layer_name))
                            .map(|l| l.plot)
                            .unwrap_or(true);
                        ctrl.set_layer_plot(&layer_name, !cur_plot);
                    } else {
                        ctrl.toggle_layer_flag(&layer_name, prop);
                    }
                }
                s_tog.refresh();
            }),
        )
    }));

    grid()
        .row_definitions("Auto,Auto,*")
        .child(toolbar)
        .child(style_bar)
        .child(grid_host)
        .into()
}

// =============================================================================
// 3. Blocks & Attributes Palette (TreeDataGrid + Persistent Action Bar)
// =============================================================================

fn build_blocks_palette(state: Rc<StudioAppState>) -> Element {
    let selected_block = signal(String::new());
    let s_create = Rc::clone(&state);
    let s_ins = Rc::clone(&state);
    let s_bedit = Rc::clone(&state);
    let s_sync = Rc::clone(&state);
    let s_mgr = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let sb_ins = selected_block;
    let sb_bedit = selected_block;
    let sb_sync = selected_block;

    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(
            grid()
                .column_definitions("*,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .child(
                            text_box()
                                .placeholder_text("New block name (from selection)…")
                                .height(24.0)
                                .font_size(11.0)
                                .text(state.new_block_name.two_way()),
                        ),
                )
                .child(border().grid_column(1).child(accent_btn("Create", move || {
                    let name = s_create.new_block_name.get_untracked();
                    if !name.trim().is_empty() {
                        if let Ok(mut ctrl) = s_create.controller.try_borrow_mut() {
                            ctrl.create_block_from_selection(name.trim());
                        }
                        s_create.new_block_name.set(String::new());
                        s_create.refresh();
                    }
                }))),
        )
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(accent_btn("Insert", move || {
                    let name = sb_ins.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_ins.controller.try_borrow_mut() {
                            let sc = ctrl.aids.insert_scale;
                            let rot = ctrl.aids.insert_rotation_deg;
                            ctrl.insert_block_at(&name, netdxf_shadow::Vec3::ZERO, sc, rot);
                        }
                        s_ins.refresh();
                    }
                }))
                .child(chrome_btn("BEDIT", move || {
                    let name = sb_bedit.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_bedit.controller.try_borrow_mut() {
                            ctrl.dispatch_catalog_target("BEDIT", &name);
                        }
                        s_bedit.refresh();
                    }
                }))
                .child(chrome_btn("ATTSYNC", move || {
                    let name = sb_sync.get_untracked();
                    let target = if name.is_empty() { "*" } else { &name };
                    if let Ok(mut ctrl) = s_sync.controller.try_borrow_mut() {
                        let _ = ctrl.active_doc().studio.cad_synchronize_attributes(target);
                        ctrl.log_info(format!("ATTSYNC completed for '{target}'."));
                    }
                    s_sync.refresh();
                }))
                .child(chrome_btn("Block Manager…", move || {
                    s_mgr.modal.set(StudioModal::BlockManagerDialog);
                })),
        );

    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let rows: Vec<Rc<TableRow3>> = {
            let ctrl = s_grid.controller.borrow();
            ctrl.block_rows()
                .into_iter()
                .map(|b| {
                    Rc::new(TableRow3 {
                        key: b.name.clone(),
                        col1: b.name,
                        col2: format!("{} ents", b.entity_count),
                        col3: format!("{} ins", b.insert_count),
                    })
                })
                .collect()
        };
        let sb_sel = selected_block;
        build_table3_treedatagrid(
            ("Block Name", "Entities", "Inserts"),
            (
                GridLength::new(2.0, GridUnitType::Star),
                GridLength::from_pixels(64.0),
                GridLength::from_pixels(54.0),
            ),
            rows,
            Some(Rc::new(move |name| {
                sb_sel.set(name);
            })),
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(toolbar)
        .child(grid_host)
        .into()
}

// =============================================================================
// 4. Discipline Symbols Palette (Persistent Filter + Sortable TreeDataGrid)
// =============================================================================

fn build_symbols_palette(state: Rc<StudioAppState>) -> Element {
    let s_sc = Rc::clone(&state);
    let s_rot = Rc::clone(&state);
    let s_grid = Rc::clone(&state);
    let s_disc = Rc::clone(&state);

    let disc_bar = border().grid_row(0).child(dynamic(move || -> Element {
        let active_disc = s_disc.symbol_discipline_filter.get();
        let mut bar = wrap_panel().item_spacing(4.0);
        for d in ["all", "pid", "electrical", "piping"] {
            let sd = Rc::clone(&s_disc);
            let label = match d {
                "all" => "All",
                "pid" => "P&ID",
                "electrical" => "Electrical",
                _ => "Piping",
            };
            if active_disc == d {
                bar = bar.child(accent_btn(label, move || {
                    sd.symbol_discipline_filter.set(d.into())
                }));
            } else {
                bar = bar.child(chrome_btn(label, move || {
                    sd.symbol_discipline_filter.set(d.into())
                }));
            }
        }
        bar.into()
    }));

    // Persistent search + scale/rotation strip (never loses focus!)
    let controls = stack_panel()
        .grid_row(1)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 4.0, 0.0, 4.0))
        .child(
            text_box()
                .placeholder_text("Search P&ID / Electrical / Piping symbols…")
                .height(24.0)
                .font_size(11.0)
                .text(state.symbol_filter.two_way()),
        )
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(chrome_btn("Scale ×1.5", move || {
                    if let Ok(mut ctrl) = s_sc.controller.try_borrow_mut() {
                        ctrl.aids.insert_scale = (ctrl.aids.insert_scale * 1.5).min(20.0);
                    }
                    s_sc.refresh();
                }))
                .child(chrome_btn("Rot +45°", move || {
                    if let Ok(mut ctrl) = s_rot.controller.try_borrow_mut() {
                        ctrl.aids.insert_rotation_deg =
                            (ctrl.aids.insert_rotation_deg + 45.0) % 360.0;
                    }
                    s_rot.refresh();
                })),
        );

    let grid_host = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let disc = s_grid.symbol_discipline_filter.get();
        let q = s_grid.symbol_filter.get();
        let needle = q.trim().to_ascii_lowercase();
        let rows: Vec<Rc<TableRow3>> = {
            let ctrl = s_grid.controller.borrow();
            ctrl.symbol_catalog_rows(&disc)
                .into_iter()
                .filter(|sym| {
                    needle.is_empty()
                        || sym.name.to_ascii_lowercase().contains(&needle)
                        || sym.category.to_ascii_lowercase().contains(&needle)
                        || sym.id.to_ascii_lowercase().contains(&needle)
                })
                .map(|sym| {
                    Rc::new(TableRow3 {
                        key: sym.id,
                        col1: sym.name,
                        col2: sym.discipline.to_uppercase(),
                        col3: format!("{} · {}p", sym.category, sym.port_count),
                    })
                })
                .collect()
        };
        let s_arm = Rc::clone(&s_grid);
        build_table3_treedatagrid(
            ("Symbol (click to place)", "Disc", "Category"),
            (
                GridLength::new(1.8, GridUnitType::Star),
                GridLength::from_pixels(56.0),
                GridLength::new(1.1, GridUnitType::Star),
            ),
            rows,
            Some(Rc::new(move |sym_id| {
                if let Ok(mut ctrl) = s_arm.controller.try_borrow_mut() {
                    ctrl.pending_symbol_id = Some(sym_id.clone());
                    ctrl.active_tool = ActiveTool::InsertSymbol;
                    ctrl.log_info(format!("Click viewport to place symbol '{sym_id}'."));
                }
                s_arm.refresh();
            })),
        )
    }));

    grid()
        .row_definitions("Auto,Auto,*")
        .child(disc_bar)
        .child(controls)
        .child(grid_host)
        .into()
}

// =============================================================================
// 5. Drawing Explorer (Virtualized Hierarchical TreeDataGrid: Layers + Resources)
// =============================================================================

fn build_explorer_palette(state: Rc<StudioAppState>) -> Element {
    let s_grid = Rc::clone(&state);

    let s_mode = Rc::clone(&state);
    // Persistent filter TextBox + Tree/Flat mode toggle (NEVER loses focus while typing!)
    let filter_bar = grid()
        .grid_row(0)
        .column_definitions("*,Auto")
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(
            border()
                .grid_column(0)
                .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                .child(
                    text_box()
                        .placeholder_text("Filter objects by type, layer, handle, or text…")
                        .height(24.0)
                        .font_size(11.0)
                        .text(state.explorer_filter.two_way()),
                ),
        )
        .child(border().grid_column(1).child(dynamic(move || -> Element {
            let tree = s_mode.explorer_tree_mode.get();
            let sm = Rc::clone(&s_mode);
            chrome_btn(if tree { "Tree" } else { "Flat" }, move || {
                sm.explorer_tree_mode.set(!sm.explorer_tree_mode.get_untracked());
            })
            .into()
        })));

    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let q = s_grid.explorer_filter.get();
        let tree_mode = s_grid.explorer_tree_mode.get();
        let (rows, layer_count, block_count, total_entities) = {
            let ctrl = s_grid.controller.borrow();
            let snap = ctrl.active_doc().studio.current_snapshot();
            (
                ctrl.explorer_rows(&q, 2_500),
                ctrl.layer_rows("").len(),
                ctrl.block_rows().len(),
                snap.entity_ids.len(),
            )
        };

        if !tree_mode {
            let flat_rows: Vec<Rc<TableRow3>> = rows
                .into_iter()
                .map(|r| {
                    Rc::new(TableRow3 {
                        key: r.id.clone(),
                        col1: r.type_name,
                        col2: r.layer,
                        col3: format!("{} · {}", r.id, r.summary),
                    })
                })
                .collect();
            let s_sel = Rc::clone(&s_grid);
            return build_table3_treedatagrid(
                ("Type", "Layer", "Object / Summary"),
                (
                    GridLength::from_pixels(72.0),
                    GridLength::from_pixels(72.0),
                    GridLength::new(1.8, GridUnitType::Star),
                ),
                flat_rows,
                Some(Rc::new(move |eid| {
                    if let Ok(mut ctrl) = s_sel.controller.try_borrow_mut() {
                        ctrl.select_and_zoom_object(&eid);
                    }
                    s_sel.refresh();
                })),
            );
        }

        // Group entities hierarchically: Layer -> Entity Type -> Entities
        let mut by_layer: BTreeMap<String, BTreeMap<String, Vec<Rc<ExplorerTreeNode>>>> =
            BTreeMap::new();
        for r in rows {
            let lkey = if r.layer.is_empty() {
                "0".to_string()
            } else {
                r.layer.clone()
            };
            by_layer
                .entry(lkey)
                .or_default()
                .entry(r.type_name.clone())
                .or_default()
                .push(Rc::new(ExplorerTreeNode {
                    name: r.id.clone(),
                    kind: r.type_name,
                    summary: r.summary,
                    entity_id: Some(r.id),
                    color_argb: Some(r.color_argb),
                    children: Vec::new(),
                }));
        }

        let mut layer_nodes = Vec::with_capacity(by_layer.len());
        for (layer_name, by_type) in by_layer {
            let mut layer_total = 0usize;
            let mut type_nodes = Vec::with_capacity(by_type.len());
            for (ty, ents) in by_type {
                let cnt = ents.len();
                layer_total += cnt;
                type_nodes.push(Rc::new(ExplorerTreeNode {
                    name: format!("{ty} ({cnt})"),
                    kind: "Group".into(),
                    summary: String::new(),
                    entity_id: None,
                    color_argb: None,
                    children: ents,
                }));
            }
            layer_nodes.push(Rc::new(ExplorerTreeNode {
                name: format!("Layer: {layer_name} ({layer_total})"),
                kind: "Layer".into(),
                summary: String::new(),
                entity_id: None,
                color_argb: None,
                children: type_nodes,
            }));
        }

        let resources_root = Rc::new(ExplorerTreeNode {
            name: "Document Resources".into(),
            kind: "Tables".into(),
            summary: format!("{layer_count} layers · {block_count} blocks"),
            entity_id: None,
            color_argb: None,
            children: vec![
                Rc::new(ExplorerTreeNode {
                    name: format!("Layers ({layer_count})"),
                    kind: "Table".into(),
                    summary: "Layer Table".into(),
                    entity_id: None,
                    color_argb: None,
                    children: Vec::new(),
                }),
                Rc::new(ExplorerTreeNode {
                    name: format!("Blocks ({block_count})"),
                    kind: "Table".into(),
                    summary: "Block Definitions".into(),
                    entity_id: None,
                    color_argb: None,
                    children: Vec::new(),
                }),
                Rc::new(ExplorerTreeNode {
                    name: format!("Entities ({total_entities})"),
                    kind: "Model".into(),
                    summary: "Total Drawing Entities".into(),
                    entity_id: None,
                    color_argb: None,
                    children: Vec::new(),
                }),
            ],
        });

        let mut roots = vec![resources_root];
        roots.extend(layer_nodes);

        let expand = !q.trim().is_empty() || total_entities <= 80;
        let s_sel = Rc::clone(&s_grid);
        build_explorer_treedatagrid(
            roots,
            expand,
            Rc::new(move |eid| {
                if let Ok(mut ctrl) = s_sel.controller.try_borrow_mut() {
                    ctrl.select_and_zoom_object(&eid);
                }
                s_sel.refresh();
            }),
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(filter_bar)
        .child(grid_host)
        .into()
}

// =============================================================================
// 6. Topology Graph Palette (Schematic Preview + Sortable TreeDataGrid, No Raw JSON!)
// =============================================================================

fn build_graph_palette(state: Rc<StudioAppState>) -> Element {
    let s_an = Rc::clone(&state);
    let s_br = Rc::clone(&state);
    let s_cy = Rc::clone(&state);
    let s_cmp = Rc::clone(&state);
    let s_ov = Rc::clone(&state);
    let s_body = Rc::clone(&state);

    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(muted_header("Topology & Connectivity Graph"))
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(accent_btn("Analyze", move || {
                    if let Ok(mut ctrl) = s_an.controller.try_borrow_mut() {
                        ctrl.refresh_graph_summary();
                    }
                    s_an.refresh();
                }))
                .child(chrome_btn("Bridges", move || {
                    if let Ok(mut ctrl) = s_br.controller.try_borrow_mut() {
                        ctrl.run_topology_operation("bridges");
                    }
                    s_br.refresh();
                }))
                .child(chrome_btn("Cycles", move || {
                    if let Ok(mut ctrl) = s_cy.controller.try_borrow_mut() {
                        ctrl.run_topology_operation("cycles");
                    }
                    s_cy.refresh();
                }))
                .child(chrome_btn("Components", move || {
                    if let Ok(mut ctrl) = s_cmp.controller.try_borrow_mut() {
                        ctrl.run_topology_operation("components");
                    }
                    s_cmp.refresh();
                }))
                .child(chrome_btn("Overlay", move || {
                    if let Ok(mut ctrl) = s_ov.controller.try_borrow_mut() {
                        ctrl.aids.graph_overlay = !ctrl.aids.graph_overlay;
                    }
                    s_ov.refresh();
                })),
        );

    let body = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let (rows, model) = {
            let ctrl = s_body.controller.borrow();
            let rows = if ctrl.last_graph_output.is_null() {
                vec![Rc::new(TableRow3 {
                    key: "hint".into(),
                    col1: "Status".into(),
                    col2: "Idle".into(),
                    col3: "Click Analyze, Bridges, Cycles, or Components above.".into(),
                })]
            } else {
                flatten_json_to_table_rows(&ctrl.last_graph_output, 200)
            };
            let mut m = SchematicModel {
                background: 0x1B2129,
                title: "Topology Preview".into(),
                nodes: Vec::new(),
                edges: Vec::new(),
                segments: Vec::new(),
                empty_message: "Click Analyze to visualize topology".into(),
            };
            if let Some(scene) = ctrl.active_doc().cached_scene.as_ref() {
                for (i, item) in scene.items.iter().take(48).enumerate() {
                    if let Some(c) = item.contours.first()
                        && c.points.len() >= 2
                    {
                        let a = c.points[0];
                        let b = *c.points.last().unwrap_or(&a);
                        m.edges.push(SchematicEdge {
                            x0: a.x,
                            y0: a.y,
                            x1: b.x,
                            y1: b.y,
                            color: 0x38BDF8,
                            width: 1.2,
                        });
                        if i < 16 {
                            m.nodes.push(SchematicNode {
                                x: a.x,
                                y: a.y,
                                radius: 3.0,
                                color: 0x34D399,
                                label: None,
                            });
                        }
                    }
                }
            }
            (rows, m)
        };

        let schematic_host = border()
            .grid_row(0)
            .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
            .child(CadSchematicCanvas::with_model(model, 112.0));

        let grid_el = border().grid_row(1).child(build_table3_treedatagrid(
            ("Section", "Item", "Details"),
            (
                GridLength::from_pixels(76.0),
                GridLength::from_pixels(92.0),
                GridLength::new(1.8, GridUnitType::Star),
            ),
            rows,
            None,
        ));

        grid()
            .row_definitions("Auto,*")
            .child(schematic_host)
            .child(grid_el)
            .into()
    }));

    grid()
        .row_definitions("Auto,*")
        .child(toolbar)
        .child(body)
        .into()
}

// =============================================================================
// 7. Health & Diagnostics Palette (Sortable TreeDataGrid + Original-Index Locate)
// =============================================================================

fn build_health_palette(state: Rc<StudioAppState>) -> Element {
    let sev_filter = signal("all".to_string());
    let s_audit = Rc::clone(&state);
    let s_purge = Rc::clone(&state);
    let s_grid = Rc::clone(&state);

    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .child(accent_btn("Run Audit", move || {
                    if let Ok(mut ctrl) = s_audit.controller.try_borrow_mut() {
                        ctrl.run_health_audit();
                    }
                    s_audit.refresh();
                }))
                .child(chrome_btn("Purge Unused", move || {
                    if let Ok(mut ctrl) = s_purge.controller.try_borrow_mut() {
                        ctrl.dispatch_catalog_target("PURGE", "");
                    }
                    s_purge.refresh();
                })),
        )
        .child(dynamic(move || -> Element {
            let cur_sev = sev_filter.get();
            let mut pills = wrap_panel().item_spacing(4.0);
            for (k, lbl) in [("all", "All"), ("error", "Errors"), ("warn", "Warnings"), ("info", "Info")] {
                if cur_sev == k {
                    pills = pills.child(accent_btn(lbl, move || sev_filter.set(k.into())));
                } else {
                    pills = pills.child(chrome_btn(lbl, move || sev_filter.set(k.into())));
                }
            }
            pills.into()
        }));

    let grid_host = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let sev = sev_filter.get();
        let rows: Vec<Rc<HealthGridRow>> = {
            let ctrl = s_grid.controller.borrow();
            let items = ctrl.health_issue_rows(&sev);
            if items.is_empty() {
                vec![Rc::new(HealthGridRow {
                    original_index: usize::MAX,
                    severity: "Info".into(),
                    code: "OK".into(),
                    message: "No matching health issues. Click 'Run Audit' to scan.".into(),
                    target: "—".into(),
                })]
            } else {
                items
                    .into_iter()
                    .map(|h| {
                        Rc::new(HealthGridRow {
                            original_index: h.original_index,
                            severity: h.severity,
                            code: h.code,
                            message: h.message,
                            target: h.object_id,
                        })
                    })
                    .collect()
            }
        };

        let s_loc = Rc::clone(&s_grid);
        build_health_treedatagrid(
            rows,
            Rc::new(move |orig_idx| {
                if orig_idx != usize::MAX {
                    if let Ok(mut ctrl) = s_loc.controller.try_borrow_mut() {
                        ctrl.focus_health_issue(orig_idx);
                    }
                    s_loc.refresh();
                }
            }),
        )
    }));

    grid()
        .row_definitions("Auto,*")
        .child(toolbar)
        .child(grid_host)
        .into()
}
