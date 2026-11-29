//! Floating translucent CAD Navigation Bar (`cad/cad.css:41`, `studio-shell.html:28`)
//! and light near-cursor Dynamic Input HUD (`cad/cad.css:45`).

use crate::icons::shell_icon;
use crate::theme::{
    brush_argb, brush_rgb, COLOR_DYN_BG, COLOR_DYN_BORDER, COLOR_DYN_TEXT, COLOR_TEXT_PRIMARY,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{CornerRadius, Thickness};
use ferroui_view::prelude::*;
use std::rc::Rc;

pub struct NavBarCallbacks {
    pub on_pan: Rc<dyn Fn()>,
    pub on_zoom_in: Rc<dyn Fn()>,
    pub on_zoom_out: Rc<dyn Fn()>,
    pub on_zoom_extents: Rc<dyn Fn()>,
    pub on_projection: Rc<dyn Fn()>,
}

/// Exact Shadow Studio floating vertical Navigation Bar (`#363E48ED`, border `#646E7B`,
/// `30x32px` icon buttons using authentic 24x24 SVG stroke icons).
pub fn cad_floating_nav_bar(cb: NavBarCallbacks) -> Element {
    let nav_btn = |icon_name: &'static str, tooltip: &'static str, on_click: Rc<dyn Fn()>| {
        button()
            .width(30.0)
            .height(32.0)
            .padding(Thickness::new(4.0, 4.0, 4.0, 4.0))
            .background(Some(brush_argb(0, 0x000000)))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
            .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
            .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as ferroui_base::BoxedValue))
            .on_click(move |_| on_click())
            .child(shell_icon(icon_name, 18.0, COLOR_TEXT_PRIMARY))
    };

    border()
        .width(36.0)
        .horizontal_alignment(HorizontalAlignment::Right)
        .background(Some(brush_argb(236, 0x363E48)))
        .border_brush(Some(brush_rgb(0x646E7B)))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
        .child(
            stack_panel()
                .orientation(Orientation::Vertical)
                .spacing(1.0)
                .child(nav_btn("pan", "Pan (Space / Middle Drag)", cb.on_pan))
                .child(nav_btn("plus", "Zoom In", cb.on_zoom_in))
                .child(nav_btn("minus", "Zoom Out", cb.on_zoom_out))
                .child(nav_btn("clean", "Zoom Extents", cb.on_zoom_extents))
                .child(nav_btn("workspace", "Cycle View Projection (2D / Iso / Persp)", cb.on_projection)),
        )
        .into()
}

/// Exact Shadow Studio light near-cursor Dynamic Input HUD (`#F0F3F7` bg, `#1B2531` text,
/// `#7A9BBB` border) positioned at `(x, y)` inside the viewport overlay.
pub fn cad_dynamic_input_hud(prompt: &str, coords: &str, x: f64, y: f64) -> Element {
    border()
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Top)
        .margin(Thickness::new(x.max(8.0), y.max(8.0), 0.0, 0.0))
        .background(Some(brush_rgb(COLOR_DYN_BG)))
        .border_brush(Some(brush_rgb(COLOR_DYN_BORDER)))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
        .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
        .is_hit_test_visible(false)
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .vertical_alignment(VerticalAlignment::Center)
                .child(
                    text_block()
                        .text(prompt.to_string())
                        .font_size(11.0)
                        .foreground(Some(brush_rgb(COLOR_DYN_TEXT))),
                )
                .child(
                    text_block()
                        .text(coords.to_string())
                        .font_size(11.0)
                        .foreground(Some(brush_rgb(0x195382))),
                ),
        )
        .into()
}
