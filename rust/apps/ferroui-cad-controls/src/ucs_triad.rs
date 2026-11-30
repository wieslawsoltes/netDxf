//! Bottom-left Shadow Studio CAD UCS Triad control (`cad/cad.css:44`, `studio-shell.html:29`).

use crate::theme::ui_typeface;
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{
    Color, DrawingContext, FlowDirection, FormattedText, IBrush, IImmutableBrush, IPen,
    PenLineCap, PenLineJoin,
};
use ferroui_base::utilities::locale;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Point, Rect,
    Ref, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use std::cell::Cell;
use std::rc::Rc;

/// Native FerroUI `CadUcsTriad` rendering the bottom-left 62x62px UCS triad (`Y`, `X`, optional
/// isometric `Z` axis in 3D view modes, and origin square `□`).
#[repr(C)]
pub struct CadUcsTriad {
    base: Control,
    is_3d: Cell<bool>,
}

ferro_class!(CadUcsTriad: Control);
ferro_impl_classes!(
    CadUcsTriad: FerroObjectImpl,
    StyledElementImpl,
    LayoutableImpl,
    InteractiveImpl,
    ControlImpl
);
ferro_class_info!(CadUcsTriad { new: CadUcsTriad::new });

impl CadUcsTriad {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            is_3d: Cell::new(false),
        }
    }

    pub fn new() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_width(64.0);
        this.set_height(64.0);
        this.set_is_hit_test_visible(false);
        this
    }

    pub fn set_projection_3d(&self, is_3d: bool) {
        if self.is_3d.get() != is_3d {
            self.is_3d.set(is_3d);
            self.invalidate_visual();
        }
    }
}

impl InputElementImpl for CadUcsTriad {}

impl VisualImpl for CadUcsTriad {
    fn render(this: &Self, context: &mut DrawingContext) {
        let is_3d = this.is_3d.get();
        let ox = if is_3d { 24.0 } else { 12.0 };
        let oy = 48.0;
        let axis_len = 36.0;
        let tf = ui_typeface();

        let stroke_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xD7, 0xE0, 0xEE)));
        let y_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x6D, 0xC4, 0x99)));
        let x_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xE0, 0x7A, 0x86)));
        let z_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x60, 0xCD, 0xFF)));

        let axis_pen = |b: Rc<dyn IImmutableBrush>| -> Rc<dyn IPen> {
            Rc::new(ImmutablePen::new(
                Some(b),
                1.5,
                None,
                PenLineCap::Square,
                PenLineJoin::Miter,
                10.0,
            ))
        };

        let y_pen = axis_pen(y_brush);
        let x_pen = axis_pen(x_brush);
        let z_pen = axis_pen(z_brush);
        let box_pen = axis_pen(stroke_brush);
        let txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xD7, 0xE0, 0xEE)));

        if is_3d {
            // Isometric 3-axis triad (Z up, X down-right, Y up-left)
            let z_end = Point::new(ox, oy - 34.0);
            let x_end = Point::new(ox + 28.0, oy + 10.0);
            let y_end = Point::new(ox - 20.0, oy - 10.0);
            context.draw_line(&z_pen, Point::new(ox, oy), z_end);
            context.draw_line(&x_pen, Point::new(ox, oy), x_end);
            context.draw_line(&y_pen, Point::new(ox, oy), y_end);
            context.draw_rectangle_outline(&box_pen, Rect::new(ox - 3.0, oy - 3.0, 6.0, 6.0), 0.0);

            for (lbl, pt) in [
                ("Z", Point::new(z_end.x + 3.0, z_end.y - 4.0)),
                ("X", Point::new(x_end.x + 2.0, x_end.y - 6.0)),
                ("Y", Point::new(y_end.x - 8.0, y_end.y - 8.0)),
            ] {
                let ft = FormattedText::new(
                    lbl,
                    locale!("en-US"),
                    FlowDirection::LeftToRight,
                    tf.clone(),
                    9.5,
                    Some(Rc::clone(&txt)),
                );
                context.draw_text(&ft, pt);
            }
            return;
        }

        // Standard 2D Plan UCS triad: Y axis (up) + X axis (right) + origin square □
        context.draw_line(&y_pen, Point::new(ox, oy), Point::new(ox, oy - axis_len));
        context.draw_line(
            &y_pen,
            Point::new(ox - 3.0, oy - axis_len + 5.0),
            Point::new(ox, oy - axis_len),
        );
        context.draw_line(
            &y_pen,
            Point::new(ox + 3.0, oy - axis_len + 5.0),
            Point::new(ox, oy - axis_len),
        );

        context.draw_line(&x_pen, Point::new(ox, oy), Point::new(ox + axis_len, oy));
        context.draw_line(
            &x_pen,
            Point::new(ox + axis_len - 5.0, oy - 3.0),
            Point::new(ox + axis_len, oy),
        );
        context.draw_line(
            &x_pen,
            Point::new(ox + axis_len - 5.0, oy + 3.0),
            Point::new(ox + axis_len, oy),
        );

        context.draw_rectangle_outline(&box_pen, Rect::new(ox - 3.5, oy - 3.5, 7.0, 7.0), 0.0);

        let y_ft = FormattedText::new(
            "Y",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            tf.clone(),
            10.0,
            Some(Rc::clone(&txt)),
        );
        let x_ft = FormattedText::new(
            "X",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            tf,
            10.0,
            Some(txt),
        );
        context.draw_text(&y_ft, Point::new(ox + 4.0, oy - axis_len - 4.0));
        context.draw_text(&x_ft, Point::new(ox + axis_len + 3.0, oy - 7.0));
    }
}
