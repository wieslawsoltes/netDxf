#![forbid(unsafe_code)]

//! Native FerroUI desktop host for `netDxf.Shadow` Studio.
//!
//! Launches a real WinUI-themed FerroUI desktop window wired directly to [`FerroStudioApp`],
//! allowing interactive sample switching, viewport zoom/fit, undo/redo, and live MCP document
//! inspection.
//!
//! Run when `FerroUI` is cloned beside `netDxf`:
//! ```text
//! cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml
//! ```

use std::cell::RefCell;
use std::rc::Rc;

use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_view::prelude::*;
use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_studio_ui::{FerroStudioApp, FerroStudioCommand};

fn format_status(app: &FerroStudioApp) -> String {
    let state = app.view_state();
    let layers = app.layers().len();
    let blocks = app.blocks().len();
    let ctx = ShadowMcpContext::new(app.current_snapshot());
    let stats = ShadowMcpTools::invoke(&ctx, "shadow.drawing.stats", &serde_json::json!({}))
        .unwrap_or_default();
    let entities = stats
        .get("totalEntities")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    format!(
        "Doc: {} | Entities: {} (MCP: {}) | Layers: {} | Blocks: {} | Zoom: {:.2}x | Selected: {}",
        state.document_id,
        state.entity_count,
        entities,
        layers,
        blocks,
        state.viewport.zoom,
        state.selection.len()
    )
}

fn format_layer_summary(app: &FerroStudioApp) -> String {
    let layers = app.layers();
    if layers.is_empty() {
        "Layers: (none)".to_string()
    } else {
        format!("Layers: {}", layers.join(", "))
    }
}

fn build_studio_view(initial_sample: String) -> Element {
    let app = Rc::new(RefCell::new(FerroStudioApp::new(&initial_sample)));
    let status = signal(format_status(&app.borrow()));
    let layers_text = signal(format_layer_summary(&app.borrow()));
    let svg_preview = signal({
        let mut a = app.borrow_mut();
        format!("SVG payload: {} bytes", a.render_svg("Model").len())
    });

    let make_sample_btn = |label: &'static str, sample: &'static str| {
        let app_ref = Rc::clone(&app);
        let status_sig = status;
        let layers_sig = layers_text;
        let svg_sig = svg_preview;
        button()
            .name(label)
            .on_click(move |_| {
                let mut guard = app_ref.borrow_mut();
                *guard = FerroStudioApp::new(sample);
                guard.zoom_to_fit("Model", 0.1);
                status_sig.set(format_status(&guard));
                layers_sig.set(format_layer_summary(&guard));
                svg_sig.set(format!("SVG payload: {} bytes", guard.render_svg("Model").len()));
            })
            .child(text_block().text(label))
    };

    let make_cmd_btn = |label: &'static str, cmd: FerroStudioCommand| {
        let app_ref = Rc::clone(&app);
        let status_sig = status;
        let svg_sig = svg_preview;
        button()
            .name(label)
            .on_click(move |_| {
                let mut guard = app_ref.borrow_mut();
                let _ = guard.dispatch(cmd.clone());
                status_sig.set(format_status(&guard));
                svg_sig.set(format!("SVG payload: {} bytes", guard.render_svg("Model").len()));
            })
            .child(text_block().text(label))
    };

    stack_panel()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .vertical_alignment(VerticalAlignment::Top)
        .spacing(12.0)
        .child(
            text_block()
                .text("netDxf.Shadow — FerroUI Studio")
                .font_size(24.0),
        )
        .child(text_block().text(move || status.get()).font_size(14.0))
        .child(text_block().text(move || layers_text.get()).font_size(13.0))
        .child(text_block().text(move || svg_preview.get()).font_size(12.0))
        .child(
            stack_panel()
                .spacing(8.0)
                .child(make_sample_btn("Sample: Line", "line"))
                .child(make_sample_btn("Sample: Blocks", "blocks"))
                .child(make_sample_btn("Sample: P&ID", "pid"))
                .child(make_sample_btn("Sample: Electrical", "electrical"))
                .child(make_sample_btn("Sample: Piping", "piping")),
        )
        .child(
            stack_panel()
                .spacing(8.0)
                .child(make_cmd_btn("Zoom In", FerroStudioCommand::ZoomBy { factor: 1.25 }))
                .child(make_cmd_btn("Zoom Out", FerroStudioCommand::ZoomBy { factor: 0.8 }))
                .child(make_cmd_btn(
                    "Zoom Fit",
                    FerroStudioCommand::ZoomToFit {
                        layout: "Model".to_string(),
                        margin_ratio: 0.1,
                    },
                ))
                .child(make_cmd_btn("Undo", FerroStudioCommand::Undo))
                .child(make_cmd_btn("Redo", FerroStudioCommand::Redo)),
        )
        .into()
}

fn main() {
    let initial_sample = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "pid".to_string());
    launch_themed(
        || ferroui_themes_winui::WinUITheme::new().as_style(),
        move || {
            window()
                .title("netDxf.Shadow Studio (FerroUI)")
                .width(960.0)
                .height(640.0)
                .child(build_studio_view(initial_sample.clone()))
                .into()
        },
        |_| {},
    );
}
