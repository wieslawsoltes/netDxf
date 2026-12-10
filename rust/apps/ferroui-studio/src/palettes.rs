//! Docked CAD Palettes powered by built-in FerroUI `TreeDataGrid` and `ColorPicker`.
//!
//! All filter/input `TextBox`es live outside reactive `dynamic(...)` regions so typing never
//! loses keyboard focus, and every tabular/hierarchical palette fills its dock pane with a
//! virtualized, column-resizable, sortable `TreeDataGrid`.

use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::grids::{
    build_explorer_treedatagrid, build_health_treedatagrid, build_layers_treedatagrid,
    build_table3_treedatagrid, cad_color_picker, flatten_json_to_table_rows, ExplorerTreeNode,
    HealthGridRow, LayerGridRow, TableRow3,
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
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{BoxedValue, CornerRadius, Thickness};
use ferroui_cad_controls::schematic::{
    CadSchematicCanvas, SchematicEdge, SchematicModel, SchematicNode, SchematicSegment,
};
use ferroui_cad_controls::theme;
use ferroui_controls::{
    Control, Expander, GridLength, GridUnitType, MenuFlyout, MenuItem, PlacementMode,
};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{
    ActiveTool, PaletteId, PropertyRow, RenderBackendMode, StudioController,
    ViewportProjectionMode,
};
use std::cell::Cell;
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
// 1. Flagship CAD Properties Inspector
//    - Sleek Object-Type Filter Selector + Compact Selection Action Icons
//    - Categorized Fluent Collapsible Accordion Sections (`Expander`)
//    - Typed Inline Editors per Property (ColorPicker, Layer/Linetype/Lwt/Transp
//      Flyouts, Native ToggleSwitch, Math-Enabled Inline TextBox, Muted Readouts)
//    - Live Drawing / View / Drafting Aids Controls when Nothing Selected
//    - Bottom Property Description Footer
// =============================================================================

fn prop_section_expander(
    title: &str,
    count_badge: Option<String>,
    rows_stack: Element,
    state: Rc<StudioAppState>,
) -> Element {
    let initially_expanded = !state
        .collapsed_prop_categories
        .get_untracked()
        .contains(title);
    let header_el = grid()
        .column_definitions("*,Auto")
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .child(
            text_block()
                .grid_column(0)
                .text(title.to_string())
                .font_size(11.0)
                .foreground(Some(brush_text_bright()))
                .vertical_alignment(VerticalAlignment::Center),
        )
        .child(
            text_block()
                .grid_column(1)
                .text(count_badge.unwrap_or_default())
                .font_size(10.0)
                .foreground(Some(brush_text_muted()))
                .vertical_alignment(VerticalAlignment::Center)
                .margin(Thickness::new(6.0, 0.0, 2.0, 0.0)),
        );

    let key_exp = title.to_string();
    let key_col = title.to_string();
    let s_exp = Rc::clone(&state);
    let s_col = state;

    expander()
        .is_expanded(initially_expanded)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .padding(Thickness::uniform(0.0))
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .header(header_el)
        .content(
            border()
                .background(Some(theme::brush_rgb(theme::COLOR_PANEL)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_BORDER_SUBTLE)))
                .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
                .child(rows_stack),
        )
        .with(move |exp| {
            let ke = key_exp.clone();
            let se = Rc::clone(&s_exp);
            let _ = exp.add_handler(Expander::expanded_event(), move |_, _| {
                se.collapsed_prop_categories.update(|set| {
                    set.remove(&ke);
                });
            });
            let kc = key_col.clone();
            let sc = Rc::clone(&s_col);
            let _ = exp.add_handler(Expander::collapsed_event(), move |_, _| {
                sc.collapsed_prop_categories.update(|set| {
                    set.insert(kc.clone());
                });
            });
        })
        .into()
}

fn prop_grid_row(
    prop_name: &str,
    row_idx: usize,
    writable: bool,
    value_editor: Element,
    state: Rc<StudioAppState>,
) -> Element {
    let row_bg = if row_idx.is_multiple_of(2) {
        theme::brush_rgb(theme::COLOR_PANEL)
    } else {
        theme::brush_rgb(0x262C35)
    };
    let pname = prop_name.to_string();
    let s_sel = Rc::clone(&state);
    border()
        .min_height(26.0)
        .background(Some(row_bg))
        .border_brush(Some(theme::brush_rgb(0x2E3540)))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(8.0, 2.0, 6.0, 2.0))
        .with(move |b| {
            let sp = Rc::clone(&s_sel);
            let pn = pname.clone();
            let _ = b.add_handler(InputElement::pointer_pressed_event(), move |_, _| {
                sp.selected_prop_name.set(pn.clone());
            });
        })
        .child(
            grid()
                .column_definitions("44*,56*")
                .child(
                    text_block()
                        .grid_column(0)
                        .text(prop_name.to_string())
                        .font_size(11.0)
                        .foreground(Some(if writable {
                            brush_text_primary()
                        } else {
                            brush_text_muted()
                        }))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(0.0, 0.0, 6.0, 0.0)),
                )
                .child(
                    border()
                        .grid_column(1)
                        .border_brush(Some(theme::brush_rgb(0x2F3742)))
                        .border_thickness(Thickness::new(1.0, 0.0, 0.0, 0.0))
                        .padding(Thickness::new(6.0, 0.0, 0.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(value_editor),
                ),
        )
        .into()
}

fn prop_flyout_value_btn(
    label: String,
    swatch_argb: Option<u32>,
    flyout: ferroui_base::Ref<MenuFlyout>,
) -> Element {
    let is_varies = label == "*VARIES*";
    let mut row = stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(5.0)
        .vertical_alignment(VerticalAlignment::Center);
    if let Some(argb) = swatch_argb {
        row = row.child(
            border()
                .width(10.0)
                .height(10.0)
                .corner_radius(CornerRadius::uniform(2.0))
                .background(Some(theme::brush_rgb(argb & 0x00FF_FFFF)))
                .border_brush(Some(theme::brush_rgb(0x64748B)))
                .border_thickness(Thickness::uniform(0.75)),
        );
    }
    row = row.child(
        text_block()
            .text(label)
            .font_size(11.0)
            .foreground(Some(if is_varies {
                brush_text_muted()
            } else {
                brush_text_bright()
            }))
            .vertical_alignment(VerticalAlignment::Center),
    );
    button()
        .height(22.0)
        .min_height(0.0)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .vertical_content_alignment(VerticalAlignment::Center)
        .padding(Thickness::new(4.0, 0.0, 4.0, 0.0))
        .class("cad-icon-btn")
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .flyout(Some(flyout.upcast()))
        .child(
            grid()
                .column_definitions("*,Auto")
                .child(border().grid_column(0).child(row))
                .child(
                    text_block()
                        .grid_column(1)
                        .text("▼")
                        .font_size(9.5)
                        .foreground(Some(brush_text_muted()))
                        .vertical_alignment(VerticalAlignment::Center),
                ),
        )
        .into()
}

fn build_inline_text_editor(
    prop_name: String,
    initial_val: String,
    state: Rc<StudioAppState>,
) -> Element {
    let draft = signal(initial_val.clone());
    let committed = Rc::new(Cell::new(false));
    let s_enter = Rc::clone(&state);
    let s_blur = Rc::clone(&state);
    let s_focus = Rc::clone(&state);
    let pn_enter = prop_name.clone();
    let pn_blur = prop_name.clone();
    let pn_focus = prop_name;
    let init_blur = initial_val.clone();
    let c_enter = Rc::clone(&committed);
    let c_blur = Rc::clone(&committed);

    text_box()
        .height(22.0)
        .font_size(11.0)
        .padding(Thickness::new(4.0, 1.0, 4.0, 1.0))
        .background(Some(theme::brush_rgb(0x1E232B)))
        .border_brush(Some(theme::brush_rgb(0x36404D)))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .foreground(Some(brush_text_bright()))
        .text(draft.two_way())
        .with(move |tb| {
            let sf = Rc::clone(&s_focus);
            let pnf = pn_focus.clone();
            let _ = tb.add_handler(InputElement::got_focus_event(), move |_, _| {
                sf.selected_prop_name.set(pnf.clone());
            });
            let se = Rc::clone(&s_enter);
            let pne = pn_enter.clone();
            let ce = Rc::clone(&c_enter);
            let _ = tb.add_handler_with(
                InputElement::key_down_event(),
                move |_, e| {
                    if e.key == Key::Return {
                        let next_val = draft.get_untracked();
                        if !next_val.trim().is_empty() && next_val != "*VARIES*" {
                            ce.set(true);
                            let tf = se.prop_type_filter.get_untracked();
                            if let Ok(mut ctrl) = se.controller.try_borrow_mut() {
                                ctrl.apply_selected_property_filtered(&pne, &next_val, Some(&tf));
                            }
                            se.refresh();
                            e.set_handled(true);
                        }
                    }
                },
                RoutingStrategies::TUNNEL,
                false,
            );
            let sb = Rc::clone(&s_blur);
            let pnb = pn_blur.clone();
            let ib = init_blur.clone();
            let cb = Rc::clone(&c_blur);
            let _ = tb.add_handler(InputElement::lost_focus_event(), move |_, _| {
                if cb.get() {
                    return;
                }
                let next_val = draft.get_untracked();
                if next_val != ib && !next_val.trim().is_empty() && next_val != "*VARIES*" {
                    let tf = sb.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = sb.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered(&pnb, &next_val, Some(&tf));
                    }
                    sb.refresh();
                }
            });
        })
        .into()
}

fn build_property_value_editor(
    row: &PropertyRow,
    primary_argb: u32,
    layer_colors: &BTreeMap<String, u32>,
    linetypes: &[String],
    state: Rc<StudioAppState>,
) -> Element {
    if !row.writable {
        return text_block()
            .text(row.value.clone())
            .font_size(11.0)
            .foreground(Some(brush_text_muted()))
            .vertical_alignment(VerticalAlignment::Center)
            .margin(Thickness::new(4.0, 0.0, 0.0, 0.0))
            .into();
    }

    match row.property.as_str() {
        "Color" => {
            let s_cp = Rc::clone(&state);
            let sw_argb = if row.value == "ByLayer" || row.value == "ByBlock" {
                primary_argb
            } else if let Some(hex) = row.value.strip_prefix('#') {
                u32::from_str_radix(hex, 16)
                    .map(|rgb| 0xFF00_0000 | rgb)
                    .unwrap_or(primary_argb)
            } else {
                primary_argb
            };
            let color_fly = MenuFlyout::new();
            color_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for (lbl, val_str) in [
                ("ByLayer", "ByLayer"),
                ("ByBlock", "ByBlock"),
                ("Red (ACI 1)", "1"),
                ("Yellow (ACI 2)", "2"),
                ("Green (ACI 3)", "3"),
                ("Cyan (ACI 4)", "4"),
                ("Blue (ACI 5)", "5"),
                ("Magenta (ACI 6)", "6"),
                ("White (ACI 7)", "7"),
                ("Dark Gray (ACI 8)", "8"),
                ("Light Gray (ACI 9)", "9"),
            ] {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(lbl)
                    || row.value.eq_ignore_ascii_case(val_str);
                mi.set_header(Some(Rc::new(format!(
                    "{} {lbl}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_c = Rc::clone(&state);
                let v_c = val_str.to_string();
                mi.click(move |_, _| {
                    let tf = s_c.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_c.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered("Color", &v_c, Some(&tf));
                    }
                    s_c.refresh();
                });
                color_fly.items().add(Some(Control::boxed(mi)));
            }
            grid()
                .column_definitions("*,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .child(prop_flyout_value_btn(
                            row.value.clone(),
                            Some(sw_argb),
                            color_fly,
                        )),
                )
                .child(
                    border()
                        .grid_column(1)
                        .margin(Thickness::new(3.0, 0.0, 0.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(cad_color_picker(sw_argb, move |r, g, b| {
                            let tf = s_cp.prop_type_filter.get_untracked();
                            if let Ok(mut ctrl) = s_cp.controller.try_borrow_mut() {
                                ctrl.apply_selected_color_rgb_filtered(r, g, b, Some(&tf));
                            }
                            s_cp.refresh();
                        })),
                )
                .into()
        }
        "Layer" => {
            let fly = MenuFlyout::new();
            fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for lname in layer_colors.keys() {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(lname);
                mi.set_header(Some(Rc::new(format!(
                    "{} {lname}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_l = Rc::clone(&state);
                let target_l = lname.clone();
                mi.click(move |_, _| {
                    let tf = s_l.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_l.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered("Layer", &target_l, Some(&tf));
                    }
                    s_l.refresh();
                });
                fly.items().add(Some(Control::boxed(mi)));
            }
            let sw = layer_colors.get(&row.value).copied();
            prop_flyout_value_btn(row.value.clone(), sw, fly)
        }
        "Linetype" => {
            let fly = MenuFlyout::new();
            fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for lt in linetypes {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(lt);
                let glyph = match lt.to_ascii_uppercase().as_str() {
                    "DASHED" | "DASHED2" => "-- --",
                    "CENTER" | "CENTER2" => "--- -",
                    "HIDDEN" | "HIDDEN2" => "- - -",
                    "PHANTOM" => "-- - -",
                    "DOT" | "DOTTED" => "· · ·",
                    "BYLAYER" | "BYBLOCK" => "     ",
                    _ => "-----",
                };
                mi.set_header(Some(Rc::new(format!(
                    "{} {glyph}  {lt}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_lt = Rc::clone(&state);
                let target_lt = lt.clone();
                mi.click(move |_, _| {
                    let tf = s_lt.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_lt.controller.try_borrow_mut() {
                        ctrl.apply_selected_linetype_filtered(&target_lt, Some(&tf));
                    }
                    s_lt.refresh();
                });
                fly.items().add(Some(Control::boxed(mi)));
            }
            prop_flyout_value_btn(row.value.clone(), None, fly)
        }
        "Lineweight" => {
            let fly = MenuFlyout::new();
            fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for &(lbl, raw_lw) in StudioController::all_lineweight_options() {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(lbl);
                let bar = if raw_lw <= 0 {
                    "--"
                } else if raw_lw <= 25 {
                    "——"
                } else if raw_lw <= 50 {
                    "▪▪"
                } else {
                    "■■"
                };
                mi.set_header(Some(Rc::new(format!(
                    "{} {bar}  {lbl}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_lw = Rc::clone(&state);
                mi.click(move |_, _| {
                    let tf = s_lw.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_lw.controller.try_borrow_mut() {
                        ctrl.apply_selected_lineweight_filtered(raw_lw, Some(&tf));
                    }
                    s_lw.refresh();
                });
                fly.items().add(Some(Control::boxed(mi)));
            }
            prop_flyout_value_btn(row.value.clone(), None, fly)
        }
        "Transparency" => {
            let fly = MenuFlyout::new();
            fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for opt in ["ByLayer", "0%", "15%", "30%", "50%", "70%", "90%"] {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(opt);
                mi.set_header(Some(Rc::new(format!(
                    "{} {opt}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_tr = Rc::clone(&state);
                mi.click(move |_, _| {
                    let tf = s_tr.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_tr.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered("Transparency", opt, Some(&tf));
                    }
                    s_tr.refresh();
                });
                fly.items().add(Some(Control::boxed(mi)));
            }
            prop_flyout_value_btn(row.value.clone(), None, fly)
        }
        "PatternName" => {
            let fly = MenuFlyout::new();
            fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for pat in ["ANSI31", "SOLID", "ANSI37", "CROSS", "DOTS", "DASH", "LINE", "NET", "BRICK"] {
                let mi = MenuItem::new();
                let is_cur = row.value.eq_ignore_ascii_case(pat);
                mi.set_header(Some(Rc::new(format!(
                    "{} {pat}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_p = Rc::clone(&state);
                mi.click(move |_, _| {
                    let tf = s_p.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_p.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered("PatternName", pat, Some(&tf));
                    }
                    s_p.refresh();
                });
                fly.items().add(Some(Control::boxed(mi)));
            }
            prop_flyout_value_btn(row.value.clone(), None, fly)
        }
        "IsClosed" | "IsVisible" => {
            if row.value == "*VARIES*" {
                let fly = MenuFlyout::new();
                fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
                for (lbl, raw) in [("Yes", "true"), ("No", "false")] {
                    let mi = MenuItem::new();
                    mi.set_header(Some(Rc::new(lbl.to_string())));
                    let s_b = Rc::clone(&state);
                    let prop_c = row.property.clone();
                    mi.click(move |_, _| {
                        let tf = s_b.prop_type_filter.get_untracked();
                        if let Ok(mut ctrl) = s_b.controller.try_borrow_mut() {
                            ctrl.apply_selected_property_filtered(&prop_c, raw, Some(&tf));
                        }
                        s_b.refresh();
                    });
                    fly.items().add(Some(Control::boxed(mi)));
                }
                return prop_flyout_value_btn("*VARIES*".to_string(), None, fly);
            }
            let cur = row.value.eq_ignore_ascii_case("true") || row.value.eq_ignore_ascii_case("yes");
            let s_b = Rc::clone(&state);
            let prop_c = row.property.clone();
            let sw_sig = signal(cur);
            toggle_switch()
                .is_checked(sw_sig.two_way())
                .on_content("Yes")
                .off_content("No")
                .min_height(20.0)
                .padding(Thickness::uniform(0.0))
                .margin(Thickness::uniform(0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .font_size(10.5)
                .on_is_checked_changed(move |_| {
                    let next = sw_sig.get_untracked();
                    let tf = s_b.prop_type_filter.get_untracked();
                    if let Ok(mut ctrl) = s_b.controller.try_borrow_mut() {
                        ctrl.apply_selected_property_filtered(
                            &prop_c,
                            if next { "true" } else { "false" },
                            Some(&tf),
                        );
                    }
                    s_b.refresh();
                })
                .into()
        }
        _ => build_inline_text_editor(row.property.clone(), row.value.clone(), state),
    }
}

fn build_properties_palette(state: Rc<StudioAppState>) -> Element {
    let s_hdr = Rc::clone(&state);
    let s_body = Rc::clone(&state);
    let s_foot = Rc::clone(&state);

    // 1. Compact CAD Selection Type Filter Header + Icon Actions (All, QSelect, Clear)
    let header_bar = border()
        .grid_row(0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .child(dynamic(move || -> Element {
            let _ = s_hdr.rev.get();
            let active_tf = s_hdr.prop_type_filter.get();
            let (sel_count, type_counts) = {
                let ctrl = s_hdr.controller.borrow();
                (
                    ctrl.active_doc().studio.selection.len(),
                    ctrl.selected_type_counts(),
                )
            };

            let type_fly = MenuFlyout::new();
            type_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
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
                "No selection".to_string()
            } else if active_tf.eq_ignore_ascii_case("all") {
                if type_counts.len() == 1 {
                    format!("{} ({sel_count})", type_counts[0].0)
                } else {
                    format!("All ({sel_count})")
                }
            } else {
                let cnt = type_counts
                    .iter()
                    .find(|(t, _)| t.eq_ignore_ascii_case(&active_tf))
                    .map(|(_, c)| *c)
                    .unwrap_or(sel_count);
                format!("{active_tf} ({cnt})")
            };

            let s_all = Rc::clone(&s_hdr);
            let s_qsel = Rc::clone(&s_hdr);
            let s_qp_btn = Rc::clone(&s_hdr);
            let s_clr = Rc::clone(&s_hdr);
            let qp_active = s_hdr.quick_props_enabled.get();
            grid()
                .column_definitions("*,Auto,Auto,Auto,Auto")
                .child(
                    button()
                        .grid_column(0)
                        .height(26.0)
                        .min_height(0.0)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Stretch)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .padding(Thickness::new(8.0, 0.0, 8.0, 0.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(type_fly.upcast()))
                        .child(
                            grid()
                                .column_definitions("*,Auto")
                                .child(
                                    text_block()
                                        .grid_column(0)
                                        .text(type_label)
                                        .font_size(11.0)
                                        .foreground(Some(if sel_count > 0 {
                                            brush_text_accent()
                                        } else {
                                            brush_text_bright()
                                        }))
                                        .vertical_alignment(VerticalAlignment::Center),
                                )
                                .child(
                                    text_block()
                                        .grid_column(1)
                                        .text("▼")
                                        .font_size(10.0)
                                        .foreground(Some(brush_text_muted()))
                                        .vertical_alignment(VerticalAlignment::Center),
                                ),
                        ),
                )
                .child(
                    button()
                        .grid_column(1)
                        .width(26.0)
                        .height(26.0)
                        .min_height(0.0)
                        .margin(Thickness::new(4.0, 0.0, 0.0, 0.0))
                        .padding(Thickness::uniform(0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class(if qp_active { "cad-accent-btn" } else { "cad-chrome-btn" })
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(Rc::new("Toggle Quick Properties Card (Ctrl+Shift+P)".to_string()) as BoxedValue))
                        .on_click(move |_| {
                            s_qp_btn.quick_props_enabled.update(|v| *v = !*v);
                            s_qp_btn.refresh();
                        })
                        .child(
                            text_block()
                                .text("QP")
                                .font_size(9.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(if qp_active {
                                    brush_text_bright()
                                } else {
                                    brush_text_muted()
                                })),
                        ),
                )
                .child(
                    button()
                        .grid_column(2)
                        .width(26.0)
                        .height(26.0)
                        .min_height(0.0)
                        .margin(Thickness::new(3.0, 0.0, 0.0, 0.0))
                        .padding(Thickness::uniform(0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(Rc::new("Select All (Ctrl+A)".to_string()) as BoxedValue))
                        .on_click(move |_| {
                            if let Ok(mut ctrl) = s_all.controller.try_borrow_mut() {
                                ctrl.dispatch_catalog_target("SELECTALL", "");
                            }
                            s_all.refresh();
                        })
                        .child(
                            text_block()
                                .text("All")
                                .font_size(9.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    button()
                        .grid_column(3)
                        .width(26.0)
                        .height(26.0)
                        .min_height(0.0)
                        .margin(Thickness::new(3.0, 0.0, 0.0, 0.0))
                        .padding(Thickness::uniform(0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(Rc::new("Quick Select Filter (QSELECT)".to_string()) as BoxedValue))
                        .on_click(move |_| {
                            s_qsel.modal.set(StudioModal::QuickSelect);
                        })
                        .child(
                            text_block()
                                .text("QS")
                                .font_size(9.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_accent())),
                        ),
                )
                .child(
                    button()
                        .grid_column(4)
                        .width(26.0)
                        .height(26.0)
                        .min_height(0.0)
                        .margin(Thickness::new(3.0, 0.0, 0.0, 0.0))
                        .padding(Thickness::uniform(0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .tool_tip_tip(Some(Rc::new("Clear Selection (Esc)".to_string()) as BoxedValue))
                        .on_click(move |_| {
                            if let Ok(mut ctrl) = s_clr.controller.try_borrow_mut() {
                                ctrl.active_doc_mut().studio.selection.clear();
                            }
                            s_clr.prop_type_filter.set("All".to_string());
                            s_clr.refresh();
                        })
                        .child(
                            text_block()
                                .text("×")
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_muted())),
                        ),
                )
                .into()
        }));

    // 2. Categorized Accordion Property Inspector Body
    let inspector_body = border().grid_row(1).child(dynamic(move || -> Element {
        let _ = s_body.rev.get();
        let active_tf = s_body.prop_type_filter.get();
        let qp_on = s_body.quick_props_enabled.get();
        let (sel_count, prop_rows, primary_argb, layer_colors, linetypes, doc_summary, proj, backend, layout, layouts, zoom, aids) = {
            let ctrl = s_body.controller.borrow();
            let doc = ctrl.active_doc();
            let lmap: BTreeMap<String, u32> = ctrl
                .layer_rows("")
                .into_iter()
                .map(|l| (l.name, l.color_argb))
                .collect();
            (
                doc.studio.selection.len(),
                ctrl.selected_property_rows_filtered(Some(&active_tf)),
                ctrl.selected_primary_color_argb(),
                lmap,
                ctrl.all_linetype_names(),
                ctrl.drawing_summary_rows(),
                ctrl.viewport_projection,
                ctrl.render_backend,
                doc.active_layout.clone(),
                doc.studio.layouts(),
                doc.viewport.zoom,
                ctrl.aids.clone(),
            )
        };

        let mut sections = stack_panel().spacing(2.0);

        if sel_count == 0 {
            // --- Section A: Drawing Summary ---
            let mut gen_rows = stack_panel().spacing(0.0);
            for (idx, (k, v)) in doc_summary.into_iter().take(7).enumerate() {
                let val_el: Element = if k == "Layout" {
                    let fly = MenuFlyout::new();
                    fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
                    for l_name in &layouts {
                        let mi = MenuItem::new();
                        let is_c = l_name.eq_ignore_ascii_case(&layout);
                        mi.set_header(Some(Rc::new(format!(
                            "{} {l_name}",
                            if is_c { "●" } else { "○" }
                        ))));
                        let s_l = Rc::clone(&s_body);
                        let target = l_name.clone();
                        mi.click(move |_, _| {
                            s_l.controller.borrow_mut().set_active_layout(target.clone());
                            s_l.refresh();
                        });
                        fly.items().add(Some(Control::boxed(mi)));
                    }
                    prop_flyout_value_btn(v, None, fly)
                } else {
                    text_block()
                        .text(v)
                        .font_size(11.0)
                        .foreground(Some(brush_text_bright()))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(4.0, 0.0, 0.0, 0.0))
                        .into()
                };
                gen_rows = gen_rows.child(prop_grid_row(
                    &k,
                    idx,
                    k == "Layout",
                    val_el,
                    Rc::clone(&s_body),
                ));
            }
            sections = sections.child(prop_section_expander(
                "Drawing",
                None,
                gen_rows.into(),
                Rc::clone(&s_body),
            ));

            // --- Section B: Live View & Renderer ---
            let proj_fly = MenuFlyout::new();
            proj_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for m in [
                ViewportProjectionMode::Top2D,
                ViewportProjectionMode::Isometric,
                ViewportProjectionMode::Perspective,
            ] {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(format!(
                    "{} {}",
                    if proj == m { "●" } else { "○" },
                    m.label()
                ))));
                let s_p = Rc::clone(&s_body);
                mi.click(move |_, _| {
                    s_p.controller.borrow_mut().set_viewport_projection(m);
                    s_p.refresh();
                });
                proj_fly.items().add(Some(Control::boxed(mi)));
            }

            let ren_fly = MenuFlyout::new();
            ren_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for m in [
                RenderBackendMode::FerroVector,
                RenderBackendMode::ProGpuRaster,
                RenderBackendMode::SkiaRaster,
                RenderBackendMode::SvgPreview,
            ] {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(format!(
                    "{} {}",
                    if backend == m { "●" } else { "○" },
                    m.label()
                ))));
                let s_r = Rc::clone(&s_body);
                mi.click(move |_, _| {
                    s_r.controller.borrow_mut().render_backend = m;
                    s_r.refresh();
                });
                ren_fly.items().add(Some(Control::boxed(mi)));
            }

            let s_fit = Rc::clone(&s_body);
            let zoom_row = grid()
                .column_definitions("*,Auto")
                .child(
                    text_block()
                        .grid_column(0)
                        .text(format!("{:.2}×", zoom))
                        .font_size(11.0)
                        .foreground(Some(brush_text_bright()))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(4.0, 0.0, 0.0, 0.0)),
                )
                .child(
                    border()
                        .grid_column(1)
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(
                            chrome_btn("Extents", move || {
                                s_fit.controller.borrow_mut().zoom_extents();
                                s_fit.refresh();
                            })
                            .height(21.0)
                            .padding(Thickness::new(7.0, 0.0, 7.0, 0.0)),
                        ),
                );

            let view_rows = stack_panel()
                .spacing(0.0)
                .child(prop_grid_row(
                    "Projection",
                    0,
                    true,
                    prop_flyout_value_btn(proj.label().to_string(), None, proj_fly),
                    Rc::clone(&s_body),
                ))
                .child(prop_grid_row(
                    "Visual Style",
                    1,
                    true,
                    prop_flyout_value_btn(backend.label().to_string(), None, ren_fly),
                    Rc::clone(&s_body),
                ))
                .child(prop_grid_row(
                    "Zoom",
                    2,
                    true,
                    zoom_row.into(),
                    Rc::clone(&s_body),
                ));
            sections = sections.child(prop_section_expander(
                "View",
                None,
                view_rows.into(),
                Rc::clone(&s_body),
            ));

            // --- Section C: Live Drafting Aids Toggles ---
            let mut aid_rows = stack_panel().spacing(0.0);
            type AidToggleEntry<'a> = (&'a str, bool, fn(&mut StudioController, bool));
            let aid_specs: [AidToggleEntry<'_>; 6] = [
                ("Display Grid (F7)", aids.grid, |c, v| c.aids.grid = v),
                ("Snap Mode (F9)", aids.snap, |c, v| c.aids.snap = v),
                ("Ortho Mode (F8)", aids.ortho, |c, v| {
                    c.aids.ortho = v;
                    if v {
                        c.aids.polar = false;
                    }
                }),
                ("Polar Tracking (F10)", aids.polar, |c, v| {
                    c.aids.polar = v;
                    if v {
                        c.aids.ortho = false;
                    }
                }),
                ("Object Snap (F3)", aids.osnap, |c, v| c.aids.osnap = v),
                ("Lineweight (LWT)", aids.lineweight_display, |c, v| {
                    c.aids.lineweight_display = v
                }),
            ];
            for (idx, (lbl, cur_val, setter)) in aid_specs.into_iter().enumerate() {
                let sig = signal(cur_val);
                let s_a = Rc::clone(&s_body);
                let sw: Element = toggle_switch()
                    .is_checked(sig.two_way())
                    .on_content("On")
                    .off_content("Off")
                    .min_height(20.0)
                    .padding(Thickness::uniform(0.0))
                    .margin(Thickness::uniform(0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .font_size(10.5)
                    .on_is_checked_changed(move |_| {
                        let next = sig.get_untracked();
                        if let Ok(mut ctrl) = s_a.controller.try_borrow_mut() {
                            setter(&mut ctrl, next);
                        }
                        s_a.refresh();
                    })
                    .into();
                aid_rows = aid_rows.child(prop_grid_row(lbl, idx, true, sw, Rc::clone(&s_body)));
            }
            // Quick Properties floating card toggle
            {
                let sig_qp = signal(qp_on);
                let s_qp = Rc::clone(&s_body);
                let sw_qp: Element = toggle_switch()
                    .is_checked(sig_qp.two_way())
                    .on_content("On")
                    .off_content("Off")
                    .min_height(20.0)
                    .padding(Thickness::uniform(0.0))
                    .margin(Thickness::uniform(0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .font_size(10.5)
                    .on_is_checked_changed(move |_| {
                        s_qp.quick_props_enabled.set(sig_qp.get_untracked());
                        s_qp.refresh();
                    })
                    .into();
                aid_rows = aid_rows.child(prop_grid_row(
                    "Quick Properties",
                    6,
                    true,
                    sw_qp,
                    Rc::clone(&s_body),
                ));
            }
            sections = sections.child(prop_section_expander(
                "Drafting Aids",
                None,
                aid_rows.into(),
                Rc::clone(&s_body),
            ));
        } else {
            // Categorized Entity Properties (`General`, `Geometry`, `Text`, `Pattern`, `Block / Dim`, `Misc`)
            let mut grouped: BTreeMap<String, Vec<PropertyRow>> = BTreeMap::new();
            for r in prop_rows {
                grouped.entry(r.category.clone()).or_default().push(r);
            }
            let order = ["General", "Geometry", "Text", "Pattern", "Block / Dim", "Misc"];
            for cat in order {
                if let Some(cat_rows) = grouped.remove(cat) {
                    let cnt = cat_rows.len();
                    let mut stack = stack_panel().spacing(0.0);
                    for (idx, r) in cat_rows.iter().enumerate() {
                        let editor = build_property_value_editor(
                            r,
                            primary_argb,
                            &layer_colors,
                            &linetypes,
                            Rc::clone(&s_body),
                        );
                        stack = stack.child(prop_grid_row(
                            &r.property,
                            idx,
                            r.writable,
                            editor,
                            Rc::clone(&s_body),
                        ));
                    }
                    sections = sections.child(prop_section_expander(
                        cat,
                        Some(format!("{cnt}")),
                        stack.into(),
                        Rc::clone(&s_body),
                    ));
                }
            }
            for (cat, cat_rows) in grouped {
                let cnt = cat_rows.len();
                let mut stack = stack_panel().spacing(0.0);
                for (idx, r) in cat_rows.iter().enumerate() {
                    let editor = build_property_value_editor(
                        r,
                        primary_argb,
                        &layer_colors,
                        &linetypes,
                        Rc::clone(&s_body),
                    );
                    stack = stack.child(prop_grid_row(
                        &r.property,
                        idx,
                        r.writable,
                        editor,
                        Rc::clone(&s_body),
                    ));
                }
                sections = sections.child(prop_section_expander(
                    &cat,
                    Some(format!("{cnt}")),
                    stack.into(),
                    Rc::clone(&s_body),
                ));
            }
        }

        scroll_viewer().child(sections).into()
    }));

    // 3. Classic CAD Bottom Property Description Footer
    let footer = border()
        .grid_row(2)
        .margin(Thickness::new(0.0, 6.0, 0.0, 0.0))
        .background(Some(brush_bg_card()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .padding(Thickness::new(8.0, 5.0, 8.0, 6.0))
        .child(dynamic(move || -> Element {
            let _ = s_foot.rev.get();
            let (sel_count, agg_len, agg_area) = {
                let c = s_foot.controller.borrow();
                let (l, a) = c.selection_aggregate_metrics();
                (c.active_doc().studio.selection.len(), l, a)
            };
            let raw_name = s_foot.selected_prop_name.get();
            let (title, desc) = if sel_count > 0 && raw_name == "Drawing" {
                (
                    if agg_area > 1e-4 {
                        format!("Selection ({sel_count}) · ΣLen={agg_len:.2} · ΣArea={agg_area:.2}")
                    } else if agg_len > 1e-4 {
                        format!("Selection ({sel_count}) · ΣLen={agg_len:.2}")
                    } else {
                        format!("Selection ({sel_count})")
                    },
                    "Edit any property above to update the selected CAD object(s). Numeric fields support math expressions (e.g. 25*2).",
                )
            } else {
                let d = StudioController::property_description(&raw_name);
                (raw_name, d)
            };
            stack_panel()
                .spacing(2.0)
                .child(
                    text_block()
                        .text(title)
                        .font_size(10.5)
                        .foreground(Some(brush_text_accent())),
                )
                .child(
                    text_block()
                        .text(desc)
                        .font_size(10.0)
                        .text_wrapping(ferroui_base::media::TextWrapping::Wrap)
                        .foreground(Some(brush_text_muted())),
                )
                .into()
        }));

    grid()
        .row_definitions("Auto,*,Auto")
        .child(header_bar)
        .child(inspector_body)
        .child(footer)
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
    let s_ren = Rc::clone(&state);
    let s_iso = Rc::clone(&state);
    let s_uniso = Rc::clone(&state);
    let s_flt = Rc::clone(&state);
    let s_st = Rc::clone(&state);
    let s_cur = Rc::clone(&state);
    let s_del = Rc::clone(&state);
    let s_style = Rc::clone(&state);
    let s_presets = Rc::clone(&state);
    let s_grid = Rc::clone(&state);
    let s_foot = Rc::clone(&state);

    let sel_cur = selected_layer;
    let sel_del = selected_layer;
    let sel_ren = selected_layer;
    let sel_style = selected_layer;

    // Persistent compact single-row toolbar + new/rename/filter inputs (mounted outside dynamic!)
    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(
            wrap_panel()
                .item_spacing(3.0)
                .line_spacing(3.0)
                .child(chrome_btn("Current", move || {
                    let name = sel_cur.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_cur.controller.try_borrow_mut() {
                            ctrl.set_current_layer(&name);
                        }
                        s_cur.refresh();
                    }
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0)))
                .child(chrome_btn("Iso", move || {
                    if let Ok(mut ctrl) = s_iso.controller.try_borrow_mut() {
                        ctrl.isolate_selected_layers();
                    }
                    s_iso.refresh();
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0)))
                .child(chrome_btn("Uniso", move || {
                    if let Ok(mut ctrl) = s_uniso.controller.try_borrow_mut() {
                        ctrl.unisolate_layers();
                    }
                    s_uniso.refresh();
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0)))
                .child(chrome_btn("Del", move || {
                    let name = sel_del.get_untracked();
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_del.controller.try_borrow_mut() {
                            ctrl.delete_layer(&name);
                        }
                        s_del.refresh();
                    }
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0)))
                .child(chrome_btn("Filters", move || {
                    s_flt.modal.set(StudioModal::LayerFilters);
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0)))
                .child(chrome_btn("States", move || {
                    s_st.modal.set(StudioModal::LayerStateTransfer);
                }).padding(Thickness::new(6.0, 2.0, 6.0, 2.0))),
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
        .child(
            grid()
                .column_definitions("*,Auto")
                .child(
                    border()
                        .grid_column(0)
                        .margin(Thickness::new(0.0, 0.0, 4.0, 0.0))
                        .child(
                            text_box()
                                .placeholder_text("Rename selected layer to…")
                                .height(24.0)
                                .font_size(11.0)
                                .text(state.layer_rename_input.two_way()),
                        ),
                )
                .child(border().grid_column(1).child(chrome_btn("Rename", move || {
                    let old_name = sel_ren.get_untracked();
                    let next_name = s_ren.layer_rename_input.get_untracked();
                    if !old_name.is_empty() && !next_name.trim().is_empty() {
                        let ok = s_ren
                            .controller
                            .try_borrow_mut()
                            .map(|mut ctrl| ctrl.rename_layer(&old_name, next_name.trim()))
                            .unwrap_or(false);
                        if ok {
                            sel_ren.set(next_name.trim().to_string());
                            s_ren.layer_rename_input.set(String::new());
                        }
                        s_ren.refresh();
                    }
                }))),
        )
        .child(
            wrap_panel()
                .item_spacing(3.0)
                .line_spacing(3.0)
                .child({
                    let s_on = Rc::clone(&state);
                    chrome_btn("All On", move || s_on.execute_command("LAYON"))
                })
                .child({
                    let s_thw = Rc::clone(&state);
                    chrome_btn("Thaw All", move || s_thw.execute_command("LAYTHW"))
                })
                .child({
                    let s_ulk = Rc::clone(&state);
                    chrome_btn("Unlock All", move || s_ulk.execute_command("LAYULK"))
                }),
        )
        .child(dynamic(move || -> Element {
            let cur_preset = s_presets.layer_filter_preset.get();
            let inverted = s_presets.layer_invert_filter.get();
            let mut row = wrap_panel().item_spacing(3.0).line_spacing(3.0);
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
            let s_inv = Rc::clone(&s_presets);
            row = row.child(
                button()
                    .height(21.0)
                    .padding(Thickness::new(6.0, 1.0, 6.0, 1.0))
                    .class(if inverted { "cad-accent-btn" } else { "cad-chrome-btn" })
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new("Invert Layer Filter".to_string()) as BoxedValue))
                    .on_click(move |_| s_inv.layer_invert_filter.update(|v| *v = !*v))
                    .child(
                        text_block()
                            .text("Invert")
                            .font_size(10.0)
                            .foreground(Some(if inverted {
                                brush_text_bright()
                            } else {
                                brush_text_muted()
                            })),
                    ),
            );
            row.into()
        }));

    // Reactive selected-layer style bar showing actual live Color, Linetype, Lwt, Transparency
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
            let (cur_argb, cur_lt, cur_lwt, cur_tr, linetypes) = {
                let ctrl = s_style.controller.borrow();
                let found = ctrl
                    .layer_rows("")
                    .into_iter()
                    .find(|r| r.name.eq_ignore_ascii_case(&name));
                match found {
                    Some(r) => (
                        r.color_argb,
                        r.linetype,
                        r.lineweight,
                        format!("{}%", r.transparency),
                        ctrl.all_linetype_names(),
                    ),
                    None => (
                        0xFFE4_E8EF,
                        "Continuous".to_string(),
                        "Default".to_string(),
                        "0%".to_string(),
                        ctrl.all_linetype_names(),
                    ),
                }
            };

            let lt_fly = MenuFlyout::new();
            lt_fly.set_placement(PlacementMode::Bottom);
            for lt in linetypes {
                if lt.eq_ignore_ascii_case("ByLayer") || lt.eq_ignore_ascii_case("ByBlock") {
                    continue;
                }
                let mi = MenuItem::new();
                let is_c = lt.eq_ignore_ascii_case(&cur_lt);
                mi.set_header(Some(Rc::new(format!("{} {lt}", if is_c { "●" } else { "○" }))));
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
                let is_c = lbl.eq_ignore_ascii_case(&cur_lwt);
                mi.set_header(Some(Rc::new(format!("{} {lbl}", if is_c { "●" } else { "○" }))));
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
                let lbl = format!("{pct}%");
                let is_c = lbl == cur_tr;
                mi.set_header(Some(Rc::new(format!("{} {lbl}", if is_c { "●" } else { "○" }))));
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
                .item_spacing(4.0)
                .line_spacing(3.0)
                .child(
                    text_block()
                        .text(format!("{name}:"))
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
                        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(lt_fly.upcast()))
                        .child(
                            text_block()
                                .text(format!("{cur_lt} ▼"))
                                .font_size(10.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    button()
                        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(lw_fly.upcast()))
                        .child(
                            text_block()
                                .text(format!("{cur_lwt} ▼"))
                                .font_size(10.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    button()
                        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
                        .class("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                        .flyout(Some(tr_fly.upcast()))
                        .child(
                            text_block()
                                .text(format!("Tr {cur_tr} ▼"))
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
        let inverted = s_grid.layer_invert_filter.get();
        let rows: Vec<Rc<LayerGridRow>> = {
            let ctrl = s_grid.controller.borrow();
            let q_low = q.trim().to_ascii_lowercase();
            ctrl.layer_rows("")
                .into_iter()
                .filter(|r| {
                    let text_ok = q_low.is_empty()
                        || r.name.to_ascii_lowercase().contains(&q_low);
                    let preset_ok = match preset.as_str() {
                        "Used" => r.entity_count > 0,
                        "Unused" => r.entity_count == 0,
                        "Frozen" => r.frozen,
                        "Locked" => r.locked,
                        _ => true,
                    };
                    let combined = text_ok && preset_ok;
                    if inverted && (!q_low.is_empty() || preset != "All") {
                        !combined
                    } else {
                        combined
                    }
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

    let status_footer = border()
        .grid_row(3)
        .margin(Thickness::new(0.0, 4.0, 0.0, 0.0))
        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
        .background(Some(brush_bg_card()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .child(dynamic(move || -> Element {
            let _ = s_foot.rev.get();
            let q = s_foot.layer_filter.get();
            let preset = s_foot.layer_filter_preset.get();
            let inverted = s_foot.layer_invert_filter.get();
            let (shown, total, cur_layer) = {
                let ctrl = s_foot.controller.borrow();
                let all_layers = ctrl.layer_rows("");
                let total = all_layers.len();
                let shown = ctrl
                    .layer_rows(&q)
                    .into_iter()
                    .filter(|r| {
                        let matched = match preset.as_str() {
                            "Used" => r.entity_count > 0,
                            "Unused" => r.entity_count == 0,
                            "Frozen" => r.frozen,
                            "Locked" => r.locked,
                            _ => true,
                        };
                        if inverted && preset != "All" { !matched } else { matched }
                    })
                    .count();
                (shown, total, ctrl.active_doc().current_layer.clone())
            };
            text_block()
                .text(format!("{shown} of {total} layers displayed · Current: {cur_layer}"))
                .font_size(10.0)
                .foreground(Some(brush_text_muted()))
                .into()
        }));

    grid()
        .row_definitions("Auto,Auto,*,Auto")
        .child(toolbar)
        .child(style_bar)
        .child(grid_host)
        .child(status_footer)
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
    let s_banner = Rc::clone(&state);
    let s_sc_btn = Rc::clone(&state);
    let s_rot_btn = Rc::clone(&state);
    let s_sr_lbl = Rc::clone(&state);

    let sb_ins = selected_block;
    let sb_bedit = selected_block;
    let sb_sync = selected_block;

    let toolbar = stack_panel()
        .grid_row(0)
        .spacing(4.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .child(dynamic(move || -> Element {
            let _ = s_banner.rev.get();
            let active_blk = s_banner.controller.borrow().active_doc().studio.active_block.clone();
            let Some(blk) = active_blk else {
                return border().height(0.0).into();
            };
            let s_bs = Rc::clone(&s_banner);
            let s_bc = Rc::clone(&s_banner);
            border()
                .background(Some(theme::brush_rgb(0x1E3348)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .child(
                    wrap_panel()
                        .item_spacing(4.0)
                        .line_spacing(3.0)
                        .child(
                            text_block()
                                .text(format!("Editing Block: {blk}"))
                                .font_size(10.5)
                                .foreground(Some(brush_text_accent()))
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .child(accent_btn("Save (BSAVE)", move || s_bs.execute_command("BSAVE")))
                        .child(chrome_btn("Close", move || s_bc.execute_command("BCLOSE"))),
                )
                .into()
        }))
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
                .line_spacing(4.0)
                .child(accent_btn("Place…", move || {
                    let chosen = sb_ins.get_untracked();
                    let name = if !chosen.is_empty() {
                        chosen
                    } else {
                        s_ins
                            .controller
                            .borrow()
                            .block_rows()
                            .first()
                            .map(|b| b.name.clone())
                            .unwrap_or_default()
                    };
                    if !name.is_empty() {
                        if let Ok(mut ctrl) = s_ins.controller.try_borrow_mut() {
                            ctrl.pending_block_name = Some(name.clone());
                            ctrl.active_tool = ActiveTool::InsertBlock;
                            ctrl.tool_points.clear();
                            ctrl.log_info(format!(
                                "INSERT '{name}': click viewport to specify insertion point (Esc to cancel)."
                            ));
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
                .child(chrome_btn("Manager…", move || {
                    s_mgr.modal.set(StudioModal::BlockManagerDialog);
                })),
        )
        .child(
            text_box()
                .placeholder_text("Filter blocks by name…")
                .height(24.0)
                .font_size(11.0)
                .text(state.block_filter.two_way()),
        )
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .line_spacing(3.0)
                .child({
                    let s_sd = Rc::clone(&state);
                    chrome_btn("Scale ÷1.5", move || {
                        if let Ok(mut ctrl) = s_sd.controller.try_borrow_mut() {
                            ctrl.aids.insert_scale = (ctrl.aids.insert_scale / 1.5).max(0.05);
                        }
                        s_sd.refresh();
                    })
                })
                .child(chrome_btn("Scale ×1.5", move || {
                    if let Ok(mut ctrl) = s_sc_btn.controller.try_borrow_mut() {
                        ctrl.aids.insert_scale = (ctrl.aids.insert_scale * 1.5).min(20.0);
                    }
                    s_sc_btn.refresh();
                }))
                .child(chrome_btn("Rot +45°", move || {
                    if let Ok(mut ctrl) = s_rot_btn.controller.try_borrow_mut() {
                        ctrl.aids.insert_rotation_deg =
                            (ctrl.aids.insert_rotation_deg + 45.0) % 360.0;
                    }
                    s_rot_btn.refresh();
                }))
                .child({
                    let s_rst = Rc::clone(&state);
                    chrome_btn("1×/0°", move || {
                        if let Ok(mut ctrl) = s_rst.controller.try_borrow_mut() {
                            ctrl.aids.insert_scale = 1.0;
                            ctrl.aids.insert_rotation_deg = 0.0;
                        }
                        s_rst.refresh();
                    })
                })
                .child(dynamic(move || -> Element {
                    let _ = s_sr_lbl.rev.get();
                    let (sc, rot) = {
                        let c = s_sr_lbl.controller.borrow();
                        (c.aids.insert_scale, c.aids.insert_rotation_deg)
                    };
                    text_block()
                        .text(format!(" {sc:.2}× · {rot:.0}°"))
                        .font_size(10.0)
                        .foreground(Some(brush_text_accent()))
                        .vertical_alignment(VerticalAlignment::Center)
                        .into()
                })),
        );

    let s_prev = Rc::clone(&state);
    let sb_prev = selected_block;
    let preview_host = border()
        .grid_row(1)
        .margin(Thickness::new(0.0, 2.0, 0.0, 6.0))
        .child(dynamic(move || -> Element {
            let _ = s_prev.rev.get();
            let chosen = sb_prev.get();
            let (blk_name, segs) = {
                let ctrl = s_prev.controller.borrow();
                let target = if !chosen.is_empty() {
                    chosen
                } else {
                    ctrl.block_rows()
                        .first()
                        .map(|b| b.name.clone())
                        .unwrap_or_default()
                };
                let s = if target.is_empty() {
                    Vec::new()
                } else {
                    ctrl.block_preview_segments(&target)
                };
                (target, s)
            };
            let segments: Vec<SchematicSegment> = segs
                .into_iter()
                .map(|((x0, y0), (x1, y1))| SchematicSegment {
                    x0,
                    y0,
                    x1,
                    y1,
                    color: 0x60CDFF,
                    width: 1.35,
                })
                .collect();
            let model = SchematicModel {
                background: 0x1B2129,
                title: if blk_name.is_empty() {
                    "Block Preview".into()
                } else {
                    format!("Block Preview — {blk_name}")
                },
                nodes: Vec::new(),
                edges: Vec::new(),
                segments,
                empty_message: if blk_name.is_empty() {
                    "No user block definitions in drawing".into()
                } else {
                    format!("'{blk_name}' has no drawable 2D primitives")
                },
            };
            border().child(CadSchematicCanvas::with_model(model, 108.0)).into()
        }));

    let grid_host = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let bfilt = s_grid.block_filter.get().trim().to_ascii_lowercase();
        let rows: Vec<Rc<TableRow3>> = {
            let ctrl = s_grid.controller.borrow();
            ctrl.block_rows()
                .into_iter()
                .filter(|b| bfilt.is_empty() || b.name.to_ascii_lowercase().contains(&bfilt))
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
                GridLength::from_pixels(64.0),
            ),
            rows,
            Some(Rc::new(move |name| {
                sb_sel.set(name);
            })),
        )
    }));

    grid()
        .row_definitions("Auto,Auto,*")
        .child(toolbar)
        .child(preview_host)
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
        let mut bar = wrap_panel().item_spacing(4.0).line_spacing(4.0);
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

    // Persistent search + live scale/rotation strip (never loses focus!)
    let s_sr_lbl = Rc::clone(&state);
    let s_sr_rst = Rc::clone(&state);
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
                .line_spacing(4.0)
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
                }))
                .child(chrome_btn("Reset", move || {
                    if let Ok(mut ctrl) = s_sr_rst.controller.try_borrow_mut() {
                        ctrl.aids.insert_scale = 1.0;
                        ctrl.aids.insert_rotation_deg = 0.0;
                    }
                    s_sr_rst.refresh();
                }))
                .child(dynamic(move || -> Element {
                    let _ = s_sr_lbl.rev.get();
                    let (sc, rot) = {
                        let c = s_sr_lbl.controller.borrow();
                        (c.aids.insert_scale, c.aids.insert_rotation_deg)
                    };
                    text_block()
                        .text(format!(" {sc:.2}× · {rot:.0}°"))
                        .font_size(10.0)
                        .foreground(Some(brush_text_accent()))
                        .vertical_alignment(VerticalAlignment::Center)
                        .into()
                })),
        );

    // Visual Tool Palette Gallery with live 2D vector thumbnails on every symbol card
    let grid_host = border().grid_row(2).child(dynamic(move || -> Element {
        let _ = s_grid.rev.get();
        let disc = s_grid.symbol_discipline_filter.get();
        let q = s_grid.symbol_filter.get();
        let needle = q.trim().to_ascii_lowercase();
        struct SymbolCardData {
            id: String,
            name: String,
            disc: String,
            cat: String,
            port_count: usize,
            segs: Vec<((f64, f64), (f64, f64))>,
        }
        let (armed_id, cards): (Option<String>, Vec<SymbolCardData>) = {
            let ctrl = s_grid.controller.borrow();
            let armed = if ctrl.active_tool == ActiveTool::InsertSymbol {
                ctrl.pending_symbol_id.clone()
            } else {
                None
            };
            let list = ctrl
                .symbol_catalog_rows(&disc)
                .into_iter()
                .filter(|sym| {
                    needle.is_empty()
                        || sym.name.to_ascii_lowercase().contains(&needle)
                        || sym.category.to_ascii_lowercase().contains(&needle)
                        || sym.id.to_ascii_lowercase().contains(&needle)
                })
                .map(|sym| {
                    let segs = ctrl.symbol_preview_segments(&sym.id);
                    SymbolCardData {
                        id: sym.id,
                        name: sym.name,
                        disc: sym.discipline,
                        cat: sym.category,
                        port_count: sym.port_count,
                        segs,
                    }
                })
                .collect();
            (armed, list)
        };

        let mut outer = stack_panel().spacing(5.0);
        if let Some(ref aid) = armed_id {
            let s_can = Rc::clone(&s_grid);
            outer = outer.child(
                border()
                    .background(Some(theme::brush_rgb(0x1A3449)))
                    .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                    .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
                    .child(
                        grid()
                            .column_definitions("*,Auto")
                            .child(
                                text_block()
                                    .grid_column(0)
                                    .text(format!("Armed: {aid} — click canvas to place"))
                                    .font_size(10.0)
                                    .foreground(Some(brush_text_accent()))
                                    .vertical_alignment(VerticalAlignment::Center),
                            )
                            .child(
                                border()
                                    .grid_column(1)
                                    .child(chrome_btn("Cancel", move || {
                                        s_can.controller.borrow_mut().cancel_tool();
                                        s_can.refresh();
                                    }).height(20.0).padding(Thickness::new(6.0, 0.0, 6.0, 0.0))),
                            ),
                    ),
            );
        }

        if cards.is_empty() {
            outer = outer.child(
                text_block()
                    .text("No matching symbols in catalog.")
                    .font_size(11.0)
                    .foreground(Some(brush_text_muted()))
                    .margin(Thickness::new(4.0, 8.0, 4.0, 4.0)),
            );
            return outer.into();
        }

        let mut gallery = wrap_panel().item_spacing(6.0).line_spacing(6.0);
        for SymbolCardData {
            id: sym_id,
            name: sym_name,
            disc: sym_disc,
            cat: sym_cat,
            port_count,
            segs: raw_segs,
        } in cards
        {
            let is_armed = armed_id.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&sym_id));
            let stroke_rgb = match sym_disc.to_ascii_lowercase().as_str() {
                "p&id" => 0x60CDFF,
                "electrical" => 0xF5C26B,
                _ => 0x7EE787,
            };
            let segments: Vec<SchematicSegment> = raw_segs
                .into_iter()
                .map(|((x0, y0), (x1, y1))| SchematicSegment {
                    x0,
                    y0,
                    x1,
                    y1,
                    color: stroke_rgb,
                    width: 1.3,
                })
                .collect();
            let model = SchematicModel {
                background: 0x171C23,
                title: String::new(),
                nodes: Vec::new(),
                edges: Vec::new(),
                segments,
                empty_message: sym_disc.clone(),
            };
            let s_arm = Rc::clone(&s_grid);
            let sid_click = sym_id.clone();
            let tip = format!("{sym_name} ({sym_disc} · {sym_cat}, {port_count} ports)\nClick to arm placement tool.");
            gallery = gallery.child(
                button()
                    .width(128.0)
                    .padding(Thickness::uniform(4.0))
                    .background(Some(theme::brush_rgb(if is_armed {
                        0x1C3448
                    } else {
                        theme::COLOR_CARD
                    })))
                    .border_brush(Some(theme::brush_rgb(if is_armed {
                        theme::COLOR_ACCENT
                    } else {
                        theme::COLOR_EDGE
                    })))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                    .horizontal_content_alignment(HorizontalAlignment::Stretch)
                    .tool_tip_tip(Some(Rc::new(tip) as BoxedValue))
                    .on_click(move |_| {
                        if let Ok(mut ctrl) = s_arm.controller.try_borrow_mut() {
                            ctrl.pending_symbol_id = Some(sid_click.clone());
                            ctrl.active_tool = ActiveTool::InsertSymbol;
                            ctrl.log_info(format!("Click viewport to place symbol '{sid_click}'."));
                        }
                        s_arm.refresh();
                    })
                    .child(
                        stack_panel()
                            .spacing(3.0)
                            .child(
                                border()
                                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                                    .border_brush(Some(theme::brush_rgb(0x2B333F)))
                                    .border_thickness(Thickness::uniform(1.0))
                                    .child(CadSchematicCanvas::with_model(model, 58.0)),
                            )
                            .child(
                                text_block()
                                    .text(sym_name)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_bright())),
                            )
                            .child(
                                text_block()
                                    .text(format!("{sym_disc} · {port_count}p"))
                                    .font_size(9.5)
                                    .foreground(Some(brush_text_muted())),
                            ),
                    ),
            );
        }
        outer = outer.child(gallery);
        scroll_viewer().child(outer).into()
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
                .line_spacing(4.0)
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
                let doc = ctrl.active_doc();
                let snap = doc.studio.current_snapshot();
                let scene_items = doc.cached_scene.as_ref().map(|s| s.items.len()).unwrap_or(0);
                vec![
                    Rc::new(TableRow3 {
                        key: "doc".into(),
                        col1: "Live Scene".into(),
                        col2: "Render Items".into(),
                        col3: format!("{scene_items} drawable items"),
                    }),
                    Rc::new(TableRow3 {
                        key: "ents".into(),
                        col1: "Live Scene".into(),
                        col2: "CAD Entities".into(),
                        col3: format!("{} entities across {} layers", snap.entity_ids.len(), doc.studio.layers().len()),
                    }),
                    Rc::new(TableRow3 {
                        key: "hint".into(),
                        col1: "Topology".into(),
                        col2: "Ready".into(),
                        col3: "Click Analyze, Bridges, Cycles, or Components to run full graph analysis.".into(),
                    }),
                ]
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
        .spacing(5.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 5.0))
        .child(
            wrap_panel()
                .item_spacing(4.0)
                .line_spacing(4.0)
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
        .child({
            let s_kpi = Rc::clone(&state);
            dynamic(move || -> Element {
                let _ = s_kpi.rev.get();
                let cur_sev = sev_filter.get();
                let (tot, errs, warns, infos) = {
                    let all = s_kpi.controller.borrow().health_issue_rows("all");
                    let e = all.iter().filter(|h| h.severity.eq_ignore_ascii_case("error")).count();
                    let w = all.iter().filter(|h| h.severity.eq_ignore_ascii_case("warning")).count();
                    let i = all.len().saturating_sub(e + w);
                    (all.len(), e, w, i)
                };
                let mut pills = wrap_panel().item_spacing(4.0).line_spacing(4.0);
                for (k, lbl) in [
                    ("all", format!("All ({tot})")),
                    ("error", format!("Errors ({errs})")),
                    ("warn", format!("Warnings ({warns})")),
                    ("info", format!("Info ({infos})")),
                ] {
                    if cur_sev == k {
                        pills = pills.child(accent_btn(&lbl, move || sev_filter.set(k.into())));
                    } else {
                        pills = pills.child(chrome_btn(&lbl, move || sev_filter.set(k.into())));
                    }
                }
                pills.into()
            })
        });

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
