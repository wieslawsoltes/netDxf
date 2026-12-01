use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::grids::{build_table3_treedatagrid, flatten_json_to_table_rows, TableRow3};
use crate::state::{
    brush_accent, brush_bg_card, brush_border, brush_text_accent, brush_text_bright,
    brush_text_muted, brush_text_primary, format_linear_units, solid_brush, StudioAppState,
    StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{CornerRadius, Thickness};
use ferroui_cad_controls::theme;
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::StudioCommandCatalog;
use std::path::Path;
use std::rc::Rc;

/// Builds the Modal Overlay host for Open/Save/Export, Ctrl+K Search, Sample Picker,
/// Drafting Settings (all 9 OSNAP modes), Hatch Settings, Layer State LAS Transfer,
/// UI Workspace Transfer, Block & Attribute Manager, Command Text Window, and Help.
pub fn build_modal_overlay(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let modal = s_dyn.modal.get();
        if modal == StudioModal::None {
            return stack_panel().into();
        }
        let (title, body) = match modal {
            StudioModal::OpenFile => ("Open DXF / DWG / SHX Font", build_open_dialog(Rc::clone(&s_dyn))),
            StudioModal::SaveFile => ("Save / Export Drawing", build_save_dialog(Rc::clone(&s_dyn))),
            StudioModal::CommandSearch => ("Search Commands (Ctrl+K)", build_command_search(Rc::clone(&s_dyn))),
            StudioModal::SamplePicker => ("Open Built-in Sample", build_sample_picker(Rc::clone(&s_dyn))),
            StudioModal::DraftingSettings => ("Drafting & 9-Mode OSNAP Settings", build_settings_dialog(Rc::clone(&s_dyn))),
            StudioModal::HatchSettings => ("Hatch Pattern & Properties", build_hatch_dialog(Rc::clone(&s_dyn))),
            StudioModal::LayerStateTransfer => ("Layer States & LAS Transfer", build_las_dialog(Rc::clone(&s_dyn))),
            StudioModal::LayerFilters => ("Layer Filters & Isolation", build_layer_filters_dialog(Rc::clone(&s_dyn))),
            StudioModal::LinetypeManager => ("Linetype Manager", build_linetype_manager_dialog(Rc::clone(&s_dyn))),
            StudioModal::TextStyleManager => ("Text Style Manager", build_text_style_manager_dialog(Rc::clone(&s_dyn))),
            StudioModal::AnnotationScale => ("Model Annotation & Linetype Scale", build_annotation_scale_dialog(Rc::clone(&s_dyn))),
            StudioModal::WorkspaceTransfer => ("UI Workspaces JSON Transfer", build_workspace_transfer_dialog(Rc::clone(&s_dyn))),
            StudioModal::BlockManagerDialog => ("Block & Attribute Manager (BATTMAN / EATTEDIT)", build_block_manager_dialog(Rc::clone(&s_dyn))),
            StudioModal::CommandTextWindow => ("Command History Text Window (Ctrl+F2)", build_command_text_window(Rc::clone(&s_dyn))),
            StudioModal::QuickSelect => ("Quick Select Filter (QSELECT)", build_quick_select_dialog(Rc::clone(&s_dyn))),
            StudioModal::DrawingUnits => ("Drawing Units & Precision (UNITS)", build_drawing_units_dialog(Rc::clone(&s_dyn))),
            StudioModal::DimensionStyleManager => ("Dimension Style Manager (DIMSTYLE)", build_dimstyle_dialog(Rc::clone(&s_dyn))),
            StudioModal::PageSetup => ("Plot & Page Setup Manager (PAGESETUP)", build_page_setup_dialog(Rc::clone(&s_dyn))),
            StudioModal::RenameLayout => ("Rename Paper Space Layout", build_rename_layout_dialog(Rc::clone(&s_dyn))),
            StudioModal::ScriptRunner => ("CAD Script Runner (.scr)", build_script_runner_dialog(Rc::clone(&s_dyn))),
            StudioModal::SystemVariables => ("System Variables Inspector (SETVAR / SYSVDLG)", build_sysvars_dialog(Rc::clone(&s_dyn))),
            StudioModal::DrawingProperties => ("Drawing Properties & Statistics (DWGPROPS)", build_dwgprops_dialog(Rc::clone(&s_dyn))),
            StudioModal::Help => ("Shadow CAD Studio — Shortcuts & Help", build_help_dialog()),
            StudioModal::None => unreachable!(),
        };

        let s_close = Rc::clone(&s_dyn);
        let s_backdrop = Rc::clone(&s_dyn);
        border()
            .background(Some(solid_brush(0xA4, 0x10, 0x16, 0x20)))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .with(move |b| {
                let sb = Rc::clone(&s_backdrop);
                let _ = b.add_handler(InputElement::pointer_pressed_event(), move |_, e| {
                    sb.modal.set(StudioModal::None);
                    e.set_handled(true);
                });
            })
            .child(
                border()
                    .width(600.0)
                    .max_height(620.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .background(Some(theme::brush_rgb(theme::COLOR_DIALOG_BG)))
                    .border_brush(Some(theme::brush_rgb(theme::COLOR_DIALOG_BORDER)))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_OVERLAY))
                    .with(|card| {
                        let _ = card.add_handler(InputElement::pointer_pressed_event(), |_, e| {
                            e.set_handled(true);
                        });
                    })
                    .child(
                        grid()
                            .row_definitions("Auto,*")
                            .child(
                                border()
                                    .grid_row(0)
                                    .background(Some(theme::brush_rgb(theme::COLOR_DIALOG_HEADER)))
                                    .border_brush(Some(brush_border()))
                                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                                    .corner_radius(CornerRadius::new(
                                        theme::RADIUS_OVERLAY,
                                        theme::RADIUS_OVERLAY,
                                        0.0,
                                        0.0,
                                    ))
                                    .padding(Thickness::new(14.0, 8.0, 10.0, 8.0))
                                    .child(
                                        grid()
                                            .column_definitions("*,Auto,Auto")
                                            .child(
                                                text_block()
                                                    .grid_column(0)
                                                    .text(title)
                                                    .font_size(14.0)
                                                    .foreground(Some(brush_text_accent()))
                                                    .vertical_alignment(VerticalAlignment::Center),
                                            )
                                            .child(
                                                text_block()
                                                    .grid_column(1)
                                                    .text("Esc")
                                                    .font_size(10.0)
                                                    .foreground(Some(brush_text_muted()))
                                                    .vertical_alignment(VerticalAlignment::Center)
                                                    .margin(Thickness::new(0.0, 0.0, 8.0, 0.0)),
                                            )
                                            .child(
                                                chrome_btn("× Close", move || {
                                                    s_close.modal.set(StudioModal::None);
                                                })
                                                .grid_column(2),
                                            ),
                                    ),
                            )
                            .child(
                                scroll_viewer()
                                    .grid_row(1)
                                    .padding(Thickness::uniform(12.0))
                                    .child(body),
                            ),
                    ),
            )
            .into()
    })
}

fn build_open_dialog(state: Rc<StudioAppState>) -> Element {
    let s_browse = Rc::clone(&state);
    let s_open = Rc::clone(&state);
    let s_font = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Select a drawing (.dxf, .dwg) or SHX font using the native OS file dialog, or enter a direct path:")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.file_path_input.two_way()))
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(accent_btn("Browse Files…", move || {
                    s_browse.modal.set(StudioModal::None);
                    s_browse.open_file_native();
                }))
                .child(chrome_btn("Open Path", move || {
                    let path_str = s_open.file_path_input.get();
                    let res = s_open
                        .controller
                        .borrow_mut()
                        .open_file_path(Path::new(&path_str));
                    if let Err(e) = res {
                        s_open.controller.borrow_mut().log_error(e);
                    } else {
                        s_open.record_recent_file(&path_str);
                        s_open.modal.set(StudioModal::None);
                    }
                    s_open.refresh();
                }))
                .child(chrome_btn("Load SHX Font", move || {
                    let path_str = s_font.file_path_input.get();
                    let res = s_font
                        .controller
                        .borrow_mut()
                        .load_shx_font_file(Path::new(&path_str));
                    if let Err(e) = res {
                        s_font.controller.borrow_mut().log_error(e);
                    } else {
                        s_font.modal.set(StudioModal::None);
                    }
                    s_font.refresh();
                })),
        )
        .into()
}

fn build_save_dialog(state: Rc<StudioAppState>) -> Element {
    let s_ascii = Rc::clone(&state);
    let s_bin = Rc::clone(&state);
    let s_r12 = Rc::clone(&state);
    let s_dwg = Rc::clone(&state);
    let s_svg = Rc::clone(&state);
    let s_png = Rc::clone(&state);
    let s_json = Rc::clone(&state);
    let s_csv = Rc::clone(&state);
    let s_all = Rc::clone(&state);
    stack_panel()
        .spacing(10.0)
        .child(
            text_block()
                .text("Choose a drawing or export format below to launch the native OS Save dialog:")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(muted_header("Save CAD Drawing Format"))
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(accent_btn("DXF 2018 (ASCII)…", move || {
                    s_ascii.modal.set(StudioModal::None);
                    s_ascii.save_file_as_native(None);
                }))
                .child(chrome_btn("DXF 2018 (Binary)…", move || {
                    s_bin.modal.set(StudioModal::None);
                    s_bin.save_file_as_native(Some("dxf-bin"));
                }))
                .child(chrome_btn("DXF R12 (ASCII)…", move || {
                    s_r12.modal.set(StudioModal::None);
                    s_r12.save_file_as_native(Some("dxf-r12"));
                }))
                .child(chrome_btn("DWG Drawing…", move || {
                    s_dwg.modal.set(StudioModal::None);
                    s_dwg.save_file_as_native(Some("dwg"));
                }))
                .child(chrome_btn("Save All Open", move || {
                    s_all.controller.borrow_mut().dispatch_catalog_target("SAVEALL", "");
                    s_all.modal.set(StudioModal::None);
                    s_all.refresh();
                })),
        )
        .child(muted_header("Export Views & Engineering Data"))
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(chrome_btn("Export SVG Vector…", move || {
                    s_svg.modal.set(StudioModal::None);
                    s_svg.save_file_as_native(Some("svg"));
                }))
                .child(chrome_btn("Export PNG (1600×1000)…", move || {
                    s_png.modal.set(StudioModal::None);
                    s_png.save_file_as_native(Some("png"));
                }))
                .child(chrome_btn("Export Snapshot JSON…", move || {
                    s_json.modal.set(StudioModal::None);
                    s_json.save_file_as_native(Some("json"));
                }))
                .child(chrome_btn("Export Schedule CSV…", move || {
                    s_csv.modal.set(StudioModal::None);
                    s_csv.save_file_as_native(Some("csv"));
                })),
        )
        .into()
}

fn dispatch_command_search_target(state: &Rc<StudioAppState>, target: &str) {
    if target.eq_ignore_ascii_case("DEMO") {
        state.modal.set(StudioModal::SamplePicker);
        return;
    }
    state.modal.set(StudioModal::None);
    state.cmd_search_index.set(0);
    state.execute_command(target);
}

fn build_command_search(state: Rc<StudioAppState>) -> Element {
    let s_list = Rc::clone(&state);
    let s_enter = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_box()
                .placeholder_text("Search commands, aliases, or system variables (Up/Down, Enter)…")
                .text(state.cmd_search_query.two_way())
                .with(move |tb| {
                    let s = Rc::clone(&s_enter);
                    let _ = tb.add_handler_with(
                        InputElement::key_down_event(),
                        move |_, e| {
                            let q = s.cmd_search_query.get_untracked();
                            let items = if q.trim().is_empty() {
                                StudioCommandCatalog::search("", 18)
                                    .into_iter()
                                    .map(|c| c.target.to_string())
                                    .collect::<Vec<_>>()
                            } else {
                                StudioCommandCatalog::autocomplete(&q, 18)
                                    .into_iter()
                                    .map(|a| a.token)
                                    .collect::<Vec<_>>()
                            };
                            match e.key {
                                Key::Up if !items.is_empty() => {
                                    let cur = s.cmd_search_index.get_untracked();
                                    let next = if cur == 0 { items.len() - 1 } else { cur - 1 };
                                    s.cmd_search_index.set(next);
                                    e.set_handled(true);
                                }
                                Key::Down if !items.is_empty() => {
                                    let cur = s.cmd_search_index.get_untracked();
                                    s.cmd_search_index.set((cur + 1) % items.len());
                                    e.set_handled(true);
                                }
                                Key::Return => {
                                    let idx = s.cmd_search_index.get_untracked();
                                    if let Some(target) = items.get(idx % items.len().max(1)) {
                                        dispatch_command_search_target(&s, target);
                                        e.set_handled(true);
                                    }
                                }
                                _ => {
                                    s.cmd_search_index.set(0);
                                }
                            }
                        },
                        RoutingStrategies::TUNNEL,
                        false,
                    );
                }),
        )
        .child(dynamic(move || -> Element {
            let q = s_list.cmd_search_query.get();
            let sel_idx = s_list.cmd_search_index.get();
            let mut col = stack_panel().spacing(3.0);
            if q.trim().is_empty() {
                let hits = StudioCommandCatalog::search("", 18);
                let active = sel_idx % hits.len().max(1);
                for (i, entry) in hits.into_iter().enumerate() {
                    let s_run = Rc::clone(&s_list);
                    let target = entry.target;
                    let label = format!(
                        "[{}] {} ({}) — {}",
                        entry.category, entry.label, entry.target, entry.description
                    );
                    col = col.child(if i == active {
                        accent_btn(&label, move || dispatch_command_search_target(&s_run, target))
                    } else {
                        chrome_btn(&label, move || dispatch_command_search_target(&s_run, target))
                    });
                }
            } else {
                let items = StudioCommandCatalog::autocomplete(&q, 18);
                let active = sel_idx % items.len().max(1);
                for (i, item) in items.into_iter().enumerate() {
                    let s_run = Rc::clone(&s_list);
                    let tok = item.token.clone();
                    let label = format!(
                        "[{}] {} — {} ({})",
                        item.badge, item.token, item.label, item.description
                    );
                    col = col.child(if i == active {
                        accent_btn(&label, move || dispatch_command_search_target(&s_run, &tok))
                    } else {
                        chrome_btn(&label, move || dispatch_command_search_target(&s_run, &tok))
                    });
                }
            }
            col.into()
        }))
        .into()
}

fn build_sample_picker(state: Rc<StudioAppState>) -> Element {
    let samples = [
        ("pid", "P&ID Process Diagram (vessels, pumps, valves, piping)"),
        ("electrical", "Electrical Schematic (panels, motors, relays)"),
        ("piping", "Piping Layout (process lines, flanges, reducers)"),
        ("architectural", "Architectural Plan (walls, doors, rooms)"),
        ("mechanical", "Mechanical Blocks & Assemblies"),
        ("typography", "Typography, MText & Hatch Showcase"),
        ("empty", "Blank Empty Drawing"),
    ];
    let mut col = stack_panel().spacing(5.0);
    for (key, desc) in samples {
        let s = Rc::clone(&state);
        col = col.child(chrome_btn(&format!("{key} — {desc}"), move || {
            s.controller.borrow_mut().open_sample_tab(key);
            s.modal.set(StudioModal::None);
            s.refresh();
        }));
    }
    col.into()
}

fn build_settings_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_txt = Rc::clone(&state);
    let s_save = Rc::clone(&state);

    let dynamic_section = dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let aids = s_dyn.controller.borrow().aids.clone();
        let s_g1 = Rc::clone(&s_dyn);
        let s_g2 = Rc::clone(&s_dyn);
        let s_s1 = Rc::clone(&s_dyn);
        let s_s2 = Rc::clone(&s_dyn);
        let s_f1 = Rc::clone(&s_dyn);
        let s_f2 = Rc::clone(&s_dyn);
        let s_pg1 = Rc::clone(&s_dyn);
        let s_pg2 = Rc::clone(&s_dyn);

        let mut osnap_wrap = wrap_panel();
        for (label, on, toggle_fn) in [
            ("Endpoint", aids.osnap_modes.endpoint, (|c: &mut netdxf_shadow_studio_ui::StudioController| c.aids.osnap_modes.endpoint = !c.aids.osnap_modes.endpoint) as fn(&mut netdxf_shadow_studio_ui::StudioController)),
            ("Midpoint", aids.osnap_modes.midpoint, |c| c.aids.osnap_modes.midpoint = !c.aids.osnap_modes.midpoint),
            ("Center", aids.osnap_modes.center, |c| c.aids.osnap_modes.center = !c.aids.osnap_modes.center),
            ("Quadrant", aids.osnap_modes.quadrant, |c| c.aids.osnap_modes.quadrant = !c.aids.osnap_modes.quadrant),
            ("Intersection", aids.osnap_modes.intersection, |c| c.aids.osnap_modes.intersection = !c.aids.osnap_modes.intersection),
            ("Perpendicular", aids.osnap_modes.perpendicular, |c| c.aids.osnap_modes.perpendicular = !c.aids.osnap_modes.perpendicular),
            ("Nearest", aids.osnap_modes.nearest, |c| c.aids.osnap_modes.nearest = !c.aids.osnap_modes.nearest),
            ("Insertion", aids.osnap_modes.insertion, |c| c.aids.osnap_modes.insertion = !c.aids.osnap_modes.insertion),
            ("Tangent", aids.osnap_modes.tangent, |c| c.aids.osnap_modes.tangent = !c.aids.osnap_modes.tangent),
        ] {
            let s = Rc::clone(&s_dyn);
            osnap_wrap = osnap_wrap.child(
                button()
                    .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                    .margin(Thickness::new(0.0, 0.0, 4.0, 4.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .background(Some(if on { brush_accent() } else { brush_bg_card() }))
                    .foreground(Some(brush_text_primary()))
                    .on_click(move |_| {
                        toggle_fn(&mut s.controller.borrow_mut());
                        s.refresh();
                    })
                    .child(text_block().text(format!("{} {}", if on { "✓" } else { "□" }, label)).font_size(10.5)),
            );
        }

        let s_all_os = Rc::clone(&s_dyn);
        let s_clr_os = Rc::clone(&s_dyn);
        let s_dyn_tog = Rc::clone(&s_dyn);
        let s_ot_tog = Rc::clone(&s_dyn);
        let s_tpy_tog = Rc::clone(&s_dyn);
        let mut polar_row = wrap_panel().item_spacing(4.0).line_spacing(4.0).child(
            text_block()
                .text(format!("Polar: {:.0}° ", aids.polar_angle_deg))
                .font_size(11.0)
                .foreground(Some(brush_text_primary()))
                .vertical_alignment(VerticalAlignment::Center),
        );
        for deg in [5.0, 15.0, 30.0, 45.0, 90.0] {
            let sp = Rc::clone(&s_dyn);
            let active = (aids.polar_angle_deg - deg).abs() < 0.1;
            let lbl = format!("{deg:.0}°");
            polar_row = polar_row.child(if active {
                accent_btn(&lbl, move || {
                    sp.controller.borrow_mut().aids.polar_angle_deg = deg;
                    sp.refresh();
                })
            } else {
                chrome_btn(&lbl, move || {
                    sp.controller.borrow_mut().aids.polar_angle_deg = deg;
                    sp.refresh();
                })
            });
        }

        stack_panel()
            .spacing(8.0)
            .child(muted_header("Running OSNAP Modes (9 Geometric Modes)"))
            .child(osnap_wrap)
            .child(
                wrap_panel()
                    .item_spacing(4.0)
                    .line_spacing(4.0)
                    .child(chrome_btn("Select All OSNAP", move || {
                        let mut c = s_all_os.controller.borrow_mut();
                        c.aids.osnap = true;
                        c.aids.osnap_modes.endpoint = true;
                        c.aids.osnap_modes.midpoint = true;
                        c.aids.osnap_modes.center = true;
                        c.aids.osnap_modes.quadrant = true;
                        c.aids.osnap_modes.intersection = true;
                        c.aids.osnap_modes.perpendicular = true;
                        c.aids.osnap_modes.nearest = true;
                        c.aids.osnap_modes.insertion = true;
                        c.aids.osnap_modes.tangent = true;
                        drop(c);
                        s_all_os.refresh();
                    }))
                    .child(chrome_btn("Clear All OSNAP", move || {
                        let mut c = s_clr_os.controller.borrow_mut();
                        c.aids.osnap_modes.endpoint = false;
                        c.aids.osnap_modes.midpoint = false;
                        c.aids.osnap_modes.center = false;
                        c.aids.osnap_modes.quadrant = false;
                        c.aids.osnap_modes.intersection = false;
                        c.aids.osnap_modes.perpendicular = false;
                        c.aids.osnap_modes.nearest = false;
                        c.aids.osnap_modes.insertion = false;
                        c.aids.osnap_modes.tangent = false;
                        drop(c);
                        s_clr_os.refresh();
                    }))
                    .child(if aids.dynamic_input {
                        accent_btn("Dynamic Input: ON", move || {
                            let mut c = s_dyn_tog.controller.borrow_mut();
                            c.aids.dynamic_input = !c.aids.dynamic_input;
                            drop(c);
                            s_dyn_tog.refresh();
                        })
                    } else {
                        chrome_btn("Dynamic Input: OFF", move || {
                            let mut c = s_dyn_tog.controller.borrow_mut();
                            c.aids.dynamic_input = !c.aids.dynamic_input;
                            drop(c);
                            s_dyn_tog.refresh();
                        })
                    })
                    .child(if aids.otrack {
                        accent_btn("OTRACK: ON", move || {
                            let mut c = s_ot_tog.controller.borrow_mut();
                            c.aids.otrack = !c.aids.otrack;
                            drop(c);
                            s_ot_tog.refresh();
                        })
                    } else {
                        chrome_btn("OTRACK: OFF", move || {
                            let mut c = s_ot_tog.controller.borrow_mut();
                            c.aids.otrack = !c.aids.otrack;
                            drop(c);
                            s_ot_tog.refresh();
                        })
                    })
                    .child(if aids.transparency_display {
                        accent_btn("Transparency: ON", move || {
                            let mut c = s_tpy_tog.controller.borrow_mut();
                            c.aids.transparency_display = !c.aids.transparency_display;
                            drop(c);
                            s_tpy_tog.refresh();
                        })
                    } else {
                        chrome_btn("Transparency: OFF", move || {
                            let mut c = s_tpy_tog.controller.borrow_mut();
                            c.aids.transparency_display = !c.aids.transparency_display;
                            drop(c);
                            s_tpy_tog.refresh();
                        })
                    }),
            )
            .child(muted_header("Grid, Snap, Polar & Geometry Defaults"))
            .child(
                wrap_panel()
                    .item_spacing(4.0)
                    .child(text_block().text(format!("Grid: {:.1} ", aids.grid_spacing)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child(chrome_btn("÷2", move || {
                        let mut c = s_g1.controller.borrow_mut();
                        c.aids.grid_spacing = (c.aids.grid_spacing * 0.5).max(1.0);
                        drop(c);
                        s_g1.refresh();
                    }))
                    .child(chrome_btn("×2", move || {
                        let mut c = s_g2.controller.borrow_mut();
                        c.aids.grid_spacing = (c.aids.grid_spacing * 2.0).min(200.0);
                        drop(c);
                        s_g2.refresh();
                    }))
                    .child(text_block().text(format!("  Snap: {:.1} ", aids.snap_spacing)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child(chrome_btn("÷2", move || {
                        let mut c = s_s1.controller.borrow_mut();
                        c.aids.snap_spacing = (c.aids.snap_spacing * 0.5).max(0.5);
                        drop(c);
                        s_s1.refresh();
                    }))
                    .child(chrome_btn("×2", move || {
                        let mut c = s_s2.controller.borrow_mut();
                        c.aids.snap_spacing = (c.aids.snap_spacing * 2.0).min(100.0);
                        drop(c);
                        s_s2.refresh();
                    })),
            )
            .child(polar_row)
            .child(
                wrap_panel()
                    .item_spacing(4.0)
                    .child(text_block().text(format!("Fillet R={:.1} ", aids.fillet_radius)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child(chrome_btn("R-1", move || {
                        let mut c = s_f1.controller.borrow_mut();
                        c.aids.fillet_radius = (c.aids.fillet_radius - 1.0).max(0.0);
                        drop(c);
                        s_f1.refresh();
                    }))
                    .child(chrome_btn("R+1", move || {
                        s_f2.controller.borrow_mut().aids.fillet_radius += 1.0;
                        s_f2.refresh();
                    }))
                    .child(text_block().text(format!("  Chamfer D1={:.1} D2={:.1} ", aids.chamfer_dist1, aids.chamfer_dist2)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child({
                        let s_ch1 = Rc::clone(&s_dyn);
                        chrome_btn("D-1", move || {
                            let mut c = s_ch1.controller.borrow_mut();
                            c.aids.chamfer_dist1 = (c.aids.chamfer_dist1 - 1.0).max(0.0);
                            c.aids.chamfer_dist2 = (c.aids.chamfer_dist2 - 1.0).max(0.0);
                            drop(c);
                            s_ch1.refresh();
                        })
                    })
                    .child({
                        let s_ch2 = Rc::clone(&s_dyn);
                        chrome_btn("D+1", move || {
                            let mut c = s_ch2.controller.borrow_mut();
                            c.aids.chamfer_dist1 += 1.0;
                            c.aids.chamfer_dist2 += 1.0;
                            drop(c);
                            s_ch2.refresh();
                        })
                    })
                    .child({
                        let s_sv = Rc::clone(&s_dyn);
                        chrome_btn("System Variables (SYSVDLG)…", move || {
                            s_sv.modal.set(StudioModal::SystemVariables);
                        })
                    })
                    .child(text_block().text(format!("  Polygon: {} sides ", aids.polygon_sides)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child(chrome_btn("-", move || {
                        let mut c = s_pg1.controller.borrow_mut();
                        c.aids.polygon_sides = c.aids.polygon_sides.saturating_sub(1).max(3);
                        drop(c);
                        s_pg1.refresh();
                    }))
                    .child(chrome_btn("+", move || {
                        let mut c = s_pg2.controller.borrow_mut();
                        c.aids.polygon_sides = (c.aids.polygon_sides + 1).min(32);
                        drop(c);
                        s_pg2.refresh();
                    })),
            )
            .into()
    });

    // Mounted outside `dynamic(...)` so editing Default Text never loses keyboard focus
    stack_panel()
        .spacing(10.0)
        .child(dynamic_section)
        .child(muted_header("Default Text String (TEXT / MTEXT)"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(340.0).text(state.text_draft_input.two_way()))
                .child(chrome_btn("Set Text", move || {
                    let v = s_txt.text_draft_input.get_untracked();
                    s_txt.controller.borrow_mut().pending_text = v;
                    s_txt.refresh();
                })),
        )
        .child(accent_btn("Save Preferences to Disk", move || {
            s_save.persist_preferences();
            s_save.controller.borrow_mut().log_info(
                "Preferences saved to ~/.config/netdxf-shadow-studio/preferences.json",
            );
            s_save.modal.set(StudioModal::None);
            s_save.refresh();
        }))
        .into()
}

fn build_hatch_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_num = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    stack_panel()
        .spacing(10.0)
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (pat, sc, ang) = {
                let c = s_dyn.controller.borrow();
                (
                    c.aids.hatch_pattern.clone(),
                    c.aids.hatch_scale,
                    c.aids.hatch_angle_deg,
                )
            };
            let mut pat_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
            for p in [
                "ANSI31", "SOLID", "ANSI37", "CROSS", "DOTS", "DASH", "LINE", "NET", "BRICK",
            ] {
                let s = Rc::clone(&s_dyn);
                let is_on = pat == p;
                pat_row = pat_row.child(
                    button()
                        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .background(Some(if is_on { brush_accent() } else { brush_bg_card() }))
                        .foreground(Some(brush_text_primary()))
                        .on_click(move |_| {
                            s.controller.borrow_mut().aids.hatch_pattern = p.to_string();
                            s.refresh();
                        })
                        .child(text_block().text(p).font_size(11.0)),
                );
            }
            let s_sc1 = Rc::clone(&s_dyn);
            let s_sc2 = Rc::clone(&s_dyn);
            let s_a1 = Rc::clone(&s_dyn);
            let s_a2 = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(8.0)
                .child(muted_header("Hatch Pattern (9 Built-In CAD Patterns)"))
                .child(pat_row)
                .child(
                    text_block()
                        .text(format!("Active: {pat} · Scale={sc:.2} · Angle={ang:.1}°"))
                        .font_size(11.5)
                        .foreground(Some(brush_text_accent())),
                )
                .child(
                    wrap_panel()
                        .item_spacing(5.0)
                        .child(chrome_btn("Scale ÷2", move || {
                            let mut c = s_sc1.controller.borrow_mut();
                            c.aids.hatch_scale = (c.aids.hatch_scale * 0.5).max(0.1);
                            let v = c.aids.hatch_scale;
                            drop(c);
                            s_sc1.hatch_scale_input.set(format!("{v:.2}"));
                            s_sc1.refresh();
                        }))
                        .child(chrome_btn("Scale ×2", move || {
                            let mut c = s_sc2.controller.borrow_mut();
                            c.aids.hatch_scale = (c.aids.hatch_scale * 2.0).min(50.0);
                            let v = c.aids.hatch_scale;
                            drop(c);
                            s_sc2.hatch_scale_input.set(format!("{v:.2}"));
                            s_sc2.refresh();
                        }))
                        .child(chrome_btn("Angle -15°", move || {
                            let mut c = s_a1.controller.borrow_mut();
                            c.aids.hatch_angle_deg = (c.aids.hatch_angle_deg - 15.0).rem_euclid(360.0);
                            let v = c.aids.hatch_angle_deg;
                            drop(c);
                            s_a1.hatch_angle_input.set(format!("{v:.1}"));
                            s_a1.refresh();
                        }))
                        .child(chrome_btn("Angle +15°", move || {
                            let mut c = s_a2.controller.borrow_mut();
                            c.aids.hatch_angle_deg = (c.aids.hatch_angle_deg + 15.0) % 360.0;
                            let v = c.aids.hatch_angle_deg;
                            drop(c);
                            s_a2.hatch_angle_input.set(format!("{v:.1}"));
                            s_a2.refresh();
                        })),
                )
                .into()
        }))
        .child(muted_header("Exact Numeric Scale & Angle"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(
                    text_block()
                        .text("Scale:")
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_primary())),
                )
                .child(
                    text_box()
                        .width(96.0)
                        .height(25.0)
                        .text(state.hatch_scale_input.two_way()),
                )
                .child(
                    text_block()
                        .text("Angle (°):")
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_primary())),
                )
                .child(
                    text_box()
                        .width(96.0)
                        .height(25.0)
                        .text(state.hatch_angle_input.two_way()),
                )
                .child(chrome_btn("Set Values", move || {
                    if let Ok(sc) = s_num.hatch_scale_input.get_untracked().trim().parse::<f64>()
                        && sc.is_finite()
                        && sc > 0.0
                    {
                        s_num.controller.borrow_mut().aids.hatch_scale = sc.clamp(0.05, 100.0);
                    }
                    if let Ok(ang) = s_num.hatch_angle_input.get_untracked().trim().parse::<f64>()
                        && ang.is_finite()
                    {
                        s_num.controller.borrow_mut().aids.hatch_angle_deg = ang.rem_euclid(360.0);
                    }
                    s_num.refresh();
                }))
                .child(accent_btn("Apply to Selected Hatch", move || {
                    if let Ok(sc) = s_apply.hatch_scale_input.get_untracked().trim().parse::<f64>()
                        && sc.is_finite()
                        && sc > 0.0
                    {
                        s_apply.controller.borrow_mut().aids.hatch_scale = sc.clamp(0.05, 100.0);
                    }
                    if let Ok(ang) = s_apply.hatch_angle_input.get_untracked().trim().parse::<f64>()
                        && ang.is_finite()
                    {
                        s_apply.controller.borrow_mut().aids.hatch_angle_deg = ang.rem_euclid(360.0);
                    }
                    s_apply.controller.borrow_mut().apply_hatch_edit_to_selection();
                    s_apply.modal.set(StudioModal::None);
                    s_apply.refresh();
                })),
        )
        .into()
}

fn build_las_dialog(state: Rc<StudioAppState>) -> Element {
    let s_exp = Rc::clone(&state);
    let s_imp = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(muted_header("Layer State Name"))
        .child(text_box().text(state.las_state_name.two_way()))
        .child(muted_header("LAS / JSON Payload"))
        .child(text_box().height(180.0).text(state.las_payload_input.two_way()))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(chrome_btn("Export LAS", move || {
                    let n = s_exp.las_state_name.get();
                    let las = s_exp.controller.borrow().export_layer_state_las(&n);
                    s_exp.las_payload_input.set(las);
                }))
                .child(accent_btn("Import LAS", move || {
                    let n = s_imp.las_state_name.get();
                    let p = s_imp.las_payload_input.get();
                    s_imp.controller.borrow_mut().import_layer_state_las(&n, &p);
                    s_imp.modal.set(StudioModal::None);
                    s_imp.refresh();
                })),
        )
        .into()
}

fn build_workspace_transfer_dialog(state: Rc<StudioAppState>) -> Element {
    let s_exp = Rc::clone(&state);
    let s_imp = Rc::clone(&state);
    let s_dexp = Rc::clone(&state);
    let s_dimp = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(muted_header("UI Workspace Profiles / FerroDock Layout JSON"))
        .child(text_box().height(220.0).text(state.transfer_json_input.two_way()))
        .child(
            wrap_panel()
                .child(chrome_btn("Export Profiles", move || {
                    let json = s_exp.controller.borrow().export_ui_workspaces_json();
                    s_exp.transfer_json_input.set(json);
                }))
                .child(accent_btn("Import Profiles", move || {
                    let raw = s_imp.transfer_json_input.get();
                    let res = s_imp.controller.borrow_mut().import_ui_workspaces_json(&raw);
                    if let Err(e) = res {
                        s_imp.controller.borrow_mut().log_error(e);
                    } else {
                        s_imp.persist_preferences();
                        s_imp.modal.set(StudioModal::None);
                    }
                    s_imp.refresh();
                }))
                .child(chrome_btn("Export Dock JSON", move || {
                    let json = s_dexp
                        .dock_host
                        .borrow()
                        .as_ref()
                        .and_then(|h| h.export_layout_json())
                        .unwrap_or_default();
                    s_dexp.transfer_json_input.set(json);
                }))
                .child(chrome_btn("Load Dock JSON", move || {
                    let raw = s_dimp.transfer_json_input.get();
                    let ok = s_dimp
                        .dock_host
                        .borrow()
                        .as_ref()
                        .is_some_and(|h| h.load_layout_json(&raw));
                    if ok {
                        s_dimp.controller.borrow_mut().log_info("FerroDock layout restored from JSON");
                        s_dimp.modal.set(StudioModal::None);
                    } else {
                        s_dimp.controller.borrow_mut().log_error("Invalid FerroDock layout JSON");
                    }
                    s_dimp.refresh();
                })),
        )
        .into()
}

fn build_block_manager_dialog(state: Rc<StudioAppState>) -> Element {
    let s_ren = Rc::clone(&state);
    let s_edit_attr = Rc::clone(&state);
    let s_sync = Rc::clone(&state);
    let s_dyn = Rc::clone(&state);

    stack_panel()
        .spacing(8.0)
        .child(muted_header("Rename Block Definition (Current Name -> New Name)"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(
                    text_box()
                        .width(160.0)
                        .placeholder_text("Existing block name…")
                        .text(state.new_block_name.two_way()),
                )
                .child(
                    text_box()
                        .width(160.0)
                        .placeholder_text("New block name…")
                        .text(state.rename_block_new.two_way()),
                )
                .child(accent_btn("Rename", move || {
                    let old_n = s_ren.new_block_name.get_untracked();
                    let new_n = s_ren.rename_block_new.get_untracked();
                    s_ren.controller.borrow_mut().rename_block(&old_n, &new_n);
                    s_ren.refresh();
                })),
        )
        .child(muted_header("Edit Insert Attribute (Attribute Tag/ID -> New Value)"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(
                    text_box()
                        .width(150.0)
                        .placeholder_text("Attribute ID / Tag…")
                        .text(state.attr_edit_id.two_way()),
                )
                .child(
                    text_box()
                        .width(150.0)
                        .placeholder_text("Attribute value…")
                        .text(state.attr_edit_value.two_way()),
                )
                .child(chrome_btn("Apply Attr", move || {
                    let id = s_edit_attr.attr_edit_id.get_untracked();
                    let val = s_edit_attr.attr_edit_value.get_untracked();
                    s_edit_attr
                        .controller
                        .borrow_mut()
                        .edit_selected_insert_attribute(&id, &val);
                    s_edit_attr.refresh();
                }))
                .child(chrome_btn("ATTSYNC", move || {
                    s_sync
                        .controller
                        .borrow_mut()
                        .dispatch_catalog_target("ATTSYNC", "*");
                    s_sync.refresh();
                })),
        )
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (attrs_val, lib_val) = {
                let ctrl = s_dyn.controller.borrow();
                let attrs = ctrl.read_selected_insert_attributes();
                let lib_raw = ctrl.export_block_library_json();
                let lib_parsed = serde_json::from_str::<serde_json::Value>(&lib_raw)
                    .unwrap_or(serde_json::Value::String(lib_raw));
                (attrs, lib_parsed)
            };
            let attr_rows = flatten_json_to_table_rows(&attrs_val, 80);
            let lib_rows = flatten_json_to_table_rows(&lib_val, 120);
            let s_pick_attr = Rc::clone(&s_dyn);
            let s_pick_blk = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(8.0)
                .child(muted_header("Selected Insert Attributes (click row to populate editor)"))
                .child(
                    border()
                        .height(140.0)
                        .child(build_table3_treedatagrid(
                            ("Attribute", "Field", "Value"),
                            (
                                GridLength::from_pixels(120.0),
                                GridLength::from_pixels(120.0),
                                GridLength::new(1.0, GridUnitType::Star),
                            ),
                            attr_rows,
                            Some(Rc::new(move |key| {
                                s_pick_attr.attr_edit_id.set(key);
                            })),
                        )),
                )
                .child(muted_header("Block Library Summary (click row to populate rename)"))
                .child(
                    border()
                        .height(180.0)
                        .child(build_table3_treedatagrid(
                            ("Block", "Property", "Value"),
                            (
                                GridLength::from_pixels(120.0),
                                GridLength::from_pixels(120.0),
                                GridLength::new(1.0, GridUnitType::Star),
                            ),
                            lib_rows,
                            Some(Rc::new(move |key| {
                                s_pick_blk.new_block_name.set(key);
                            })),
                        )),
                )
                .into()
        }))
        .into()
}

fn build_command_text_window(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_enter = Rc::clone(&state);
    let s_run = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_box()
                .height(26.0)
                .placeholder_text("Filter command log lines…")
                .text(state.cmd_log_filter.two_way()),
        )
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let filt = s_dyn.cmd_log_filter.get().trim().to_ascii_lowercase();
            let entries: Vec<(String, String)> = s_dyn
                .controller
                .borrow()
                .command_log
                .iter()
                .filter(|e| {
                    filt.is_empty()
                        || e.text.to_ascii_lowercase().contains(&filt)
                        || e.kind.to_ascii_lowercase().contains(&filt)
                })
                .map(|e| (e.kind.clone(), e.text.clone()))
                .collect();
            let s_clr = Rc::clone(&s_dyn);
            let s_scr = Rc::clone(&s_dyn);
            let mut col = stack_panel().spacing(2.0).child(
                wrap_panel()
                    .item_spacing(6.0)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
                    .child(muted_header(&format!("Command Log ({} lines)", entries.len())))
                    .child(chrome_btn("Export to Script Runner (.scr)", move || {
                        let hist = s_scr.controller.borrow().command_input_history.clone();
                        let scr = netdxf_shadow_studio_ui::export_history_as_script(&hist);
                        s_scr.script_text.set(scr);
                        s_scr.script_status_summary.set(format!(
                            "Exported {} history line(s) as .scr script.",
                            hist.len()
                        ));
                        s_scr.modal.set(StudioModal::ScriptRunner);
                    }))
                    .child(chrome_btn("Clear History", move || {
                        s_clr.controller.borrow_mut().command_log.clear();
                        s_clr.refresh();
                    })),
            );
            for (kind, text) in entries {
                let fg = match kind.as_str() {
                    "cmd" => theme::brush_rgb(theme::COLOR_CMD_ECHO),
                    "error" => theme::brush_rgb(theme::COLOR_CMD_ERR),
                    _ if text.contains("Saved")
                        || text.contains("Created")
                        || text.contains("created")
                        || text.contains("Applied")
                        || text.contains("Exported") =>
                    {
                        theme::brush_rgb(theme::COLOR_CMD_OK)
                    }
                    _ => brush_text_primary(),
                };
                if let Some(cmd_body) = text.strip_prefix("> ") {
                    let s_click = Rc::clone(&s_dyn);
                    let cmd_str = cmd_body.to_string();
                    col = col.child(
                        button()
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .horizontal_content_alignment(HorizontalAlignment::Left)
                            .padding(Thickness::new(4.0, 1.0, 4.0, 1.0))
                            .min_height(0.0)
                            .background(Some(theme::brush_argb(0, 0)))
                            .border_thickness(Thickness::uniform(0.0))
                            .on_click(move |_| {
                                s_click.execute_command(&cmd_str);
                            })
                            .child(
                                text_block()
                                    .text(format!("[{kind}] {text}"))
                                    .font_size(10.5)
                                    .foreground(Some(fg)),
                            ),
                    );
                } else {
                    col = col.child(
                        text_block()
                            .text(format!("[{kind}] {text}"))
                            .font_size(10.5)
                            .foreground(Some(fg)),
                    );
                }
            }
            border()
                .height(320.0)
                .background(Some(brush_bg_card()))
                .border_brush(Some(brush_border()))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                .padding(Thickness::uniform(6.0))
                .child(scroll_viewer().child(col))
                .into()
        }))
        .child(
            grid()
                .column_definitions("*,Auto")
                .child(
                    text_box()
                        .grid_column(0)
                        .height(26.0)
                        .placeholder_text("Execute CAD command or system variable…")
                        .text(state.cmd_input.two_way())
                        .with(move |tb| {
                            let s = Rc::clone(&s_enter);
                            let _ = tb.add_handler_with(
                                InputElement::key_down_event(),
                                move |_, e| {
                                    if e.key == Key::Return {
                                        let raw = s.cmd_input.get_untracked();
                                        s.cmd_input.set(String::new());
                                        s.execute_command(&raw);
                                        e.set_handled(true);
                                    }
                                },
                                RoutingStrategies::TUNNEL,
                                false,
                            );
                        }),
                )
                .child(
                    accent_btn("Run", move || {
                        let raw = s_run.cmd_input.get_untracked();
                        s_run.cmd_input.set(String::new());
                        s_run.execute_command(&raw);
                    })
                    .grid_column(1)
                    .margin(Thickness::new(6.0, 0.0, 0.0, 0.0)),
                ),
        )
        .into()
}

fn build_help_dialog() -> Element {
    let lines = [
        "Mouse & Viewport:",
        "  • Left-click: Select entity, drag grip, or place tool point",
        "  • Left-drag left→right: Enclosed Window selection (blue)",
        "  • Left-drag right→left: Crossing selection (green dashed)",
        "  • Middle-drag (or Pan tool): Pan viewport · Middle double-click: Zoom Extents",
        "  • Mouse Wheel: Zoom smoothly around cursor · Right-click: Context Menu / Finish",
        "",
        "Global Keyboard Shortcuts:",
        "  • Ctrl/Cmd+K: Command Search · Ctrl/Cmd+O: Open · Ctrl/Cmd+S: Save/Export",
        "  • Ctrl/Cmd+N: New Drawing · Ctrl/Cmd+Z / Y: Undo / Redo · Ctrl/Cmd+A: Select All",
        "  • Ctrl/Cmd+0: Clean Screen · Ctrl/Cmd+1: Properties · Ctrl/Cmd+9: Command Line",
        "  • Ctrl/Cmd+Shift+H: Toggle Palettes · F1: Help · F2 / Ctrl+F2: History / Text Window",
        "  • F3: OSNAP · F7: GRID · F8: ORTHO · F9: SNAP · F10: POLAR · F11: OTRACK · F12: DYN",
        "  • Alt: FerroRibbon KeyTips · Shift+Space: Cycle overlapping selection",
        "",
        "Command Line & Arithmetic Precision:",
        "  • Draw: LINE (L), PLINE (PL), RECTANG (REC), POLYGON (POL), CIRCLE (C), ARC (A),",
        "          ELLIPSE (EL), SPLINE (SPL), POINT (PO), HATCH (H), HATCHPOLY (HP), TEXT (T), MTEXT (MT)",
        "  • Modify: MOVE (M), COPY (CO), STRETCH (S), ROTATE (RO), SCALE (SC), MIRROR (MI),",
        "            OFFSET (O), TRIM (TR), EXTEND (EX), FILLET (F), CHAMFER (CHA), ARRAY (AR),",
        "            BREAK (BR), JOIN (J), EXPLODE (X), MATCHPROP (MA), QSELECT, ERASE (E)",
        "  • Coordinates & Math: 10,20 · @10+5,20*2 · @50<45 · pi*10 · One-shot OSNAP: END/MID/CEN/INT",
    ];
    let mut col = stack_panel().spacing(3.0);
    for l in lines {
        col = col.child(
            text_block()
                .text(l)
                .font_size(11.0)
                .foreground(Some(if l.ends_with(':') {
                    brush_text_accent()
                } else {
                    brush_text_primary()
                })),
        );
    }
    col.into()
}

fn build_layer_filters_dialog(state: Rc<StudioAppState>) -> Element {
    let s_iso = Rc::clone(&state);
    let s_uniso = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    let s_list = Rc::clone(&state);

    stack_panel()
        .spacing(8.0)
        .child(muted_header("Wildcard Layer Filter & Isolation"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(280.0).text(state.layer_filter.two_way()))
                .child(accent_btn("Apply Filter", move || s_apply.refresh()))
                .child(chrome_btn("Isolate Sel", move || {
                    s_iso.controller.borrow_mut().isolate_selected_layers();
                    s_iso.refresh();
                }))
                .child(chrome_btn("Unisolate", move || {
                    s_uniso.controller.borrow_mut().unisolate_layers();
                    s_uniso.refresh();
                })),
        )
        .child(dynamic(move || -> Element {
            let _ = s_list.rev.get();
            let filter_val = s_list.layer_filter.get();
            let matching = s_list.controller.borrow().layer_rows(&filter_val);
            let mut col = stack_panel()
                .spacing(4.0)
                .child(muted_header(&format!("Matching Layers ({}):", matching.len())));
            for row in matching.into_iter().take(25) {
                col = col.child(
                    border()
                        .background(Some(brush_bg_card()))
                        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                        .child(
                            text_block()
                                .text(format!(
                                    "{} — {} entities · On:{} · Frozen:{} · Locked:{} · {} · ACI {}",
                                    row.name,
                                    row.entity_count,
                                    row.visible,
                                    row.frozen,
                                    row.locked,
                                    row.linetype,
                                    row.color_index
                                ))
                                .font_size(11.0)
                                .foreground(Some(brush_text_primary())),
                        ),
                );
            }
            col.into()
        }))
        .into()
}

fn build_linetype_manager_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_num = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(muted_header("Global Linetype Scale (LTSCALE)"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(
                    text_box()
                        .width(110.0)
                        .height(25.0)
                        .placeholder_text("1.0")
                        .text(state.ltscale_input.two_way()),
                )
                .child(accent_btn("Apply LTSCALE", move || {
                    if let Ok(v) = s_num.ltscale_input.get_untracked().trim().parse::<f64>()
                        && v.is_finite()
                        && v > 0.0
                    {
                        let clamped = v.clamp(0.05, 100.0);
                        s_num.linetype_scale.set(clamped);
                        s_num.controller.borrow_mut().set_linetype_scale(clamped);
                        s_num.refresh();
                    }
                })),
        )
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let cur_lt = s_dyn.linetype_scale.get();
            let linetypes = s_dyn.controller.borrow().all_linetype_names();
            let rows: Vec<Rc<TableRow3>> = linetypes
                .into_iter()
                .map(|lt| {
                    let upper = lt.to_ascii_uppercase();
                    let preview = match upper.as_str() {
                        "DASHED" | "DASHED2" => "-- -- -- --",
                        "CENTER" | "CENTER2" => "---- - ----",
                        "HIDDEN" | "HIDDEN2" => "- - - - - -",
                        "PHANTOM" => "---- - - --",
                        "DOT" | "DOTTED" => "· · · · · ·",
                        "BYLAYER" => "(Inherit Layer)",
                        "BYBLOCK" => "(Inherit Block)",
                        _ => "-----------",
                    };
                    let desc = match upper.as_str() {
                        "DASHED" | "DASHED2" => "Dashed line",
                        "CENTER" | "CENTER2" => "Centerline long-short",
                        "HIDDEN" | "HIDDEN2" => "Hidden edge short dashes",
                        "PHANTOM" => "Phantom long-short-short",
                        "DOT" | "DOTTED" => "Dotted pattern",
                        "BYLAYER" => "Uses assigned layer linetype",
                        "BYBLOCK" => "Uses parent block linetype",
                        _ => "Solid continuous stroke",
                    };
                    Rc::new(TableRow3 {
                        key: lt.clone(),
                        col1: lt,
                        col2: preview.to_string(),
                        col3: desc.to_string(),
                    })
                })
                .collect();
            let s1 = Rc::clone(&s_dyn);
            let s2 = Rc::clone(&s_dyn);
            let s3 = Rc::clone(&s_dyn);
            let s_pick = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(8.0)
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .child(
                            text_block()
                                .text(format!("Current: {cur_lt:.2}×"))
                                .font_size(11.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_accent())),
                        )
                        .child(chrome_btn("0.5×", move || {
                            s1.linetype_scale.set(0.5);
                            s1.ltscale_input.set("0.5".to_string());
                            s1.controller.borrow_mut().set_linetype_scale(0.5);
                            s1.refresh();
                        }))
                        .child(chrome_btn("1.0×", move || {
                            s2.linetype_scale.set(1.0);
                            s2.ltscale_input.set("1.0".to_string());
                            s2.controller.borrow_mut().set_linetype_scale(1.0);
                            s2.refresh();
                        }))
                        .child(chrome_btn("2.0×", move || {
                            s3.linetype_scale.set(2.0);
                            s3.ltscale_input.set("2.0".to_string());
                            s3.controller.borrow_mut().set_linetype_scale(2.0);
                            s3.refresh();
                        })),
                )
                .child(muted_header("Drawing Linetypes (click row to apply to selection)"))
                .child(
                    border()
                        .height(260.0)
                        .child(build_table3_treedatagrid(
                            ("Linetype", "Appearance", "Description"),
                            (
                                GridLength::from_pixels(120.0),
                                GridLength::from_pixels(130.0),
                                GridLength::new(1.0, GridUnitType::Star),
                            ),
                            rows,
                            Some(Rc::new(move |lt| {
                                s_pick.controller.borrow_mut().apply_selected_linetype(&lt);
                                s_pick.refresh();
                            })),
                        )),
                )
                .into()
        }))
        .into()
}

fn build_text_style_manager_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    let s_shx = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let cur_h = s_dyn.controller.borrow().aids.text_height;
            let s1 = Rc::clone(&s_dyn);
            let s2 = Rc::clone(&s_dyn);
            let s3 = Rc::clone(&s_dyn);
            let s4 = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(6.0)
                .child(muted_header(&format!("Active Text Style: Standard · Height: {cur_h:.2}")))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .child(chrome_btn("1.8", move || {
                            s1.controller.borrow_mut().aids.text_height = 1.8;
                            s1.refresh();
                        }))
                        .child(chrome_btn("2.5", move || {
                            s2.controller.borrow_mut().aids.text_height = 2.5;
                            s2.refresh();
                        }))
                        .child(chrome_btn("3.5", move || {
                            s3.controller.borrow_mut().aids.text_height = 3.5;
                            s3.refresh();
                        }))
                        .child(chrome_btn("5.0", move || {
                            s4.controller.borrow_mut().aids.text_height = 5.0;
                            s4.refresh();
                        })),
                )
                .into()
        }))
        .child(muted_header("Default Drafting Text String & Vector Fonts"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(320.0).text(state.text_draft_input.two_way()))
                .child(accent_btn("Apply Text", move || {
                    let v = s_apply.text_draft_input.get_untracked();
                    s_apply.controller.borrow_mut().pending_text = v;
                    s_apply.refresh();
                }))
                .child(chrome_btn("Load SHX Font…", move || {
                    s_shx.open_shx_font_native();
                })),
        )
        .into()
}

fn build_annotation_scale_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_cust = Rc::clone(&state);
    stack_panel()
        .spacing(10.0)
        .child(dynamic(move || -> Element {
            let cur_scale = s_dyn.annotation_scale.get();
            let mut row = wrap_panel().item_spacing(5.0).line_spacing(5.0);
            for (label, val) in [
                ("1:1", 1.0),
                ("1:2", 2.0),
                ("1:5", 5.0),
                ("1:10", 10.0),
                ("1:20", 20.0),
                ("1:50", 50.0),
                ("1:100", 100.0),
            ] {
                let s = Rc::clone(&s_dyn);
                let is_active = (cur_scale - val).abs() < 0.01;
                row = row.child(if is_active {
                    accent_btn(label, move || {
                        s.annotation_scale.set(val);
                        s.controller.borrow_mut().set_annotation_scale(val);
                        s.refresh();
                    })
                } else {
                    chrome_btn(label, move || {
                        s.annotation_scale.set(val);
                        s.controller.borrow_mut().set_annotation_scale(val);
                        s.refresh();
                    })
                });
            }
            stack_panel()
                .spacing(8.0)
                .child(muted_header(&format!("Active Annotation Scale: 1:{cur_scale:.2}")))
                .child(row)
                .into()
        }))
        .child(muted_header("Custom Scale Ratio (Paper Units : Drawing Units)"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(80.0).height(25.0).text(state.custom_anno_paper.two_way()))
                .child(
                    text_block()
                        .text(":")
                        .font_size(12.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_bright())),
                )
                .child(text_box().width(80.0).height(25.0).text(state.custom_anno_drawing.two_way()))
                .child(accent_btn("Apply Custom Scale", move || {
                    let p = s_cust
                        .custom_anno_paper
                        .get_untracked()
                        .trim()
                        .parse::<f64>()
                        .unwrap_or(1.0)
                        .max(0.01);
                    let d = s_cust
                        .custom_anno_drawing
                        .get_untracked()
                        .trim()
                        .parse::<f64>()
                        .unwrap_or(1.0)
                        .max(0.01);
                    let ratio = (d / p).clamp(0.05, 500.0);
                    s_cust.annotation_scale.set(ratio);
                    s_cust.controller.borrow_mut().set_annotation_scale(ratio);
                    s_cust.modal.set(StudioModal::None);
                    s_cust.refresh();
                })),
        )
        .into()
}

fn build_quick_select_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_run = Rc::clone(&state);
    let s_enter = Rc::clone(&state);
    let s_cancel = Rc::clone(&state);

    let run_qselect = |s: &Rc<StudioAppState>| {
        let et = s.qselect_entity_type.get_untracked();
        let prop = s.qselect_property.get_untracked();
        let op = s.qselect_operator.get_untracked();
        let val = s.qselect_value.get_untracked();
        let inc = s.qselect_include.get_untracked();
        s.controller
            .borrow_mut()
            .quick_select(&et, &prop, &op, &val, inc);
        s.modal.set(StudioModal::None);
        s.refresh();
    };

    stack_panel()
        .spacing(10.0)
        .child(dynamic(move || -> Element {
            let cur_et = s_dyn.qselect_entity_type.get();
            let cur_prop = s_dyn.qselect_property.get();
            let cur_op = s_dyn.qselect_operator.get();
            let cur_inc = s_dyn.qselect_include.get();

            let mut et_wrap = wrap_panel().item_spacing(4.0).line_spacing(4.0);
            for et in [
                "All", "Line", "Circle", "Arc", "Polyline2D", "Ellipse", "Text", "MText", "Insert",
                "Hatch",
            ] {
                let s = Rc::clone(&s_dyn);
                et_wrap = et_wrap.child(if cur_et == et {
                    accent_btn(et, move || s.qselect_entity_type.set(et.to_string()))
                } else {
                    chrome_btn(et, move || s.qselect_entity_type.set(et.to_string()))
                });
            }

            let mut prop_wrap = wrap_panel().item_spacing(4.0).line_spacing(4.0);
            for pr in ["Layer", "Linetype", "Radius", "Length", "Height", "Text", "Block"] {
                let s = Rc::clone(&s_dyn);
                prop_wrap = prop_wrap.child(if cur_prop == pr {
                    accent_btn(pr, move || s.qselect_property.set(pr.to_string()))
                } else {
                    chrome_btn(pr, move || s.qselect_property.set(pr.to_string()))
                });
            }

            let mut op_wrap = wrap_panel().item_spacing(4.0).line_spacing(4.0);
            for op in [
                "= Equals",
                "!= Not Equal",
                "> Greater Than",
                "< Less Than",
                "Select All",
            ] {
                let s = Rc::clone(&s_dyn);
                op_wrap = op_wrap.child(if cur_op == op {
                    accent_btn(op, move || s.qselect_operator.set(op.to_string()))
                } else {
                    chrome_btn(op, move || s.qselect_operator.set(op.to_string()))
                });
            }

            let s_inc = Rc::clone(&s_dyn);
            let s_exc = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(8.0)
                .child(muted_header("Object Type"))
                .child(et_wrap)
                .child(muted_header("Property"))
                .child(prop_wrap)
                .child(muted_header("Operator"))
                .child(op_wrap)
                .child(muted_header("How to Apply"))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .child(if cur_inc {
                            accent_btn("Include in new selection set", move || {
                                s_inc.qselect_include.set(true);
                            })
                        } else {
                            chrome_btn("Include in new selection set", move || {
                                s_inc.qselect_include.set(true);
                            })
                        })
                        .child(if !cur_inc {
                            accent_btn("Exclude from new selection set", move || {
                                s_exc.qselect_include.set(false);
                            })
                        } else {
                            chrome_btn("Exclude from new selection set", move || {
                                s_exc.qselect_include.set(false);
                            })
                        }),
                )
                .into()
        }))
        .child(muted_header("Match Value"))
        .child(
            text_box()
                .placeholder_text("Layer name, numeric threshold, block name, or text…")
                .height(26.0)
                .text(state.qselect_value.two_way())
                .with(move |tb| {
                    let se = Rc::clone(&s_enter);
                    let _ = tb.add_handler_with(
                        InputElement::key_down_event(),
                        move |_, e| {
                            if e.key == Key::Return {
                                run_qselect(&se);
                                e.set_handled(true);
                            }
                        },
                        RoutingStrategies::TUNNEL,
                        false,
                    );
                }),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(chrome_btn("Cancel", move || {
                    s_cancel.modal.set(StudioModal::None);
                }))
                .child(accent_btn("OK (Select Matching)", move || {
                    run_qselect(&s_run);
                })),
        )
        .into()
}

fn build_drawing_units_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let cur_fmt = s_dyn.units_format.get();
        let cur_prec = s_dyn.units_precision.get();
        let sample = format_linear_units(14.525, &cur_fmt, cur_prec);

        let mut fmt_row = wrap_panel().item_spacing(5.0);
        for fmt in ["Decimal", "Architectural", "Fractional"] {
            let s = Rc::clone(&s_dyn);
            fmt_row = fmt_row.child(if cur_fmt == fmt {
                accent_btn(fmt, move || {
                    s.units_format.set(fmt.to_string());
                    s.controller.borrow_mut().units_format = fmt.to_string();
                    s.update_cursor_hud();
                })
            } else {
                chrome_btn(fmt, move || {
                    s.units_format.set(fmt.to_string());
                    s.controller.borrow_mut().units_format = fmt.to_string();
                    s.update_cursor_hud();
                })
            });
        }

        let mut prec_row = wrap_panel().item_spacing(5.0);
        for (lbl, p) in [("0", 0usize), ("0.0", 1), ("0.00", 2), ("0.000", 3), ("0.0000", 4)] {
            let s = Rc::clone(&s_dyn);
            prec_row = prec_row.child(if cur_prec == p {
                accent_btn(lbl, move || {
                    s.units_precision.set(p);
                    s.controller.borrow_mut().units_precision = p as u8;
                    s.update_cursor_hud();
                })
            } else {
                chrome_btn(lbl, move || {
                    s.units_precision.set(p);
                    s.controller.borrow_mut().units_precision = p as u8;
                    s.update_cursor_hud();
                })
            });
        }

        let s_ok = Rc::clone(&s_dyn);
        stack_panel()
            .spacing(10.0)
            .child(muted_header("Length Format"))
            .child(fmt_row)
            .child(muted_header("Decimal Precision"))
            .child(prec_row)
            .child(
                border()
                    .background(Some(brush_bg_card()))
                    .border_brush(Some(brush_border()))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                    .padding(Thickness::uniform(8.0))
                    .child(
                        text_block()
                            .text(format!("Sample Output (14.525):  {sample}"))
                            .font_size(12.0)
                            .foreground(Some(brush_text_accent())),
                    ),
            )
            .child(
                stack_panel()
                    .orientation(Orientation::Horizontal)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .child(accent_btn("OK", move || {
                        s_ok.update_cursor_hud();
                        s_ok.modal.set(StudioModal::None);
                        s_ok.refresh();
                    })),
            )
            .into()
    })
}

fn build_dimstyle_dialog(state: Rc<StudioAppState>) -> Element {
    let s_iso = Rc::clone(&state);
    let s_arch = Rc::clone(&state);
    let s_mech = Rc::clone(&state);
    let s_ok = Rc::clone(&state);
    let s_cancel = Rc::clone(&state);

    stack_panel()
        .spacing(10.0)
        .child(muted_header("Dimension Style Presets"))
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(chrome_btn("ISO-25 (Text 2.5 / Arrow 2.5)", move || {
                    s_iso.dim_text_height.set("2.5".to_string());
                    s_iso.dim_arrow_size.set("2.5".to_string());
                    {
                        let mut c = s_iso.controller.borrow_mut();
                        c.aids.text_height = 2.5;
                        c.dim_text_height = 2.5;
                        c.dim_arrow_size = 2.5;
                    }
                    s_iso.refresh();
                }))
                .child(chrome_btn("Architectural (Text 3.5 / Tick 2.0)", move || {
                    s_arch.dim_text_height.set("3.5".to_string());
                    s_arch.dim_arrow_size.set("2.0".to_string());
                    {
                        let mut c = s_arch.controller.borrow_mut();
                        c.aids.text_height = 3.5;
                        c.dim_text_height = 3.5;
                        c.dim_arrow_size = 2.0;
                    }
                    s_arch.refresh();
                }))
                .child(chrome_btn("Mechanical (Text 2.0 / Arrow 1.8)", move || {
                    s_mech.dim_text_height.set("2.0".to_string());
                    s_mech.dim_arrow_size.set("1.8".to_string());
                    {
                        let mut c = s_mech.controller.borrow_mut();
                        c.aids.text_height = 2.0;
                        c.dim_text_height = 2.0;
                        c.dim_arrow_size = 1.8;
                    }
                    s_mech.refresh();
                })),
        )
        .child(muted_header("Dimension Text Height & Arrowhead Size"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .child(
                    text_block()
                        .text("Text Height:")
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_primary())),
                )
                .child(text_box().width(90.0).height(25.0).text(state.dim_text_height.two_way()))
                .child(
                    text_block()
                        .text("Arrow Size:")
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_primary())),
                )
                .child(text_box().width(90.0).height(25.0).text(state.dim_arrow_size.two_way())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(chrome_btn("Cancel", move || {
                    s_cancel.modal.set(StudioModal::None);
                }))
                .child(accent_btn("Set Current", move || {
                    let mut c = s_ok.controller.borrow_mut();
                    if let Ok(h) = s_ok.dim_text_height.get_untracked().trim().parse::<f64>()
                        && h.is_finite()
                        && h > 0.0
                    {
                        let clamped = h.clamp(0.2, 200.0);
                        c.aids.text_height = clamped;
                        c.dim_text_height = clamped;
                    }
                    if let Ok(a) = s_ok.dim_arrow_size.get_untracked().trim().parse::<f64>()
                        && a.is_finite()
                        && a >= 0.0
                    {
                        c.dim_arrow_size = a.clamp(0.0, 200.0);
                    }
                    let (dt, da) = (c.dim_text_height, c.dim_arrow_size);
                    c.log_info(format!(
                        "Updated Dimension Style (DIMTXT={dt:.2}, DIMASZ={da:.2})."
                    ));
                    drop(c);
                    s_ok.modal.set(StudioModal::None);
                    s_ok.refresh();
                })),
        )
        .into()
}

fn build_page_setup_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let cur_paper = s_dyn.plot_paper_size.get();
        let cur_orient = s_dyn.plot_orientation.get();
        let cur_scale = s_dyn.plot_scale.get();
        let cur_style = s_dyn.plot_style.get();
        let active_layout = s_dyn.controller.borrow().active_doc().active_layout.clone();

        let mut paper_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
        for p in [
            "ISO A4 (297 × 210 mm)",
            "ISO A3 (420 × 297 mm)",
            "ISO A2 (594 × 420 mm)",
            "ANSI B (17 × 11 in)",
            "ARCH D (36 × 24 in)",
        ] {
            let s = Rc::clone(&s_dyn);
            paper_row = paper_row.child(if cur_paper == p {
                accent_btn(p, move || s.plot_paper_size.set(p.to_string()))
            } else {
                chrome_btn(p, move || s.plot_paper_size.set(p.to_string()))
            });
        }

        let mut orient_row = wrap_panel().item_spacing(5.0);
        for o in ["Landscape", "Portrait"] {
            let s = Rc::clone(&s_dyn);
            orient_row = orient_row.child(if cur_orient == o {
                accent_btn(o, move || s.plot_orientation.set(o.to_string()))
            } else {
                chrome_btn(o, move || s.plot_orientation.set(o.to_string()))
            });
        }

        let mut scale_row = wrap_panel().item_spacing(5.0);
        for sc in ["Fit to Paper", "1:1", "1:10", "1:50", "1:100"] {
            let s = Rc::clone(&s_dyn);
            scale_row = scale_row.child(if cur_scale == sc {
                accent_btn(sc, move || s.plot_scale.set(sc.to_string()))
            } else {
                chrome_btn(sc, move || s.plot_scale.set(sc.to_string()))
            });
        }

        let mut style_row = wrap_panel().item_spacing(5.0);
        for st in ["monochrome.ctb", "color.ctb", "grayscale.ctb"] {
            let s = Rc::clone(&s_dyn);
            style_row = style_row.child(if cur_style == st {
                accent_btn(st, move || s.plot_style.set(st.to_string()))
            } else {
                chrome_btn(st, move || s.plot_style.set(st.to_string()))
            });
        }

        let s_svg = Rc::clone(&s_dyn);
        let s_png = Rc::clone(&s_dyn);
        let s_ok = Rc::clone(&s_dyn);
        stack_panel()
            .spacing(9.0)
            .child(muted_header(&format!("Page Setup — Active Layout: {active_layout}")))
            .child(muted_header("Paper Size"))
            .child(paper_row)
            .child(muted_header("Drawing Orientation"))
            .child(orient_row)
            .child(muted_header("Plot Scale"))
            .child(scale_row)
            .child(muted_header("Plot Style Table (CTB)"))
            .child(style_row)
            .child(
                wrap_panel()
                    .item_spacing(6.0)
                    .child(accent_btn("Plot to SVG Vector…", move || {
                        s_svg.modal.set(StudioModal::None);
                        s_svg.save_file_as_native(Some("svg"));
                    }))
                    .child(chrome_btn(
                        &format!(
                            "Plot to PNG Raster ({}×{})…",
                            s_dyn.plot_png_dimensions().0,
                            s_dyn.plot_png_dimensions().1
                        ),
                        move || {
                            s_png.modal.set(StudioModal::None);
                            s_png.save_file_as_native(Some("png"));
                        },
                    ))
                    .child(chrome_btn("Save Setup", move || {
                        s_ok.controller.borrow_mut().log_info(format!(
                            "Page Setup saved: {} · {} · {} · {}",
                            s_ok.plot_paper_size.get_untracked(),
                            s_ok.plot_orientation.get_untracked(),
                            s_ok.plot_scale.get_untracked(),
                            s_ok.plot_style.get_untracked(),
                        ));
                        s_ok.modal.set(StudioModal::None);
                        s_ok.refresh();
                    })),
            )
            .into()
    })
}

fn build_rename_layout_dialog(state: Rc<StudioAppState>) -> Element {
    let target = state.rename_layout_target.get_untracked();
    let s_ok = Rc::clone(&state);
    let s_enter = Rc::clone(&state);
    let s_cancel = Rc::clone(&state);
    let t_ok = target.clone();
    let t_enter = target.clone();
    stack_panel()
        .spacing(10.0)
        .child(muted_header(&format!("Rename Layout \"{target}\"")))
        .child(
            text_box()
                .height(28.0)
                .placeholder_text("New layout name…")
                .text(state.rename_layout_input.two_way())
                .with(move |tb| {
                    let se = Rc::clone(&s_enter);
                    let te = t_enter.clone();
                    let _ = tb.add_handler_with(
                        InputElement::key_down_event(),
                        move |_, e| {
                            if e.key == Key::Return {
                                let next = se.rename_layout_input.get_untracked();
                                if !next.trim().is_empty() {
                                    se.controller.borrow_mut().rename_layout(&te, next.trim());
                                    se.modal.set(StudioModal::None);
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
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(chrome_btn("Cancel", move || {
                    s_cancel.modal.set(StudioModal::None);
                }))
                .child(accent_btn("Rename Layout", move || {
                    let next = s_ok.rename_layout_input.get_untracked();
                    if !next.trim().is_empty() {
                        s_ok.controller.borrow_mut().rename_layout(&t_ok, next.trim());
                        s_ok.modal.set(StudioModal::None);
                        s_ok.refresh();
                    }
                })),
        )
        .into()
}

fn build_script_runner_dialog(state: Rc<StudioAppState>) -> Element {
    let s_load = Rc::clone(&state);
    let s_save = Rc::clone(&state);
    let s_hist = Rc::clone(&state);
    let s_run = Rc::clone(&state);
    let s_step = Rc::clone(&state);
    let s_resume = Rc::clone(&state);
    let s_clr = Rc::clone(&state);
    let s_diag = Rc::clone(&state);

    let mut samples_row = wrap_panel().item_spacing(4.0).line_spacing(4.0);
    for sample in netdxf_shadow_studio_ui::built_in_sample_scripts() {
        let s_p = Rc::clone(&state);
        samples_row = samples_row.child(chrome_btn(sample.name, move || {
            s_p.script_text.set(sample.source.to_string());
            s_p.script_status_summary
                .set(format!("Loaded sample '{}': {}", sample.name, sample.description));
        }));
    }

    stack_panel()
        .spacing(8.0)
        .child(muted_header("Built-in Sample Scripts (.scr)"))
        .child(samples_row)
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(chrome_btn("Load .scr File…", move || {
                    s_load.open_script_file_native();
                }))
                .child(chrome_btn("Save .scr File…", move || {
                    s_save.save_file_as_native(Some("scr"));
                }))
                .child(chrome_btn("Import Command History", move || {
                    let hist = s_hist.controller.borrow().command_input_history.clone();
                    let scr = netdxf_shadow_studio_ui::export_history_as_script(&hist);
                    s_hist.script_text.set(scr);
                    s_hist.script_status_summary.set(format!(
                        "Imported {} command history line(s).",
                        hist.len()
                    ));
                }))
                .child(chrome_btn("Clear", move || {
                    s_clr.script_text.set(String::new());
                    s_clr.controller.borrow_mut().script_session = None;
                    s_clr.script_status_summary.set("Cleared script editor.".to_string());
                })),
        )
        .child(muted_header("Script Source (; comments, blank line = Enter, DELAY, PAUSE, RSCRIPT)"))
        .child(
            text_box()
                .height(210.0)
                .accepts_return(true)
                .placeholder_text("; Enter CAD .scr commands (one per line or space-separated)…")
                .text(state.script_text.two_way()),
        )
        .child(
            wrap_panel()
                .item_spacing(6.0)
                .child(accent_btn("Run Script", move || {
                    let src = s_run.script_text.get_untracked();
                    let res = s_run
                        .controller
                        .borrow_mut()
                        .run_script_source("editor.scr", &src);
                    s_run.drain_pending_ui_actions();
                    s_run.script_status_summary.set(format!(
                        "{} — {} line(s), {} command(s), {} error(s).",
                        if res.completed { "Completed" } else { "Paused" },
                        res.lines_executed,
                        res.commands_executed,
                        res.errors.len()
                    ));
                    s_run.refresh();
                }))
                .child(chrome_btn("Step 1 Line", move || {
                    let has_session = s_step
                        .controller
                        .borrow()
                        .script_session
                        .as_ref()
                        .is_some_and(|sess| !sess.is_finished());
                    if !has_session {
                        let src = s_step.script_text.get_untracked();
                        s_step.controller.borrow_mut().script_session = Some(
                            netdxf_shadow_studio_ui::ScriptSession::new("editor.scr", &src),
                        );
                    }
                    let res = s_step.controller.borrow_mut().step_script_session();
                    s_step.drain_pending_ui_actions();
                    let cur = s_step
                        .controller
                        .borrow()
                        .script_session
                        .as_ref()
                        .map(|sess| (sess.cursor, sess.lines.len()))
                        .unwrap_or((0, 0));
                    s_step.script_status_summary.set(format!(
                        "Stepped line {}/{} ({} cmd(s), {} err(s)).",
                        cur.0,
                        cur.1,
                        res.commands_executed,
                        res.errors.len()
                    ));
                    s_step.refresh();
                }))
                .child(chrome_btn("Resume", move || {
                    let res = s_resume.controller.borrow_mut().resume_script_session(false);
                    s_resume.drain_pending_ui_actions();
                    s_resume.script_status_summary.set(format!(
                        "{} — {} line(s), {} command(s), {} error(s).",
                        if res.completed { "Completed" } else { "Paused" },
                        res.lines_executed,
                        res.commands_executed,
                        res.errors.len()
                    ));
                    s_resume.refresh();
                })),
        )
        .child(dynamic(move || -> Element {
            let _ = s_diag.rev.get();
            let summary = s_diag.script_status_summary.get();
            let errors = s_diag
                .controller
                .borrow()
                .script_session
                .as_ref()
                .map(|sess| sess.errors.clone())
                .unwrap_or_default();
            let mut box_col = stack_panel().spacing(3.0).child(
                text_block()
                    .text(summary)
                    .font_size(11.0)
                    .foreground(Some(if errors.is_empty() {
                        theme::brush_rgb(theme::COLOR_CMD_OK)
                    } else {
                        theme::brush_rgb(theme::COLOR_CMD_ERR)
                    })),
            );
            for err in errors.iter().take(6) {
                box_col = box_col.child(
                    text_block()
                        .text(format!(
                            "Line {}: '{}' -> {}",
                            err.line_number, err.line_text, err.message
                        ))
                        .font_size(10.0)
                        .foreground(Some(theme::brush_rgb(theme::COLOR_CMD_ERR))),
                );
            }
            border()
                .background(Some(brush_bg_card()))
                .border_brush(Some(brush_border()))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                .padding(Thickness::uniform(8.0))
                .child(box_col)
                .into()
        }))
        .into()
}

fn build_sysvars_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    let s_reset = Rc::clone(&state);
    let s_enter = Rc::clone(&state);

    stack_panel()
        .spacing(8.0)
        .child(
            text_box()
                .height(26.0)
                .placeholder_text("Filter system variables (supports wildcards e.g. FIL*, OS*, DIM*)…")
                .text(state.sysvar_filter.two_way()),
        )
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let filt = s_dyn.sysvar_filter.get();
            let sel_name = s_dyn.sysvar_selected.get();
            let pat = if filt.trim().is_empty() {
                "*".to_string()
            } else if filt.contains('*') || filt.contains('?') {
                filt.trim().to_string()
            } else {
                format!("*{}*", filt.trim())
            };
            let list = s_dyn.controller.borrow().list_sysvars(&pat);
            let rows: Vec<Rc<TableRow3>> = list
                .iter()
                .map(|(entry, val)| {
                    let ro = if entry.read_only { " [RO]" } else { "" };
                    Rc::new(TableRow3 {
                        key: entry.name.to_string(),
                        col1: format!("{}{ro}", entry.name),
                        col2: val.clone(),
                        col3: entry.description.to_string(),
                    })
                })
                .collect();
            let selected_desc = netdxf_shadow_studio_ui::SysVarRegistry::lookup(&sel_name)
                .map(|e| {
                    format!(
                        "{} ({}, default={}{}) — {}",
                        e.name,
                        e.category,
                        e.default_str,
                        if e.read_only { ", READ-ONLY" } else { "" },
                        e.description
                    )
                })
                .unwrap_or_else(|| "Select a system variable row above to inspect or edit.".to_string());
            let s_pick = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(6.0)
                .child(muted_header(&format!("System Variables ({} matching)", rows.len())))
                .child(
                    border()
                        .height(270.0)
                        .child(build_table3_treedatagrid(
                            ("Variable", "Value", "Description"),
                            (
                                GridLength::from_pixels(145.0),
                                GridLength::from_pixels(90.0),
                                GridLength::new(1.0, GridUnitType::Star),
                            ),
                            rows,
                            Some(Rc::new(move |var_name| {
                                let cur = s_pick
                                    .controller
                                    .borrow()
                                    .get_sysvar(&var_name)
                                    .map(|v| v.to_string())
                                    .unwrap_or_default();
                                s_pick.sysvar_selected.set(var_name);
                                s_pick.sysvar_edit_value.set(cur);
                            })),
                        )),
                )
                .child(
                    text_block()
                        .text(selected_desc)
                        .font_size(10.5)
                        .foreground(Some(brush_text_accent())),
                )
                .into()
        }))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(
                    text_box()
                        .width(200.0)
                        .height(26.0)
                        .placeholder_text("New value…")
                        .text(state.sysvar_edit_value.two_way())
                        .with(move |tb| {
                            let s = Rc::clone(&s_enter);
                            let _ = tb.add_handler_with(
                                InputElement::key_down_event(),
                                move |_, e| {
                                    if e.key == Key::Return {
                                        let name = s.sysvar_selected.get_untracked();
                                        let val = s.sysvar_edit_value.get_untracked();
                                        let res = s.controller.borrow_mut().set_sysvar(&name, &val);
                                        match res {
                                            Ok(m) => s.controller.borrow_mut().log_info(m),
                                            Err(err) => s.controller.borrow_mut().log_error(err),
                                        }
                                        s.refresh();
                                        e.set_handled(true);
                                    }
                                },
                                RoutingStrategies::TUNNEL,
                                false,
                            );
                        }),
                )
                .child(accent_btn("Apply Value", move || {
                    let name = s_apply.sysvar_selected.get_untracked();
                    let val = s_apply.sysvar_edit_value.get_untracked();
                    let res = s_apply.controller.borrow_mut().set_sysvar(&name, &val);
                    match res {
                        Ok(m) => s_apply.controller.borrow_mut().log_info(m),
                        Err(err) => s_apply.controller.borrow_mut().log_error(err),
                    }
                    s_apply.refresh();
                }))
                .child(chrome_btn("Reset to Default", move || {
                    let name = s_reset.sysvar_selected.get_untracked();
                    if let Some(entry) = netdxf_shadow_studio_ui::SysVarRegistry::lookup(&name) {
                        let res = s_reset
                            .controller
                            .borrow_mut()
                            .set_sysvar(&name, entry.default_str);
                        match res {
                            Ok(m) => {
                                s_reset.sysvar_edit_value.set(entry.default_str.to_string());
                                s_reset.controller.borrow_mut().log_info(m);
                            }
                            Err(err) => s_reset.controller.borrow_mut().log_error(err),
                        }
                        s_reset.refresh();
                    }
                })),
        )
        .into()
}

fn build_dwgprops_dialog(state: Rc<StudioAppState>) -> Element {
    let (title, path_str, dirty, entities, layers, blocks, layouts, rev) = {
        let c = state.controller.borrow();
        let doc = c.active_doc();
        let snap = doc.studio.current_snapshot();
        (
            doc.title.clone(),
            doc.file_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(Unsaved drawing)".to_string()),
            doc.dirty,
            snap.entity_ids.len(),
            doc.studio.layers().len(),
            doc.studio.blocks().len(),
            doc.studio.layouts().len(),
            snap.revision,
        )
    };
    let s_save = Rc::clone(&state);
    let s_cancel = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(muted_header("Drawing Statistics"))
        .child(
            border()
                .background(Some(brush_bg_card()))
                .border_brush(Some(brush_border()))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                .padding(Thickness::uniform(8.0))
                .child(
                    stack_panel()
                        .spacing(3.0)
                        .child(text_block().text(format!("Document: {title}{}", if dirty { " (modified)" } else { "" })).font_size(11.5).foreground(Some(brush_text_bright())))
                        .child(text_block().text(format!("Location: {path_str}")).font_size(10.5).foreground(Some(brush_text_muted())))
                        .child(text_block().text(format!("Entities: {entities}  ·  Layers: {layers}  ·  Blocks: {blocks}  ·  Layouts: {layouts}  ·  Rev: r{rev}")).font_size(11.0).foreground(Some(brush_text_accent()))),
                ),
        )
        .child(muted_header("Summary Metadata"))
        .child(text_box().height(26.0).placeholder_text("Title…").text(state.dwg_props_title.two_way()))
        .child(text_box().height(26.0).placeholder_text("Subject…").text(state.dwg_props_subject.two_way()))
        .child(text_box().height(26.0).placeholder_text("Author…").text(state.dwg_props_author.two_way()))
        .child(text_box().height(26.0).placeholder_text("Keywords…").text(state.dwg_props_keywords.two_way()))
        .child(
            text_box()
                .height(70.0)
                .accepts_return(true)
                .placeholder_text("Comments / project notes…")
                .text(state.dwg_props_comments.two_way()),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(chrome_btn("Cancel", move || {
                    s_cancel.modal.set(StudioModal::None);
                }))
                .child(accent_btn("Save Properties", move || {
                    {
                        let mut c = s_save.controller.borrow_mut();
                        c.drawing_props.title = s_save.dwg_props_title.get_untracked();
                        c.drawing_props.subject = s_save.dwg_props_subject.get_untracked();
                        c.drawing_props.author = s_save.dwg_props_author.get_untracked();
                        c.drawing_props.keywords = s_save.dwg_props_keywords.get_untracked();
                        c.drawing_props.comments = s_save.dwg_props_comments.get_untracked();
                        c.active_doc_mut().dirty = true;
                        c.log_info("Saved Drawing Properties metadata (DWGPROPS).");
                    }
                    s_save.modal.set(StudioModal::None);
                    s_save.refresh();
                })),
        )
        .into()
}
