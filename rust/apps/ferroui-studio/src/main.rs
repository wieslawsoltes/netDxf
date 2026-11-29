#![forbid(unsafe_code)]

//! Full Native FerroUI CAD Studio Desktop Application (`netDxf.Shadow`).
//!
//! Launches a dark WinUI-themed FerroUI CAD Studio with:
//! - Hardware-accelerated interactive CAD viewport (`CadViewportControl`) supporting vector &
//!   Skia raster rendering, pan/zoom/marquee/grips/OSNAP/rubber-band drafting/topology overlay
//! - 8-tab collapsible Ribbon (`Home`, `Insert`, `Annotate`, `View`, `Manage`, `Analyze`, `Modules`, `Agents`)
//! - Multi-document tab bar & workspace profiles
//! - All 10 dockable palettes (`Properties`, `Layers`, `Blocks`, `Symbols`, `Explorer`, `Graph`,
//!   `Health`, `Modules`, `Workspaces`, `Agents/MCP`)
//! - AutoCAD-style Command Line with autocomplete, history log, and coordinate entry (`@dx,dy`, `@d<a`)
//! - Layout tabs, drafting aid status bar, and modal dialogs (File Open/Save/Export, Ctrl+K Search, Help)
//!
//! Run:
//! ```text
//! cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
//! FERROUI_SMOKE_EXIT_MS=1500 cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml
//! ```

mod chrome;
mod command_bar;
mod dialogs;
mod palettes;
mod state;
mod viewport_control;

use chrome::{build_document_bar, build_ribbon, build_title_bar};
use command_bar::{build_command_line, build_layout_bar, build_status_bar};
use dialogs::build_modal_overlay;
use ferroui_base::styling::ThemeVariant;
use ferroui_controls::Control;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteDockSide;
use palettes::build_palette_sidebar;
use state::{brush_bg_panel, StudioAppState};
use std::rc::Rc;
use viewport_control::CadViewportControl;

fn build_studio_shell(state: Rc<StudioAppState>) -> Element {
    // Mount custom CadViewportControl inside a FerroUI Border host once so it keeps state & focus
    let vp_ctrl = CadViewportControl::with_state(Rc::clone(&state));
    *state.viewport_control.borrow_mut() = Some(vp_ctrl.clone());
    let vp_for_host = vp_ctrl.clone();
    let viewport_host = border()
        .background(Some(brush_bg_panel()))
        .with(move |b| {
            let as_ctrl: &ferroui_base::Ref<Control> = vp_for_host.upcast_ref();
            b.set_child(Some(as_ctrl.clone()));
        });

    let center_column = grid()
        .row_definitions("*,Auto,Auto")
        .child(viewport_host.grid_row(0))
        .child(border().grid_row(1).child(build_command_line(Rc::clone(&state))))
        .child(border().grid_row(2).child(build_layout_bar(Rc::clone(&state))));

    let s_ws = Rc::clone(&state);
    let left_palette = border().grid_column(0).child(dynamic(move || -> Element {
        let _ = s_ws.rev.get();
        let ctrl = s_ws.controller.borrow();
        if ctrl.palette_open && ctrl.palette_dock == PaletteDockSide::Left {
            drop(ctrl);
            build_palette_sidebar(Rc::clone(&s_ws))
        } else {
            stack_panel().into()
        }
    }));

    let s_ws_r = Rc::clone(&state);
    let right_palette = border().grid_column(2).child(dynamic(move || -> Element {
        let _ = s_ws_r.rev.get();
        let ctrl = s_ws_r.controller.borrow();
        if ctrl.palette_open && ctrl.palette_dock == PaletteDockSide::Right {
            drop(ctrl);
            build_palette_sidebar(Rc::clone(&s_ws_r))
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
        .row_definitions("Auto,Auto,Auto,*,Auto")
        .child(border().grid_row(0).child(build_title_bar(Rc::clone(&state))))
        .child(border().grid_row(1).child(build_ribbon(Rc::clone(&state))))
        .child(border().grid_row(2).child(build_document_bar(Rc::clone(&state))))
        .child(workspace_body.grid_row(3))
        .child(border().grid_row(4).child(build_status_bar(Rc::clone(&state))));

    // Layer modal overlays on top of the main CAD workspace
    grid()
        .child(main_layout)
        .child(build_modal_overlay(state))
        .into()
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

    launch_themed(
        || ferroui_themes_winui::WinUITheme::new().as_style(),
        move || {
            let state = StudioAppState::new(&sample_clone, file_clone.as_deref());
            window()
                .title("netDxf · Shadow CAD Studio (FerroUI)")
                .width(1400.0)
                .height(880.0)
                .requested_theme_variant(Some(ThemeVariant::dark()))
                .child(build_studio_shell(state))
                .into()
        },
        |_| {},
    );
}
