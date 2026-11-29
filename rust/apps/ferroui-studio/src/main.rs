#![forbid(unsafe_code)]

//! Full Native FerroUI + FerroRibbon CAD Studio Desktop Application (`netDxf.Shadow`).
//!
//! Launches a dark graphite Shadow CAD Studio matching the original `netDxf.Shadow.Studio.Web`:
//! - Native `FerroRibbon` (`RibbonTitleBar` with crimson emblem, `RibbonApplicationMenu`,
//!   `RibbonQuickAccessToolBar`, `RibbonSearchBox`, `RibbonCustomizeDialog`, 9 permanent tabs,
//!   4 reactive contextual tabs, verbatim Shadow Studio SVG iconography, and `RibbonStatusBar` +
//!   `RibbonZoomControl`)
//! - Optional 11-menu Classic CAD Menu Bar (`MENUBAR=1`) above the Ribbon
//! - Multi-Document Tab Bar with dedicated `Agents` launcher badge
//! - Resizable workspace with native `GridSplitter`s, Left/Right/Dual palette docks, 28px
//!   Auto-Hide Vertical Edge Rails, bottom `.pd-tabs` strip, and independent 440px Shadow Agent Dock
//! - Hardware-accelerated CAD Viewport (`CadViewportControl`) with `CadViewCube`, `CadUcsTriad`,
//!   floating translucent `cad_floating_nav_bar`, light near-cursor Dynamic Input HUD, OSNAP/OTRACK
//! - Resizable Command Line (`F2` history toggle, `Ctrl+F2` Text Window) + Layout Tabs
//! - Native `--screenshot <path>` capture via `RenderTargetBitmap` for visual verification

mod cad_icons;
mod chrome;
mod command_bar;
mod dialogs;
mod palettes;
mod palettes_extra;
mod ribbon;
mod state;
mod viewport_control;

use crate::chrome::{build_classic_menubar, build_document_tabs};
use crate::command_bar::{build_command_bar, build_layout_bar, build_status_bar};
use crate::dialogs::build_modal_overlay;
use crate::palettes::{build_auto_hide_rail, build_palette_sidebar};
use crate::palettes_extra::build_independent_agent_dock;
use crate::ribbon::{build_native_ribbon_chrome, install_ribbon_theme, ribbon_font_options};
use crate::state::{brush_bg_root, brush_splitter, StudioAppState, StudioModal};
use crate::viewport_control::{build_viewport_overlay_host, CadViewportControl};
use ferroui_base::input::{InputElement, Key, KeyModifiers};
use ferroui_base::media::imaging::{
    BitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap,
};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{PixelSize, Ref, Vector, Visual};
use ferroui_controls::{AppBuilder, Application, GridResizeDirection, Window};
use ferroui_desktop::AppBuilderDesktopExtensions;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{PaletteDockSide, PaletteId};
use std::rc::Rc;
use std::time::Duration;

fn build_center_area(state: Rc<StudioAppState>, vp_ctrl: Ref<CadViewportControl>) -> Element {
    let viewport_host = build_viewport_overlay_host(Rc::clone(&state), vp_ctrl);
    let cmd_bar = build_command_bar(Rc::clone(&state));
    let layout_bar = build_layout_bar(Rc::clone(&state));
    let splitter = grid_splitter()
        .height(4.0)
        .resize_direction(GridResizeDirection::Rows)
        .background(Some(brush_splitter()))
        .grid_row(1);
    grid()
        .row_definitions("*,4,104,Auto")
        .child(border().grid_row(0).child(viewport_host))
        .child(splitter)
        .child(border().grid_row(2).child(cmd_bar))
        .child(border().grid_row(3).child(layout_bar))
        .into()
}

fn build_studio_shell(state: Rc<StudioAppState>) -> Element {
    let vp_ctrl: Ref<CadViewportControl> = CadViewportControl::with_state(Rc::clone(&state));
    *state.viewport_control.borrow_mut() = Some(vp_ctrl.clone());

    let ribbon_chrome = build_native_ribbon_chrome(Rc::clone(&state));
    *state.ribbon_control.borrow_mut() = Some(ribbon_chrome.ribbon.clone());
    let menubar = build_classic_menubar(Rc::clone(&state));
    let doc_tabs = build_document_tabs(Rc::clone(&state));

    // Mount center drawing area once so switching docks/agent never recreates the viewport canvas
    let center_mounted = build_center_area(Rc::clone(&state), vp_ctrl).mount();

    // Workspace horizontal row with draggable vertical GridSplitters, Auto-Hide Rails & Agent Dock
    let s_ws = Rc::clone(&state);
    let workspace = dynamic(move || -> Element {
        let _ = s_ws.rev.get();
        let left_hidden = s_ws.left_auto_hide.get();
        let right_hidden = s_ws.right_auto_hide.get();
        let agent_open = s_ws.agent_dock_open.get();
        let agent_exp = s_ws.agent_dock_expanded.get();
        let (pal_open, dock_side, pal_w) = {
            let ctrl = s_ws.controller.borrow();
            (
                ctrl.palette_open && !ctrl.clean_screen,
                ctrl.palette_dock,
                ctrl.palette_width.clamp(260.0, 520.0),
            )
        };

        let show_left_panel = pal_open
            && !left_hidden
            && matches!(dock_side, PaletteDockSide::Left | PaletteDockSide::Dual);
        let show_left_rail = pal_open
            && left_hidden
            && matches!(dock_side, PaletteDockSide::Left | PaletteDockSide::Dual);
        let show_right_panel = pal_open
            && !right_hidden
            && matches!(dock_side, PaletteDockSide::Right | PaletteDockSide::Dual);
        let show_right_rail = pal_open
            && right_hidden
            && matches!(dock_side, PaletteDockSide::Right | PaletteDockSide::Dual);

        let agent_w = if agent_exp { 620.0 } else { 420.0 };

        let mut col_defs = Vec::new();
        let mut children: Vec<(usize, Element)> = Vec::new();
        let mut col_idx = 0usize;

        if show_left_rail {
            col_defs.push("28".to_string());
            children.push((col_idx, build_auto_hide_rail(Rc::clone(&s_ws), true)));
            col_idx += 1;
        }
        if show_left_panel {
            col_defs.push(format!("{pal_w:.0}"));
            children.push((
                col_idx,
                build_palette_sidebar(Rc::clone(&s_ws), dock_side == PaletteDockSide::Dual),
            ));
            col_idx += 1;
            col_defs.push("5".to_string());
            children.push((
                col_idx,
                grid_splitter()
                    .width(5.0)
                    .resize_direction(GridResizeDirection::Columns)
                    .background(Some(brush_splitter()))
                    .into(),
            ));
            col_idx += 1;
        }

        // Center drawing area (*)
        col_defs.push("*".to_string());
        children.push((col_idx, center_mounted.clone().into_element()));
        col_idx += 1;

        if show_right_panel {
            col_defs.push("5".to_string());
            children.push((
                col_idx,
                grid_splitter()
                    .width(5.0)
                    .resize_direction(GridResizeDirection::Columns)
                    .background(Some(brush_splitter()))
                    .into(),
            ));
            col_idx += 1;
            col_defs.push(format!("{pal_w:.0}"));
            children.push((col_idx, build_palette_sidebar(Rc::clone(&s_ws), false)));
            col_idx += 1;
        }
        if show_right_rail {
            col_defs.push("28".to_string());
            children.push((col_idx, build_auto_hide_rail(Rc::clone(&s_ws), false)));
            col_idx += 1;
        }

        if agent_open {
            col_defs.push("5".to_string());
            children.push((
                col_idx,
                grid_splitter()
                    .width(5.0)
                    .resize_direction(GridResizeDirection::Columns)
                    .background(Some(brush_splitter()))
                    .into(),
            ));
            col_idx += 1;
            col_defs.push(format!("{agent_w:.0}"));
            children.push((col_idx, build_independent_agent_dock(Rc::clone(&s_ws))));
        }

        let mut g = grid().column_definitions(col_defs.join(","));
        for (c, el) in children {
            g = g.child(border().grid_column(c as i32).child(el));
        }
        g.into()
    });

    let status_bar = build_status_bar(Rc::clone(&state));
    let modal_overlay = build_modal_overlay(Rc::clone(&state));

    // Authentic Shadow Studio vertical shell:
    // Row 0: RibbonTitleBar | Row 1: Classic MenuBar (MENUBAR=1) | Row 2: FerroRibbon |
    // Row 3: Document Bar | Row 4: Workspace (*) | Row 5: RibbonStatusBar
    let main_layout = border()
        .background(Some(brush_bg_root()))
        .child(
            grid()
                .row_definitions("Auto,Auto,Auto,Auto,*,Auto")
                .child(border().grid_row(0).child(ribbon_chrome.title_bar))
                .child(border().grid_row(1).child(menubar))
                .child(border().grid_row(2).child(ribbon_chrome.ribbon_element))
                .child(border().grid_row(3).child(doc_tabs))
                .child(border().grid_row(4).child(workspace))
                .child(border().grid_row(5).child(status_bar)),
        );

    grid().child(main_layout).child(modal_overlay).into()
}

fn wire_global_shortcuts(window: &Ref<Window>, state: Rc<StudioAppState>) {
    let s = Rc::clone(&state);
    let _ = window.add_handler(InputElement::key_down_event(), move |_, e| {
        let mods = e.key_modifiers;
        let ctrl = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
        let shift = mods.contains(KeyModifiers::SHIFT);
        match (ctrl, shift, e.key) {
            (true, false, Key::K) => {
                s.modal.set(StudioModal::CommandSearch);
                e.set_handled(true);
            }
            (true, false, Key::O) => {
                s.modal.set(StudioModal::OpenFile);
                e.set_handled(true);
            }
            (true, false, Key::S) => {
                s.modal.set(StudioModal::SaveFile);
                e.set_handled(true);
            }
            (true, false, Key::N) => {
                s.controller.borrow_mut().new_blank_document();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::Z) => {
                s.execute_command("UNDO");
                e.set_handled(true);
            }
            (true, true, Key::Z) | (true, false, Key::Y) => {
                s.execute_command("REDO");
                e.set_handled(true);
            }
            (true, false, Key::A) => {
                s.execute_command("SELECTALL");
                e.set_handled(true);
            }
            (true, true, Key::A) => {
                s.agent_dock_open.update(|v| *v = !*v);
                e.set_handled(true);
            }
            (true, false, Key::D0) => {
                s.controller.borrow_mut().toggle_clean_screen();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::D1) => {
                s.controller.borrow_mut().open_palette(PaletteId::Properties);
                s.right_auto_hide.set(false);
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::D9) => {
                let mut c = s.controller.borrow_mut();
                c.command_line_visible = !c.command_line_visible;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (true, true, Key::H) => {
                let mut c = s.controller.borrow_mut();
                c.palette_open = !c.palette_open;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::F2) => {
                s.modal.set(StudioModal::CommandTextWindow);
                e.set_handled(true);
            }
            (false, false, Key::F1) => {
                s.modal.set(StudioModal::Help);
                e.set_handled(true);
            }
            (false, false, Key::F2) => {
                s.cmd_history_open.update(|v| *v = !*v);
                e.set_handled(true);
            }
            (false, false, Key::F3) => {
                let mut c = s.controller.borrow_mut();
                c.aids.osnap = !c.aids.osnap;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F7) => {
                let mut c = s.controller.borrow_mut();
                c.aids.grid = !c.aids.grid;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F8) => {
                let mut c = s.controller.borrow_mut();
                c.aids.ortho = !c.aids.ortho;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F9) => {
                let mut c = s.controller.borrow_mut();
                c.aids.snap = !c.aids.snap;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F10) => {
                let mut c = s.controller.borrow_mut();
                c.aids.polar = !c.aids.polar;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F11) => {
                let mut c = s.controller.borrow_mut();
                c.aids.otrack = !c.aids.otrack;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F12) => {
                let mut c = s.controller.borrow_mut();
                c.aids.dynamic_input = !c.aids.dynamic_input;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, true, Key::Space) => {
                let mut c = s.controller.borrow_mut();
                c.aids.selection_cycling = !c.aids.selection_cycling;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            _ => {}
        }
    });
}

fn parse_cli_args() -> (
    Vec<String>,
    String,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sample = "pid".to_string();
    let mut open_file = None;
    let mut screenshot_path = None;
    let mut agent_open = false;
    let mut initial_palette = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sample" if i + 1 < args.len() => {
                sample = args[i + 1].clone();
                i += 2;
            }
            "--file" if i + 1 < args.len() => {
                open_file = Some(args[i + 1].clone());
                i += 2;
            }
            "--screenshot" if i + 1 < args.len() => {
                screenshot_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--palette" if i + 1 < args.len() => {
                initial_palette = Some(args[i + 1].clone());
                i += 2;
            }
            "--agent-open" => {
                agent_open = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "netdxf-ferroui-studio [file.dxf|.dwg] [--sample pid|electrical|piping|empty] [--palette layers|graph|explorer|...] [--agent-open] [--screenshot out.png]"
                );
                std::process::exit(0);
            }
            arg if !arg.starts_with('-') => {
                if arg.ends_with(".dxf") || arg.ends_with(".dwg") {
                    open_file = Some(arg.to_string());
                } else {
                    sample = arg.to_string();
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    (
        args,
        sample,
        open_file,
        screenshot_path,
        agent_open,
        initial_palette,
    )
}

fn capture_window_png(window: &Ref<Window>, path: &str) -> std::io::Result<()> {
    let scaling = window.render_scaling().max(1.0);
    let size = window.client_size();
    let pw = (size.width * scaling).ceil().max(1.0) as i32;
    let ph = (size.height * scaling).ceil().max(1.0) as i32;
    let bitmap = RenderTargetBitmap::with_dpi(
        PixelSize::new(pw, ph),
        Vector::new(96.0 * scaling, 96.0 * scaling),
    );
    bitmap.render(&window.clone().upcast::<Visual>());
    let res = bitmap.save_to_file(
        path,
        &BitmapEncoderOptions::Png(PngBitmapEncoderOptions::DEFAULT),
    );
    bitmap.dispose();
    res
}

fn main() {
    let (args, sample, open_file, screenshot_path, agent_open, initial_palette) = parse_cli_args();

    AppBuilder::configure::<Application>()
        .with(Rc::new(ribbon_font_options()))
        .use_platform_detect()
        .start(
            move |app, _| {
                app.styles()
                    .add(ferroui_themes_winui::WinUITheme::new().as_style());
                install_ribbon_theme(app);

                let state_holder: Rc<std::cell::RefCell<Option<Rc<StudioAppState>>>> =
                    Rc::new(std::cell::RefCell::new(None));
                let holder_for_view = Rc::clone(&state_holder);
                let sample_c = sample.clone();
                let open_c = open_file.clone();
                let pal_c = initial_palette.clone();

                let window = ferroui_view::mount_window(move || {
                    let state = StudioAppState::new(&sample_c, open_c.as_deref());
                    if agent_open {
                        state.agent_dock_open.set(true);
                    }
                    if let Some(ref pal_name) = pal_c {
                        let pid = match pal_name.to_ascii_lowercase().as_str() {
                            "layers" => Some(PaletteId::Layers),
                            "blocks" => Some(PaletteId::Blocks),
                            "explorer" => Some(PaletteId::Explorer),
                            "graph" => Some(PaletteId::Graph),
                            "references" => Some(PaletteId::References),
                            "health" => Some(PaletteId::Health),
                            "modules" => Some(PaletteId::Modules),
                            "workspaces" => Some(PaletteId::Workspaces),
                            "previews" => Some(PaletteId::EditPreviews),
                            _ => None,
                        };
                        if let Some(p) = pid {
                            state.controller.borrow_mut().open_palette(p);
                        }
                    }
                    *holder_for_view.borrow_mut() = Some(Rc::clone(&state));
                    window()
                        .title("netDxf Shadow Studio — FerroUI + FerroRibbon")
                        .width(1480.0)
                        .height(920.0)
                        .requested_theme_variant(Some(ThemeVariant::dark()))
                        .child(build_studio_shell(state))
                        .into()
                });

                if let Some(state) = state_holder.borrow().clone() {
                    *state.window.borrow_mut() = Some(window.clone());
                    wire_global_shortcuts(&window, Rc::clone(&state));
                    let s_close = Rc::clone(&state);
                    window
                        .closed(move || {
                            s_close.persist_preferences();
                        })
                        .detach();
                }

                if let Some(ref out_path) = screenshot_path {
                    let w_shot = window.clone();
                    let path_owned = out_path.clone();
                    let _ = DispatcherTimer::run_once(
                        move || {
                            if let Err(e) = capture_window_png(&w_shot, &path_owned) {
                                eprintln!("screenshot capture failed: {e}");
                            } else {
                                eprintln!("SCREENSHOT_SAVED:{path_owned}");
                            }
                            w_shot.close();
                        },
                        Duration::from_millis(1200),
                        DispatcherPriority::NORMAL,
                    )
                    .detach();
                } else if let Ok(ms_str) = std::env::var("FERROUI_SMOKE_EXIT_MS")
                    && let Ok(ms) = ms_str.parse::<u64>()
                {
                    let w_close = window.clone();
                    let _ = DispatcherTimer::run_once(
                        move || w_close.close(),
                        Duration::from_millis(ms),
                        DispatcherPriority::NORMAL,
                    )
                    .detach();
                }

                app.run_window(window);
            },
            &args,
        );
}
