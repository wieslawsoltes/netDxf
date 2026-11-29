use crate::chrome::chrome_btn;
use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_panel, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, solid_brush, StudioAppState,
    StudioModal,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf::header::DxfVersion;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
use netdxf_shadow_studio_ui::StudioCommandCatalog;
use std::path::Path;
use std::rc::Rc;

/// Builds the Modal Overlay host for File Menu, Open/Save/Export, Ctrl+K Command Search,
/// Sample Picker, Drafting Settings, and Help.
pub fn build_modal_overlay(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let modal = s_dyn.modal.get();
        if modal == StudioModal::None {
            return stack_panel().into();
        }
        let (title, body) = match modal {
            StudioModal::FileMenu => ("Drawing Menu", build_file_menu(Rc::clone(&s_dyn))),
            StudioModal::OpenFile => ("Open DXF / DWG / SHX Font", build_open_dialog(Rc::clone(&s_dyn))),
            StudioModal::SaveFile => ("Save / Export Drawing", build_save_dialog(Rc::clone(&s_dyn))),
            StudioModal::CommandSearch => ("Search Commands (Ctrl+K)", build_command_search(Rc::clone(&s_dyn))),
            StudioModal::SamplePicker => ("Open Built-in Sample", build_sample_picker(Rc::clone(&s_dyn))),
            StudioModal::DraftingSettings => ("Drafting & Annotation Settings", build_settings_dialog(Rc::clone(&s_dyn))),
            StudioModal::Help => ("Shadow CAD Studio — Shortcuts & Help", build_help_dialog()),
            StudioModal::None => unreachable!(),
        };

        let s_close = Rc::clone(&s_dyn);
        border()
            .background(Some(solid_brush(0xAA, 0x0A, 0x0C, 0x10)))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .child(
                border()
                    .width(520.0)
                    .max_height(520.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .background(Some(brush_bg_panel()))
                    .border_brush(Some(brush_accent()))
                    .border_thickness(Thickness::uniform(1.5))
                    .child(
                        grid()
                            .row_definitions("Auto,*")
                            .child(
                                border()
                                    .grid_row(0)
                                    .background(Some(brush_bg_chrome()))
                                    .border_brush(Some(brush_border()))
                                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                                    .padding(Thickness::new(12.0, 8.0, 8.0, 8.0))
                                    .child(
                                        grid()
                                            .column_definitions("*,Auto")
                                            .child(
                                                text_block()
                                                    .grid_column(0)
                                                    .text(title)
                                                    .font_size(14.0)
                                                    .foreground(Some(brush_text_accent()))
                                                    .vertical_alignment(VerticalAlignment::Center),
                                            )
                                            .child(
                                                chrome_btn("× Close", move || {
                                                    s_close.modal.set(StudioModal::None);
                                                })
                                                .grid_column(1),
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

fn build_file_menu(state: Rc<StudioAppState>) -> Element {
    let s1 = Rc::clone(&state);
    let s2 = Rc::clone(&state);
    let s3 = Rc::clone(&state);
    let s4 = Rc::clone(&state);
    let s5 = Rc::clone(&state);
    let s6 = Rc::clone(&state);
    stack_panel()
        .spacing(6.0)
        .child(chrome_btn("New Blank Drawing (Ctrl+N)", move || {
            s1.controller.borrow_mut().new_blank_document();
            s1.modal.set(StudioModal::None);
            s1.refresh();
        }))
        .child(chrome_btn("Open DXF / DWG / SHX Font...", move || {
            s2.modal.set(StudioModal::OpenFile);
        }))
        .child(chrome_btn("Open Built-in Sample Drawing...", move || {
            s3.modal.set(StudioModal::SamplePicker);
        }))
        .child(chrome_btn("Save / Export (ASCII, Binary, R12, SVG)...", move || {
            s4.modal.set(StudioModal::SaveFile);
        }))
        .child(chrome_btn("Close Other Drawings", move || {
            s5.controller.borrow_mut().close_other_documents();
            s5.modal.set(StudioModal::None);
            s5.refresh();
        }))
        .child(chrome_btn("Reset Interface Layout", move || {
            s6.controller.borrow_mut().reset_ui();
            s6.modal.set(StudioModal::None);
            s6.refresh();
        }))
        .into()
}

fn build_open_dialog(state: Rc<StudioAppState>) -> Element {
    let s_browse = Rc::clone(&state);
    let s_open = Rc::clone(&state);
    let s_font = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Enter path to a .dxf, .dwg, or .shx file (or click Browse Native Dialog):")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.file_path_input.two_way()))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(chrome_btn("Browse OS Picker...", move || {
                    if let Some(chosen) = pick_native_open_file() {
                        s_browse.file_path_input.set(chosen);
                    }
                }))
                .child(chrome_btn("Open Drawing", move || {
                    let path_str = s_open.file_path_input.get();
                    if let Err(e) = s_open
                        .controller
                        .borrow_mut()
                        .open_file_path(Path::new(&path_str))
                    {
                        s_open.controller.borrow_mut().log_error(e);
                    } else {
                        s_open.modal.set(StudioModal::None);
                    }
                    s_open.refresh();
                }))
                .child(chrome_btn("Load SHX Font", move || {
                    let path_str = s_font.file_path_input.get();
                    if let Err(e) = s_font
                        .controller
                        .borrow_mut()
                        .load_shx_font_file(Path::new(&path_str))
                    {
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
    let s_svg = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Target file path:")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.file_path_input.two_way()))
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(chrome_btn("Save DXF ASCII", move || {
                    let p = s_ascii.file_path_input.get();
                    if let Err(e) = s_ascii.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfAscii,
                        Some(DxfVersion::AutoCad2018),
                    ) {
                        s_ascii.controller.borrow_mut().log_error(e);
                    } else {
                        s_ascii.modal.set(StudioModal::None);
                    }
                    s_ascii.refresh();
                }))
                .child(chrome_btn("Save DXF Binary", move || {
                    let p = s_bin.file_path_input.get();
                    if let Err(e) = s_bin.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfBinary,
                        Some(DxfVersion::AutoCad2018),
                    ) {
                        s_bin.controller.borrow_mut().log_error(e);
                    } else {
                        s_bin.modal.set(StudioModal::None);
                    }
                    s_bin.refresh();
                }))
                .child(chrome_btn("Export R12 DXF", move || {
                    let p = s_r12.file_path_input.get();
                    if let Err(e) = s_r12.controller.borrow_mut().save_active_file(
                        Path::new(&p),
                        DrawingEncoding::DxfAscii,
                        Some(DxfVersion::AutoCad12),
                    ) {
                        s_r12.controller.borrow_mut().log_error(e);
                    } else {
                        s_r12.modal.set(StudioModal::None);
                    }
                    s_r12.refresh();
                }))
                .child(chrome_btn("Export SVG", move || {
                    let p = s_svg.file_path_input.get();
                    if let Err(e) = s_svg.controller.borrow_mut().export_active_svg(Path::new(&p)) {
                        s_svg.controller.borrow_mut().log_error(e);
                    } else {
                        s_svg.modal.set(StudioModal::None);
                    }
                    s_svg.refresh();
                })),
        )
        .into()
}

fn build_command_search(state: Rc<StudioAppState>) -> Element {
    let s_list = Rc::clone(&state);
    stack_panel()
        .spacing(8.0)
        .child(text_box().text(state.cmd_search_query.two_way()))
        .child(dynamic(move || -> Element {
            let q = s_list.cmd_search_query.get();
            let hits = StudioCommandCatalog::search(&q, 18);
            let mut col = stack_panel().spacing(3.0);
            for entry in hits {
                let s_run = Rc::clone(&s_list);
                let target = entry.target;
                col = col.child(
                    button()
                        .background(Some(brush_bg_card()))
                        .foreground(Some(brush_text_primary()))
                        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                        .on_click(move |_| {
                            s_run
                                .controller
                                .borrow_mut()
                                .dispatch_catalog_target(target, "");
                            s_run.modal.set(StudioModal::None);
                            s_run.refresh();
                        })
                        .child(
                            text_block()
                                .text(format!(
                                    "[{}] {} — {} ({})",
                                    entry.category, entry.target, entry.label, entry.shortcut
                                ))
                                .font_size(11.0),
                        ),
                );
            }
            col.into()
        }))
        .into()
}

fn build_sample_picker(state: Rc<StudioAppState>) -> Element {
    let samples = [
        ("pid", "P&ID Process Diagram (tanks, pumps, valves, piping, metadata)"),
        ("electrical", "Electrical Schematic (motors, relays, breakers, buses)"),
        ("piping", "Piping Layout (headers, branches, flanges, valves)"),
        ("blocks", "Blocks & Attributes Sample"),
        ("hatch", "Hatches & Regions Sample"),
        ("line", "Basic CAD Line & Geometry Sample"),
        ("empty", "Empty Blank Drawing"),
    ];
    let mut col = stack_panel().spacing(5.0);
    for (name, desc) in samples {
        let s = Rc::clone(&state);
        col = col.child(chrome_btn(&format!("{name} — {desc}"), move || {
            s.controller.borrow_mut().open_sample_tab(name);
            s.modal.set(StudioModal::None);
            s.refresh();
        }));
    }
    col.into()
}

fn build_settings_dialog(state: Rc<StudioAppState>) -> Element {
    let s_text = Rc::clone(&state);
    let s_grid_inc = Rc::clone(&state);
    let s_grid_dec = Rc::clone(&state);
    let grid_sp = state.controller.borrow().aids.grid_spacing;
    stack_panel()
        .spacing(8.0)
        .child(
            text_block()
                .text("Default Text / MText string for TEXT & MTEXT tools:")
                .font_size(11.5)
                .foreground(Some(brush_text_muted())),
        )
        .child(text_box().text(state.text_draft_input.two_way()))
        .child(chrome_btn("Apply Draft Text", move || {
            let txt = s_text.text_draft_input.get();
            s_text.controller.borrow_mut().pending_text = txt;
            s_text.refresh();
        }))
        .child(
            text_block()
                .text(format!("Grid spacing: {grid_sp:.1} units"))
                .font_size(11.5)
                .foreground(Some(brush_text_primary())),
        )
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .child(chrome_btn("Grid Spacing ÷2", move || {
                    let mut ctrl = s_grid_dec.controller.borrow_mut();
                    ctrl.aids.grid_spacing = (ctrl.aids.grid_spacing * 0.5).max(1.0);
                    drop(ctrl);
                    s_grid_dec.refresh();
                }))
                .child(chrome_btn("Grid Spacing ×2", move || {
                    let mut ctrl = s_grid_inc.controller.borrow_mut();
                    ctrl.aids.grid_spacing = (ctrl.aids.grid_spacing * 2.0).min(1000.0);
                    drop(ctrl);
                    s_grid_inc.refresh();
                })),
        )
        .into()
}

fn build_help_dialog() -> Element {
    let help_text = "\
Viewport Controls:
  • Left Click: Select entity / place drafting point / drag grip
  • Shift + Left Click: Add/remove from selection
  • Left Drag (L→R): Window select (blue, enclosed)
  • Left Drag (R→L): Crossing select (green, intersecting)
  • Middle Drag (or Pan tool): Pan viewport
  • Mouse Wheel: Zoom centered on cursor
  • Right Click / Enter: Finish Polyline/Line/Area or repeat last command
  • Escape: Cancel active tool & clear selection

Keyboard Shortcuts:
  • Ctrl+K: Command Palette Search   • F1: Help
  • Ctrl+Z / Ctrl+Y: Undo / Redo     • Delete: Erase selection
  • Ctrl+N: New Drawing              • Ctrl+0: Clean Screen
  • Ctrl+1: Properties Palette       • Ctrl+9: Toggle Command Line
  • Ctrl+Shift+H: Toggle Palettes    • F2: Command History
  • F3: OSNAP   • F7: GRID   • F8: ORTHO   • F10: POLAR
  • Shift+Space: Cycle overlapping selection candidates

Coordinate Entry (Command Line):
  • Absolute: 10,20 or 10,20,0
  • Relative: @15,25
  • Polar:    @50<45";

    text_block()
        .text(help_text)
        .font_size(11.5)
        .foreground(Some(brush_text_primary()))
        .into()
}

/// Invokes the OS native file picker when available (macOS `osascript` / Linux `zenity`).
fn pick_native_open_file() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args([
                "-e",
                "POSIX path of (choose file with prompt \"Select DXF, DWG, or SHX file\")",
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
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
