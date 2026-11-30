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
mod dock_workspace;
mod grids;
mod palettes;
mod palettes_extra;
mod ribbon;
mod state;
mod viewport_control;

use crate::chrome::{build_classic_menubar, build_document_tabs};
use crate::command_bar::{build_command_bar, build_layout_bar, build_status_bar};
use crate::dialogs::build_modal_overlay;
use crate::dock_workspace::{
    install_dock_theme, register_dock_templates, StudioDockHost,
};
use crate::grids::install_treedatagrid_and_colorpicker_themes;
use crate::ribbon::{build_native_ribbon_chrome, install_ribbon_theme, ribbon_font_options};
use crate::state::{brush_bg_root, brush_splitter, StudioAppState, StudioModal};
use crate::viewport_control::{build_viewport_overlay_host, CadViewportControl};
use ferrodock_settings::AppBuilderExtensions as DockAppBuilderExtensions;
use ferroui_base::input::{InputElement, Key, KeyModifiers};
use ferroui_base::media::imaging::{
    BitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap,
};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{PixelSize, Ref, Vector, Visual};
use ferroui_controls::{AppBuilder, Application, GridResizeDirection, TextBox, Window};
use ferroui_desktop::AppBuilderDesktopExtensions;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteId;
use std::rc::Rc;
use std::time::Duration;

fn build_center_area(state: Rc<StudioAppState>, vp_ctrl: Ref<CadViewportControl>) -> Element {
    let viewport_host = build_viewport_overlay_host(Rc::clone(&state), vp_ctrl);
    let cmd_bar = build_command_bar(Rc::clone(&state));
    let layout_bar = build_layout_bar(Rc::clone(&state));
    let splitter = grid_splitter()
        .height(4.0)
        .is_visible(state.cmd_line_visible)
        .resize_direction(GridResizeDirection::Rows)
        .background(Some(brush_splitter()))
        .grid_row(1);
    grid()
        .row_definitions("*,Auto,Auto,Auto")
        .child(border().grid_row(0).child(viewport_host))
        .child(splitter)
        .child(border().grid_row(2).max_height(150.0).child(cmd_bar))
        .child(border().grid_row(3).child(layout_bar))
        .into()
}

fn build_studio_shell(state: Rc<StudioAppState>, app: &Ref<Application>) -> Element {
    let ribbon_chrome = build_native_ribbon_chrome(Rc::clone(&state));
    *state.ribbon_control.borrow_mut() = Some(ribbon_chrome.ribbon.clone());
    *state.title_bar_control.borrow_mut() = Some(ribbon_chrome.title_bar_ctrl.clone());
    let menubar = build_classic_menubar(Rc::clone(&state));
    let doc_tabs = build_document_tabs(Rc::clone(&state));

    // Construct a fresh CAD center area per FerroDock Document template request so layout
    // rebuilds, dock-side switches, and floating/redocking never reparent an attached Grid.
    let s_center = Rc::clone(&state);
    let make_center: Rc<dyn Fn() -> Element> = Rc::new(move || {
        let vp_ctrl = CadViewportControl::with_state(Rc::clone(&s_center));
        *s_center.viewport_control.borrow_mut() = Some(vp_ctrl.clone());
        build_center_area(Rc::clone(&s_center), vp_ctrl)
    });
    register_dock_templates(app, Rc::clone(&state), make_center);

    let initial_palette = state.controller.borrow().active_palette;
    let initial_agent = state.agent_dock_open.get_untracked();
    let dock_host = StudioDockHost::new(
        Rc::clone(&state),
        initial_palette,
        initial_agent,
    );
    let dock_ctrl = dock_host.dock_control.clone();
    *state.dock_host.borrow_mut() = Some(dock_host);

    let workspace = border().with(move |b| {
        b.set_child(Some(dock_ctrl.clone().upcast()));
    });

    let status_bar = build_status_bar(Rc::clone(&state));
    let modal_overlay = build_modal_overlay(Rc::clone(&state));

    // Authentic Shadow Studio vertical shell:
    // Row 0: RibbonTitleBar | Row 1: Classic MenuBar (MENUBAR=1) | Row 2: FerroRibbon |
    // Row 3: Document Bar | Row 4: Native FerroDock Workspace (*) | Row 5: RibbonStatusBar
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
    let win_ref = window.clone();
    let _ = window.add_handler(InputElement::key_down_event(), move |_, e| {
        // Escape always dismisses an open modal dialog first.
        if e.key == Key::Escape && s.modal.get_untracked() != StudioModal::None {
            s.modal.set(StudioModal::None);
            e.set_handled(true);
            return;
        }
        // Block background CAD shortcuts while a modal dialog is open.
        if s.modal.get_untracked() != StudioModal::None {
            return;
        }
        let typing_in_text_box = win_ref
            .focus_manager()
            .get_focused_element()
            .is_some_and(|el| el.cast::<TextBox>().is_some());

        let mods = e.key_modifiers;
        let ctrl = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
        let shift = mods.contains(KeyModifiers::SHIFT);
        match (ctrl, shift, e.key) {
            (true, false, Key::K) => {
                s.modal.set(StudioModal::CommandSearch);
                e.set_handled(true);
            }
            (true, false, Key::O) => {
                s.open_file_native();
                e.set_handled(true);
            }
            (true, false, Key::S) => {
                s.save_active_direct();
                e.set_handled(true);
            }
            (true, true, Key::S) => {
                s.save_file_as_native(None);
                e.set_handled(true);
            }
            (true, false, Key::N) => {
                s.controller.borrow_mut().new_blank_document();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::Z) if !typing_in_text_box => {
                s.execute_command("UNDO");
                e.set_handled(true);
            }
            (true, true, Key::Z) | (true, false, Key::Y) if !typing_in_text_box => {
                s.execute_command("REDO");
                e.set_handled(true);
            }
            (true, false, Key::A) if !typing_in_text_box => {
                s.execute_command("SELECTALL");
                e.set_handled(true);
            }
            (true, true, Key::A) => {
                s.toggle_agent_dock();
                e.set_handled(true);
            }
            (true, false, Key::D0) => {
                s.controller.borrow_mut().toggle_clean_screen();
                s.sync_dock_layout();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::D1) => {
                s.controller.borrow_mut().open_palette(PaletteId::Properties);
                s.sync_dock_active_palette();
                s.refresh();
                e.set_handled(true);
            }
            (true, true, Key::P) => {
                s.quick_props_enabled.update(|v| *v = !*v);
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
                s.sync_dock_layout();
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
                if c.aids.ortho {
                    c.aids.polar = false;
                }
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
                if c.aids.polar {
                    c.aids.ortho = false;
                }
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
            (false, true, Key::Space) if !typing_in_text_box => {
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

struct CliOptions {
    args: Vec<String>,
    sample: String,
    open_file: Option<String>,
    screenshot_path: Option<String>,
    agent_open: bool,
    initial_palette: Option<String>,
    ribbon_tab: Option<String>,
    select_first: bool,
}

fn parse_cli_args() -> CliOptions {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sample = "pid".to_string();
    let mut open_file = None;
    let mut screenshot_path = None;
    let mut agent_open = false;
    let mut initial_palette = None;
    let mut ribbon_tab = None;
    let mut select_first = false;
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
            "--ribbon-tab" if i + 1 < args.len() => {
                ribbon_tab = Some(args[i + 1].clone());
                i += 2;
            }
            "--agent-open" => {
                agent_open = true;
                i += 1;
            }
            "--select-first" => {
                select_first = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "netdxf-ferroui-studio [file.dxf|.dwg] [--sample pid|electrical|piping|empty] [--palette properties|layers|blocks|graph|explorer|...] [--ribbon-tab home|insert|annotate|graph|view|manage|output|modules|agents] [--agent-open] [--select-first] [--screenshot out.png]"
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
    CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        agent_open,
        initial_palette,
        ribbon_tab,
        select_first,
    }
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
    let CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        agent_open,
        initial_palette,
        ribbon_tab,
        select_first,
    } = parse_cli_args();

    let builder = AppBuilder::configure::<Application>().with(Rc::new(ribbon_font_options()));
    #[cfg(target_os = "linux")]
    let builder = builder.with(Rc::new(ferroui_x11::X11PlatformOptions {
        enable_drawn_decorations: Some(true),
        ..Default::default()
    }));

    builder
        .use_platform_detect()
        .show_dockable_preview_on_drag(true)
        .set_drag_preview_opacity(0.6)
        .enable_window_magnetism(true)
        .close_floating_windows_on_main_window_close(true)
        .use_managed_windows(true)
        .start(
            move |app, _| {
                let winui_theme = ferroui_themes_winui::WinUITheme::new();
                winui_theme.set_density_style(ferroui_themes_winui::DensityStyle::Compact);
                app.styles().add(winui_theme.as_style());
                ferroui_cad_controls::theme::install_fluent_cad_styles(app);
                install_treedatagrid_and_colorpicker_themes(app);
                install_ribbon_theme(app);
                install_dock_theme(app);

                let state_holder: Rc<std::cell::RefCell<Option<Rc<StudioAppState>>>> =
                    Rc::new(std::cell::RefCell::new(None));
                let holder_for_view = Rc::clone(&state_holder);
                let sample_c = sample.clone();
                let open_c = open_file.clone();
                let pal_c = initial_palette.clone();
                let tab_c = ribbon_tab.clone();
                let app_for_view = app.clone();

                let window = ferroui_view::mount_window(move || {
                    let state = StudioAppState::new(&sample_c, open_c.as_deref());
                    if agent_open {
                        state.agent_dock_open.set(true);
                    }
                    if let Some(ref pal_name) = pal_c {
                        let pid = match pal_name.to_ascii_lowercase().as_str() {
                            "properties" => Some(PaletteId::Properties),
                            "layers" => Some(PaletteId::Layers),
                            "blocks" => Some(PaletteId::Blocks),
                            "symbols" => Some(PaletteId::Symbols),
                            "explorer" => Some(PaletteId::Explorer),
                            "graph" => Some(PaletteId::Graph),
                            "references" => Some(PaletteId::References),
                            "health" => Some(PaletteId::Health),
                            "modules" => Some(PaletteId::Modules),
                            "workspaces" => Some(PaletteId::Workspaces),
                            "previews" => Some(PaletteId::EditPreviews),
                            "workflows" => Some(PaletteId::Workflows),
                            "diagnostics" => Some(PaletteId::Diagnostics),
                            _ => None,
                        };
                        if let Some(p) = pid {
                            state.controller.borrow_mut().open_palette(p);
                        }
                    }
                    if select_first {
                        let mut ctrl = state.controller.borrow_mut();
                        if let Some(first_id) = ctrl
                            .active_doc()
                            .studio
                            .current_snapshot()
                            .entity_ids
                            .first()
                            .cloned()
                        {
                            ctrl.active_doc_mut().studio.selection = vec![first_id];
                        }
                    }
                    *holder_for_view.borrow_mut() = Some(Rc::clone(&state));
                    window()
                        .title("netDxf Shadow Studio")
                        .width(1480.0)
                        .height(920.0)
                        .min_width(640.0)
                        .min_height(480.0)
                        .extend_client_area_title_bar_height_hint(38.0)
                        .requested_theme_variant(Some(ThemeVariant::dark()))
                        .child(build_studio_shell(state, &app_for_view))
                        .into()
                });

                if let Some(state) = state_holder.borrow().clone() {
                    *state.window.borrow_mut() = Some(window.clone());
                    // Extend the RibbonTitleBar seamlessly into the OS client title bar area
                    // across macOS (traffic-light inset), Windows (DWM + drawn caption buttons),
                    // and Linux (Wayland CSD / X11 drawn decorations).
                    if let Some(tb) = state.title_bar_control.borrow().clone()
                        && let Err(err) = tb.attach_to_window(&window)
                    {
                        eprintln!("RibbonTitleBar client-area extension unavailable: {err}");
                    }
                    if let Some(ref tab_id) = tab_c
                        && let Some(rb) = state.ribbon_control.borrow().clone()
                    {
                        rb.select_tab_id(tab_id.as_str());
                    }
                    wire_global_shortcuts(&window, Rc::clone(&state));
                    let s_close = Rc::clone(&state);
                    window
                        .closed(move || {
                            s_close.persist_preferences();
                            s_close.clear_ui_handles();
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
