//! Bottom-left AutoCAD / Shadow Studio UCS Triad control (`cad/cad.css:44`, `studio-shell.html:29`).

use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{
    Color, DrawingContext, FlowDirection, FormattedText, IBrush, IImmutableBrush, IPen,
    PenLineCap, PenLineJoin, Typeface,
};
use ferroui_base::utilities::locale;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Point, Rect,
    Ref, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use std::rc::Rc;

/// Native FerroUI `CadUcsTriad` rendering the bottom-left 56x56px L-axis UCS triad (`Y`, `X`, and
/// origin square `□` in `#D7E0EE`).
#[repr(C)]
pub struct CadUcsTriad {
    base: Control,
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
        }
    }

    pub fn new() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_width(58.0);
        this.set_height(58.0);
        this.set_is_hit_test_visible(false);
        this
    }
}

impl InputElementImpl for CadUcsTriad {}

impl VisualImpl for CadUcsTriad {
    fn render(_this: &Self, context: &mut DrawingContext) {
        let ox = 12.0;
        let oy = 46.0;
        let axis_len = 36.0;

        let stroke_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xD7, 0xE0, 0xEE)));
        let y_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x6D, 0xC4, 0x99)));
        let x_brush: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xE0, 0x7A, 0x86)));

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
        let box_pen = axis_pen(stroke_brush);

        // Y axis (up) + arrow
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

        // X axis (right) + arrow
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

        // Origin box □
        context.draw_rectangle_outline(&box_pen, Rect::new(ox - 3.5, oy - 3.5, 7.0, 7.0), 0.0);

        let txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xD7, 0xE0, 0xEE)));
        let y_ft = FormattedText::new(
            "Y",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            Typeface::default(),
            10.0,
            Some(Rc::clone(&txt)),
        );
        let x_ft = FormattedText::new(
            "X",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            Typeface::default(),
            10.0,
            Some(txt),
        );
        context.draw_text(&y_ft, Point::new(ox + 4.0, oy - axis_len - 4.0));
        context.draw_text(&x_ft, Point::new(ox + axis_len + 3.0, oy - 7.0));
    }
}
