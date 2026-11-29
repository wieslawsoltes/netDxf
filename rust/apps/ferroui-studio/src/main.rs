#![forbid(unsafe_code)]

//! Full Native FerroUI + FerroRibbon CAD Studio Desktop Application (`netDxf.Shadow`).
//!
//! Launches a dark WinUI + FerroRibbon-themed CAD Studio with:
//! - Native `FerroRibbon` chrome (`RibbonTitleBar`, `RibbonApplicationMenu`, `RibbonQuickAccessToolBar`,
//!   live `RibbonSearchBox`, 9 permanent tabs, 4 reactive contextual tabs, split buttons, slide-out
//!   drawers, floating groups, KeyTips, Customize Dialog, and `RibbonStatusBar` + `RibbonZoomControl`)
//! - Hardware-accelerated interactive CAD viewport (`CadViewportControl`) with vector & Skia raster
//!   rendering, clickable HUD/compass/navbar, right-click context menu, selection cycling popup,
//!   block/symbol insertion ghost preview, 9-mode OSNAP, OTRACK, rubber-band drafting, and diff overlay
//! - Multi-document tab bar, optional classic menu bar (`MENUBAR`), and Left / Right / Dual dockable
//!   sidebars hosting all 14 Shadow CAD Studio palettes
//! - AutoCAD-style Command Line with Up/Down history recall, Tab autocomplete, arithmetic coordinate
//!   parsing, and Ctrl+F2 Text Window
//!
//! Run (requires Rust 1.93+ as specified by `rust-toolchain.toml`):
//! ```text
//! cd rust/apps/ferroui-studio && cargo run -- --sample pid
//! FERROUI_SMOKE_EXIT_MS=2000 cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
//! ```

mod cad_icons;
mod chrome;
mod command_bar;
mod dialogs;
mod palettes;
mod palettes_extra;
mod ribbon;
mod state;
mod viewport_control;

use chrome::{build_classic_menu_bar, build_document_bar};
use command_bar::{build_command_line, build_layout_bar, build_status_bar};
use dialogs::build_modal_overlay;
use ferroui_base::input::{InputElement, Key, KeyModifiers};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::Ref;
use ferroui_controls::{AppBuilder, Application, Window};
use ferroui_desktop::AppBuilderDesktopExtensions;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteDockSide;
use palettes::build_palette_sidebar;
use ribbon::{build_native_ribbon_chrome, install_ribbon_theme, ribbon_font_options};
use state::{StudioAppState, StudioModal};
use std::rc::Rc;
use viewport_control::{build_viewport_overlay_host, CadViewportControl};

fn build_studio_shell(state: Rc<StudioAppState>) -> Element {
    // 1. Build native FerroRibbon TitleBar + Ribbon once (reactive updates keep focus & popups intact)
    let ribbon_chrome = build_native_ribbon_chrome(Rc::clone(&state));
    let ribbon_ref = ribbon_chrome.ribbon.clone();

    // 2. Mount custom CadViewportControl + interactive HUD overlays
    let vp_ctrl = CadViewportControl::with_state(Rc::clone(&state));
    *state.viewport_control.borrow_mut() = Some(vp_ctrl.clone());
    let viewport_area = build_viewport_overlay_host(Rc::clone(&state), vp_ctrl);

    let center_column = grid()
        .row_definitions("*,Auto,Auto")
        .child(border().grid_row(0).child(viewport_area))
        .child(border().grid_row(1).child(build_command_line(Rc::clone(&state))))
        .child(border().grid_row(2).child(build_layout_bar(Rc::clone(&state))));

    // 3. Left & Right Dockable Palette Sidebars (supports Left, Right, and Dual docking)
    let s_ws_l = Rc::clone(&state);
    let left_palette = border().grid_column(0).child(dynamic(move || -> Element {
        let _ = s_ws_l.rev.get();
        let (open, dock) = {
            let ctrl = s_ws_l.controller.borrow();
            (ctrl.palette_open, ctrl.palette_dock)
        };
        if open && matches!(dock, PaletteDockSide::Left | PaletteDockSide::Dual) {
            let is_secondary = dock == PaletteDockSide::Dual;
            build_palette_sidebar(Rc::clone(&s_ws_l), is_secondary)
        } else {
            stack_panel().into()
        }
    }));

    let s_ws_r = Rc::clone(&state);
    let right_palette = border().grid_column(2).child(dynamic(move || -> Element {
        let _ = s_ws_r.rev.get();
        let (open, dock) = {
            let ctrl = s_ws_r.controller.borrow();
            (ctrl.palette_open, ctrl.palette_dock)
        };
        if open && matches!(dock, PaletteDockSide::Right | PaletteDockSide::Dual) {
            build_palette_sidebar(Rc::clone(&s_ws_r), false)
        } else {
            stack_panel().into()
        }
    }));

    let workspace_body = grid()
        .column_definitions("Auto,*,Auto")
        .child(left_palette)
        .child(center_column.grid_column(1))
        .child(right_palette);

    let main_layout = grid()
        .row_definitions("Auto,Auto,Auto,Auto,*,Auto")
        .child(border().grid_row(0).child(ribbon_chrome.title_bar))
        .child(border().grid_row(1).child(ribbon_chrome.ribbon_element))
        .child(border().grid_row(2).child(build_classic_menu_bar(Rc::clone(&state))))
        .child(border().grid_row(3).child(build_document_bar(Rc::clone(&state))))
        .child(workspace_body.grid_row(4))
        .child(border().grid_row(5).child(build_status_bar(Rc::clone(&state), &ribbon_ref)));

    // Layer modal overlays cleanly above the full CAD workspace
    grid()
        .child(main_layout)
        .child(build_modal_overlay(state))
        .into()
}

fn attach_global_shortcuts(window: &Ref<Window>, state: Rc<StudioAppState>) {
    let _ = window.add_handler(
        InputElement::key_down_event(),
        move |_, e| {
            let mods = e.key_modifiers;
            let ctrl_mod =
                mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
            let shift_mod = mods.contains(KeyModifiers::SHIFT);

            if ctrl_mod && e.key == Key::K {
                state.modal.set(StudioModal::CommandSearch);
                e.set_handled(true);
                return;
            }
            if ctrl_mod && e.key == Key::O {
                state.modal.set(StudioModal::OpenFile);
                e.set_handled(true);
                return;
            }
            if ctrl_mod && e.key == Key::S {
                state.modal.set(StudioModal::SaveFile);
                e.set_handled(true);
                return;
            }
            if ctrl_mod && e.key == Key::F2 {
                state.modal.set(StudioModal::CommandTextWindow);
                e.set_handled(true);
                return;
            }
            if e.key == Key::F1 {
                state.modal.set(StudioModal::Help);
                e.set_handled(true);
                return;
            }
            if e.key == Key::Escape && state.modal.get() != StudioModal::None {
                state.modal.set(StudioModal::None);
                e.set_handled(true);
                return;
            }
            if ctrl_mod {
                let key_name = match e.key {
                    Key::N => Some("N"),
                    Key::D0 => Some("D0"),
                    Key::D1 => Some("D1"),
                    Key::D9 => Some("D9"),
                    Key::H if shift_mod => Some("H"),
                    _ => None,
                };
                if let Some(k) = key_name
                    && state.controller.borrow_mut().handle_key(k, true, shift_mod)
                {
                    state.refresh();
                    e.set_handled(true);
                }
            }
        },
    );
}

fn smoke_exit(window: &Ref<Window>) {
    if let Some(ms) = std::env::var("FERROUI_SMOKE_EXIT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
    {
        let window = window.clone();
        let _timer = ferroui_base::threading::DispatcherTimer::run_once(
            move || window.close(),
            std::time::Duration::from_millis(ms),
            ferroui_base::threading::DispatcherPriority::NORMAL,
        )
        .detach();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut initial_sample = "pid".to_string();
    let mut initial_file: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sample" if i + 1 < args.len() => {
                initial_sample = args[i + 1].clone();
                i += 2;
            }
            "--file" if i + 1 < args.len() => {
                initial_file = Some(args[i + 1].clone());
                i += 2;
            }
            other if !other.starts_with('-') => {
                if other.ends_with(".dxf") || other.ends_with(".dwg") {
                    initial_file = Some(other.to_string());
                } else {
                    initial_sample = other.to_string();
                }
                i += 1;
            }
            _ => i += 1,
        }
    }

    let sample_clone = initial_sample.clone();
    let file_clone = initial_file.clone();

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

                let window = ferroui_view::mount_window(move || {
                    let state = StudioAppState::new(&sample_clone, file_clone.as_deref());
                    *holder_for_view.borrow_mut() = Some(Rc::clone(&state));
                    window()
                        .title("netDxf · Shadow CAD Studio (FerroUI + FerroRibbon)")
                        .width(1440.0)
                        .height(900.0)
                        .requested_theme_variant(Some(ThemeVariant::dark()))
                        .child(build_studio_shell(state))
                        .into()
                });

                if let Some(state) = state_holder.borrow().clone() {
                    attach_global_shortcuts(&window, Rc::clone(&state));
                    let s_close = Rc::clone(&state);
                    window
                        .closed(move || {
                            s_close.persist_preferences();
                        })
                        .detach();
                }

                smoke_exit(&window);
                app.run_window(window);
            },
            &args,
        );
}
