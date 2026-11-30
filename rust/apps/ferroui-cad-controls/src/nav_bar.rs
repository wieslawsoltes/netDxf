//! Floating translucent Fluent WinUI CAD Navigation Bar (`cad/cad.css:41`, `studio-shell.html:28`).

use crate::icons::shell_icon;
use crate::theme::{
    brush_argb, brush_rgb, COLOR_POPUP_BG, COLOR_POPUP_BORDER, COLOR_TEXT_BRIGHT,
    COLOR_TEXT_PRIMARY, RADIUS_LG, RADIUS_MD,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation};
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

/// Floating Fluent WinUI vertical Navigation Bar (`38px` wide, rounded `6px` surface with
/// interactive `:pointerover` / `:pressed` hover classes and optional active-Pan highlight).
pub fn cad_floating_nav_bar(cb: NavBarCallbacks) -> Element {
    cad_floating_nav_bar_with_state(cb, false)
}

pub fn cad_floating_nav_bar_with_state(cb: NavBarCallbacks, pan_active: bool) -> Element {
    let nav_btn = |icon_name: &'static str,
                   tooltip: &'static str,
                   active: bool,
                   on_click: Rc<dyn Fn()>| {
        button()
            .width(30.0)
            .height(30.0)
            .padding(Thickness::uniform(4.0))
            .class(if active {
                "cad-nav-btn-active"
            } else {
                "cad-nav-btn"
            })
            .border_thickness(Thickness::uniform(if active { 1.0 } else { 0.0 }))
            .corner_radius(CornerRadius::uniform(RADIUS_MD))
            .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as ferroui_base::BoxedValue))
            .on_click(move |_| on_click())
            .child(shell_icon(
                icon_name,
                17.0,
                if active {
                    COLOR_TEXT_BRIGHT
                } else {
                    COLOR_TEXT_PRIMARY
                },
            ))
    };

    border()
        .width(38.0)
        .horizontal_alignment(HorizontalAlignment::Right)
        .background(Some(brush_argb(232, COLOR_POPUP_BG)))
        .border_brush(Some(brush_rgb(COLOR_POPUP_BORDER)))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(RADIUS_LG))
        .padding(Thickness::uniform(3.0))
        .child(
            stack_panel()
                .orientation(Orientation::Vertical)
                .spacing(2.0)
                .child(nav_btn("pan", "Pan (Space / Middle Drag)", pan_active, cb.on_pan))
                .child(nav_btn("plus", "Zoom In", false, cb.on_zoom_in))
                .child(nav_btn("minus", "Zoom Out", false, cb.on_zoom_out))
                .child(nav_btn("clean", "Zoom Extents", false, cb.on_zoom_extents))
                .child(nav_btn(
                    "workspace",
                    "Cycle View Projection (2D / Iso / Persp)",
                    false,
                    cb.on_projection,
                )),
        )
        .into()
}
