use crate::chrome::{accent_btn, chrome_btn, muted_header};
use crate::grids::{build_table3_treedatagrid, flatten_json_to_table_rows};
use crate::state::{
    brush_accent, brush_bg_card, brush_border, brush_text_accent, brush_text_muted,
    brush_text_primary, solid_brush, with_ui_thread_state, StudioAppState, StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use ferroui_base::{CornerRadius, Thickness};
use ferroui_cad_controls::theme;
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_view::prelude::*;
use netdxf::header::DxfVersion;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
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
    let s_open = Rc::clone(&state);
    let s_font = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Enter path to a .dxf, .dwg, or .shx file (or browse native OS picker):")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.file_path_input.two_way()))
        .child(
            wrap_panel()
                .child(chrome_btn("Browse OS Picker…", move || {
                    spawn_native_open_file_picker();
                }))
                .child(accent_btn("Open Drawing", move || {
                    let path_str = s_open.file_path_input.get();
                    let res = s_open
                        .controller
                        .borrow_mut()
                        .open_file_path(Path::new(&path_str));
                    if let Err(e) = res {
                        s_open.controller.borrow_mut().log_error(e);
                    } else {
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
    let s_browse = Rc::clone(&state);
    let s_ascii = Rc::clone(&state);
    let s_bin = Rc::clone(&state);
    let s_r12 = Rc::clone(&state);
    let s_dwg = Rc::clone(&state);
    let s_svg = Rc::clone(&state);
    let s_png = Rc::clone(&state);
    let s_json = Rc::clone(&state);
    let s_all = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Target output path:")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(390.0).text(state.file_path_input.two_way()))
                .child(chrome_btn("Save As…", move || {
                    let cur = s_browse.file_path_input.get_untracked();
                    let default_name = Path::new(&cur)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("drawing.dxf")
                        .to_string();
                    spawn_native_save_file_picker(default_name);
                })),
        )
        .child(muted_header("Save Drawing"))
        .child(
            wrap_panel()
                .child(accent_btn("DXF ASCII (2018)", move || {
                    let p = s_ascii.file_path_input.get();
                    let res = s_ascii.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfAscii,
                        Some(DxfVersion::AutoCad2018),
                    );
                    if let Err(e) = res {
                        s_ascii.controller.borrow_mut().log_error(e);
                    } else {
                        s_ascii.modal.set(StudioModal::None);
                    }
                    s_ascii.refresh();
                }))
                .child(chrome_btn("DXF Binary (2018)", move || {
                    let p = s_bin.file_path_input.get();
                    let res = s_bin.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfBinary,
                        Some(DxfVersion::AutoCad2018),
                    );
                    if let Err(e) = res {
                        s_bin.controller.borrow_mut().log_error(e);
                    } else {
                        s_bin.modal.set(StudioModal::None);
                    }
                    s_bin.refresh();
                }))
                .child(chrome_btn("DXF R12 (ASCII)", move || {
                    let p = s_r12.file_path_input.get();
                    let res = s_r12.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfAscii,
                        Some(DxfVersion::AutoCad12),
                    );
                    if let Err(e) = res {
                        s_r12.controller.borrow_mut().log_error(e);
                    } else {
                        s_r12.modal.set(StudioModal::None);
                    }
                    s_r12.refresh();
                }))
                .child(chrome_btn("Save DWG", move || {
                    let p = s_dwg.file_path_input.get();
                    let dwg_p = if p.to_ascii_lowercase().ends_with(".dwg") {
                        p
                    } else {
                        format!("{p}.dwg")
                    };
                    let res = s_dwg.controller.borrow_mut().save_active_file(
                        Path::new(&dwg_p),
                        DrawingEncoding::Dwg,
                        Some(DxfVersion::AutoCad2018),
                    );
                    if let Err(e) = res {
                        s_dwg.controller.borrow_mut().log_error(e);
                    } else {
                        s_dwg.modal.set(StudioModal::None);
                    }
                    s_dwg.refresh();
                }))
                .child(chrome_btn("Save All Open", move || {
                    s_all.controller.borrow_mut().dispatch_catalog_target("SAVEALL", "");
                    s_all.modal.set(StudioModal::None);
                    s_all.refresh();
                })),
        )
        .child(muted_header("Export Views & Data"))
        .child(
            wrap_panel()
                .child(chrome_btn("Export SVG", move || {
                    let p = s_svg.file_path_input.get();
                    let res = s_svg.controller.borrow_mut().export_active_svg(Path::new(&p));
                    if let Err(e) = res {
                        s_svg.controller.borrow_mut().log_error(e);
                    } else {
                        s_svg.modal.set(StudioModal::None);
                    }
                    s_svg.refresh();
                }))
                .child(chrome_btn("Export PNG (1600×1000)", move || {
                    let p = s_png.file_path_input.get();
                    let png_path = if p.ends_with(".png") { p } else { format!("{p}.png") };
                    let res = s_png
                        .controller
                        .borrow_mut()
                        .export_active_png(Path::new(&png_path), 1600, 1000);
                    if let Err(e) = res {
                        s_png.controller.borrow_mut().log_error(e);
                    } else {
                        s_png.modal.set(StudioModal::None);
                    }
                    s_png.refresh();
                }))
                .child(chrome_btn("Export Snapshot JSON", move || {
                    let p = s_json.file_path_input.get();
                    let jp = if p.ends_with(".json") { p } else { format!("{p}.json") };
                    let res = s_json
                        .controller
                        .borrow()
                        .export_active_snapshot_json(Path::new(&jp));
                    if let Err(e) = res {
                        s_json.controller.borrow_mut().log_error(e);
                    } else {
                        s_json.modal.set(StudioModal::None);
                    }
                    s_json.refresh();
                })),
        )
        .into()
}

fn dispatch_command_search_target(state: &StudioAppState, target: &str) {
    match target {
        "OPEN" | "LOADFONT" => state.modal.set(StudioModal::OpenFile),
        "SAVE" | "SAVEBIN" | "SAVER12" | "EXPORTSVG" => state.modal.set(StudioModal::SaveFile),
        "DEMO" => state.modal.set(StudioModal::SamplePicker),
        "OPTIONS" => state.modal.set(StudioModal::DraftingSettings),
        "HELP" => state.modal.set(StudioModal::Help),
        "HATCH" => state.modal.set(StudioModal::HatchSettings),
        "LAYERSTATE" => state.modal.set(StudioModal::LayerStateTransfer),
        "LINETYPE" => state.modal.set(StudioModal::LinetypeManager),
        "STYLE" => state.modal.set(StudioModal::TextStyleManager),
        "BATTMAN" | "EATTEDIT" => state.modal.set(StudioModal::BlockManagerDialog),
        "AGENTS" => {
            state.modal.set(StudioModal::None);
            state.toggle_agent_dock();
        }
        _ => {
            state
                .controller
                .borrow_mut()
                .dispatch_catalog_target(target, "");
            state.modal.set(StudioModal::None);
            if matches!(
                target,
                "PROPERTIES"
                    | "LAYER"
                    | "BLOCKS"
                    | "SYMBOLS"
                    | "EXPLORER"
                    | "GRAPH"
                    | "REFERENCES"
                    | "AUDIT"
                    | "MODULES"
                    | "WORKSPACES"
                    | "EDITPREVIEWS"
                    | "WORKFLOWS"
                    | "DIAGNOSTICS"
            ) {
                state.sync_dock_active_palette();
            } else if matches!(target, "CLEANSCREEN" | "TOGGLEPALETTES") {
                state.sync_dock_layout();
            }
            state.refresh();
        }
    }
}

fn build_command_search(state: Rc<StudioAppState>) -> Element {
    let s_list = Rc::clone(&state);
    let s_enter = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_box()
                .text(state.cmd_search_query.two_way())
                .with(move |tb| {
                    let s = Rc::clone(&s_enter);
                    let _ = tb.add_handler_with(
                        InputElement::key_down_event(),
                        move |_, e| {
                            if e.key == Key::Return {
                                let q = s.cmd_search_query.get_untracked();
                                if let Some(top) = StudioCommandCatalog::search(&q, 1).first() {
                                    dispatch_command_search_target(&s, top.target);
                                    e.set_handled(true);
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
            let hits = StudioCommandCatalog::search(&q, 18);
            let mut col = stack_panel().spacing(3.0);
            for entry in hits {
                let s_run = Rc::clone(&s_list);
                let target = entry.target;
                let label = format!(
                    "[{}] {} ({}) — {}",
                    entry.category, entry.label, entry.target, entry.description
                );
                col = col.child(chrome_btn(&label, move || {
                    dispatch_command_search_target(&s_run, target);
                }));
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
        let s_p1 = Rc::clone(&s_dyn);
        let s_p2 = Rc::clone(&s_dyn);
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
                    .child(text_block().text(format!("{} {}", if on { "☑" } else { "☐" }, label)).font_size(10.5)),
            );
        }

        stack_panel()
            .spacing(8.0)
            .child(muted_header("Running OSNAP Modes (9 Geometric Modes)"))
            .child(osnap_wrap)
            .child(muted_header("Grid, Snap, Polar & Geometry Defaults"))
            .child(
                wrap_panel()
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
            .child(
                wrap_panel()
                    .child(text_block().text(format!("Polar: {:.0}° ", aids.polar_angle_deg)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
                    .child(chrome_btn("15°", move || {
                        s_p1.controller.borrow_mut().aids.polar_angle_deg = 15.0;
                        s_p1.refresh();
                    }))
                    .child(chrome_btn("45°", move || {
                        s_p2.controller.borrow_mut().aids.polar_angle_deg = 45.0;
                        s_p2.refresh();
                    }))
                    .child(text_block().text(format!("  Fillet R={:.1} ", aids.fillet_radius)).font_size(11.0).foreground(Some(brush_text_primary())).vertical_alignment(VerticalAlignment::Center))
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
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let (pat, sc, ang) = {
            let c = s_dyn.controller.borrow();
            (c.aids.hatch_pattern.clone(), c.aids.hatch_scale, c.aids.hatch_angle_deg)
        };
        let mut pat_row = wrap_panel();
        for p in ["ANSI31", "SOLID", "CROSS", "DOTS", "ANSI37", "DASH", "LINE"] {
            let s = Rc::clone(&s_dyn);
            let is_on = pat == p;
            pat_row = pat_row.child(
                button()
                    .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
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
        let s_apply = Rc::clone(&s_dyn);
        stack_panel()
            .spacing(8.0)
            .child(muted_header("Hatch Pattern"))
            .child(pat_row)
            .child(
                text_block()
                    .text(format!("Active: {pat} · Scale={sc:.2} · Angle={ang:.1}°"))
                    .font_size(11.5)
                    .foreground(Some(brush_text_primary())),
            )
            .child(
                wrap_panel()
                    .child(chrome_btn("Scale ÷2", move || {
                        let mut c = s_sc1.controller.borrow_mut();
                        c.aids.hatch_scale = (c.aids.hatch_scale * 0.5).max(0.1);
                        drop(c);
                        s_sc1.refresh();
                    }))
                    .child(chrome_btn("Scale ×2", move || {
                        let mut c = s_sc2.controller.borrow_mut();
                        c.aids.hatch_scale = (c.aids.hatch_scale * 2.0).min(50.0);
                        drop(c);
                        s_sc2.refresh();
                    }))
                    .child(chrome_btn("Angle -15°", move || {
                        let mut c = s_a1.controller.borrow_mut();
                        c.aids.hatch_angle_deg = (c.aids.hatch_angle_deg - 15.0).rem_euclid(360.0);
                        drop(c);
                        s_a1.refresh();
                    }))
                    .child(chrome_btn("Angle +15°", move || {
                        let mut c = s_a2.controller.borrow_mut();
                        c.aids.hatch_angle_deg = (c.aids.hatch_angle_deg + 15.0) % 360.0;
                        drop(c);
                        s_a2.refresh();
                    }))
                    .child(accent_btn("Apply to Selected Hatch", move || {
                        s_apply.controller.borrow_mut().apply_hatch_edit_to_selection();
                        s_apply.modal.set(StudioModal::None);
                        s_apply.refresh();
                    })),
            )
            .into()
    })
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
        .child(muted_header("Rename Block Definition"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(160.0).text(state.new_block_name.two_way()))
                .child(text_box().width(160.0).text(state.rename_block_new.two_way()))
                .child(accent_btn("Rename", move || {
                    let old_n = s_ren.new_block_name.get_untracked();
                    let new_n = s_ren.rename_block_new.get_untracked();
                    s_ren.controller.borrow_mut().rename_block(&old_n, &new_n);
                    s_ren.refresh();
                })),
        )
        .child(muted_header("Edit Insert Attribute (EATTEDIT) / ATTSYNC"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(text_box().width(150.0).text(state.attr_edit_id.two_way()))
                .child(text_box().width(150.0).text(state.attr_edit_value.two_way()))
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
            stack_panel()
                .spacing(8.0)
                .child(muted_header("Selected Insert Attributes"))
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
                            None,
                        )),
                )
                .child(muted_header("Block Library Summary"))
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
                            None,
                        )),
                )
                .into()
        }))
        .into()
}

fn build_command_text_window(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let lines: Vec<String> = s_dyn
            .controller
            .borrow()
            .command_log
            .iter()
            .map(|e| format!("[{}] {}", e.kind, e.text))
            .collect();
        let mut col = stack_panel().spacing(2.0);
        for line in lines {
            col = col.child(
                text_block()
                    .text(line)
                    .font_size(10.5)
                    .foreground(Some(brush_text_primary())),
            );
        }
        col.into()
    })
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

/// Spawns the native OS Open File picker on a background thread so the FerroUI message loop
/// stays responsive, then dispatches the chosen path back onto the UI thread.
fn spawn_native_open_file_picker() {
    std::thread::spawn(move || {
        if let Some(chosen) = pick_native_open_file() {
            Dispatcher::ui_thread().post(
                Box::new(move || {
                    with_ui_thread_state(|state| {
                        state.file_path_input.set(chosen);
                    });
                }),
                DispatcherPriority::NORMAL,
            );
        }
    });
}

/// Spawns the native OS Save File picker on a background thread so the FerroUI message loop
/// stays responsive, then dispatches the chosen path back onto the UI thread.
fn spawn_native_save_file_picker(default_name: String) {
    std::thread::spawn(move || {
        if let Some(chosen) = pick_native_save_file(&default_name) {
            Dispatcher::ui_thread().post(
                Box::new(move || {
                    with_ui_thread_state(|state| {
                        state.file_path_input.set(chosen);
                    });
                }),
                DispatcherPriority::NORMAL,
            );
        }
    });
}

/// Cross-platform native Open File picker (macOS `osascript`, Linux `zenity`, Windows PowerShell).
fn pick_native_open_file() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args([
                "-e",
                "POSIX path of (choose file with prompt \"Open DXF, DWG, or SHX file\")",
            ])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("zenity")
            .args(["--file-selection", "--title=Open DXF, DWG, or SHX file"])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.OpenFileDialog; if ($f.ShowDialog() -eq 'OK') { $f.FileName }",
            ])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

/// Cross-platform native Save File picker.
fn pick_native_save_file(default_name: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let safe_name: String = default_name
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| match c {
                '"' | '\\' => '_',
                other => other,
            })
            .collect();
        let script = format!(
            "POSIX path of (choose file name with prompt \"Save CAD Drawing\" default name \"{safe_name}\")"
        );
        let out = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--save",
                &format!("--filename={default_name}"),
                "--title=Save CAD Drawing",
            ])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let safe_name: String = default_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            .collect();
        let cmd = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.SaveFileDialog; $f.FileName = '{safe_name}'; if ($f.ShowDialog() -eq 'OK') {{ $f.FileName }}"
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &cmd])
            .output()
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = default_name;
        None
    }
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
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let cur_lt = s_dyn.linetype_scale.get();
        let summary = s_dyn.controller.borrow().list_resources_summary();
        let rows = flatten_json_to_table_rows(&summary, 160);
        let s1 = Rc::clone(&s_dyn);
        let s2 = Rc::clone(&s_dyn);
        let s3 = Rc::clone(&s_dyn);
        stack_panel()
            .spacing(8.0)
            .child(muted_header(&format!("Global Linetype Scale (LTSCALE): {cur_lt:.2}")))
            .child(
                stack_panel()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .child(chrome_btn("0.5×", move || {
                        s1.linetype_scale.set(0.5);
                        s1.controller.borrow_mut().set_linetype_scale(0.5);
                        s1.refresh();
                    }))
                    .child(chrome_btn("1.0×", move || {
                        s2.linetype_scale.set(1.0);
                        s2.controller.borrow_mut().set_linetype_scale(1.0);
                        s2.refresh();
                    }))
                    .child(chrome_btn("2.0×", move || {
                        s3.linetype_scale.set(2.0);
                        s3.controller.borrow_mut().set_linetype_scale(2.0);
                        s3.refresh();
                    })),
            )
            .child(muted_header("Drawing Linetypes & Resources"))
            .child(
                border()
                    .height(280.0)
                    .child(build_table3_treedatagrid(
                        ("Category", "Item", "Details"),
                        (
                            GridLength::from_pixels(120.0),
                            GridLength::from_pixels(140.0),
                            GridLength::new(1.0, GridUnitType::Star),
                        ),
                        rows,
                        None,
                    )),
            )
            .into()
    })
}

fn build_text_style_manager_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    let s_apply = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let cur_h = s_dyn.controller.borrow().aids.text_height;
            let s1 = Rc::clone(&s_dyn);
            let s2 = Rc::clone(&s_dyn);
            let s3 = Rc::clone(&s_dyn);
            stack_panel()
                .spacing(6.0)
                .child(muted_header(&format!("Default Text Height: {cur_h:.2}")))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .child(chrome_btn("2.5", move || {
                            s1.controller.borrow_mut().aids.text_height = 2.5;
                            s1.refresh();
                        }))
                        .child(chrome_btn("3.5", move || {
                            s2.controller.borrow_mut().aids.text_height = 3.5;
                            s2.refresh();
                        }))
                        .child(chrome_btn("5.0", move || {
                            s3.controller.borrow_mut().aids.text_height = 5.0;
                            s3.refresh();
                        })),
                )
                .into()
        }))
        .child(muted_header("Default Drafting Text String"))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(text_box().width(360.0).text(state.text_draft_input.two_way()))
                .child(accent_btn("Apply", move || {
                    let v = s_apply.text_draft_input.get_untracked();
                    s_apply.controller.borrow_mut().pending_text = v;
                    s_apply.refresh();
                })),
        )
        .into()
}

fn build_annotation_scale_dialog(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let cur_scale = s_dyn.annotation_scale.get();
        let mut row = wrap_panel();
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
            .child(muted_header(&format!("Active Annotation Scale: 1:{cur_scale:.0}")))
            .child(row)
            .into()
    })
}
