//! Interactive AutoCAD / Shadow Studio ViewCube + Compass control (`cad/cad.css:40`, `studio-shell.html:27`).

use crate::theme::brush_linear_diag;
use ferroui_base::input::{InputElementImpl, PointerPressedEventArgs};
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
use std::cell::RefCell;
use std::rc::Rc;

type Callback = Rc<dyn Fn()>;

/// Native FerroUI `CadViewCube` rendering the Shadow Studio circular compass ring (`#697685`),
/// metallic gradient `TOP`/`ISO`/`PERSP` cube face (`#e0e5eb → #8795a5`), cardinal `N/E/S/W`
/// labels, and `WCS` indicator.
#[repr(C)]
pub struct CadViewCube {
    base: Control,
    label: RefCell<String>,
    on_cube_click: RefCell<Option<Callback>>,
    on_north_click: RefCell<Option<Callback>>,
}

ferro_class!(CadViewCube: Control);
ferro_impl_classes!(
    CadViewCube: FerroObjectImpl,
    StyledElementImpl,
    LayoutableImpl,
    InteractiveImpl,
    ControlImpl
);
ferro_class_info!(CadViewCube { new: CadViewCube::new_empty });

impl CadViewCube {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            label: RefCell::new("TOP".to_string()),
            on_cube_click: RefCell::new(None),
            on_north_click: RefCell::new(None),
        }
    }

    pub fn new_empty() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_width(84.0);
        this.set_height(98.0);
        this
    }

    pub fn new(
        label: impl Into<String>,
        on_cube_click: impl Fn() + 'static,
        on_north_click: impl Fn() + 'static,
    ) -> Ref<Self> {
        let this = Self::new_empty();
        *this.label.borrow_mut() = label.into();
        *this.on_cube_click.borrow_mut() = Some(Rc::new(on_cube_click));
        *this.on_north_click.borrow_mut() = Some(Rc::new(on_north_click));
        this
    }

    pub fn set_label(&self, label: impl Into<String>) {
        let next = label.into();
        if *self.label.borrow() == next {
            return;
        }
        *self.label.borrow_mut() = next;
        self.invalidate_visual();
    }
}

impl InputElementImpl for CadViewCube {
    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        let pos = e.get_position(Some(this));
        if pos.y < 18.0 {
            if let Some(cb) = this.on_north_click.borrow().clone() {
                cb();
            }
        } else if let Some(cb) = this.on_cube_click.borrow().clone() {
            cb();
        }
        e.set_handled(true);
    }
}

impl VisualImpl for CadViewCube {
    fn render(this: &Self, context: &mut DrawingContext) {
        let cx = 42.0;
        let cy = 44.0;
        let ring_r = 36.0;

        // Subtle dark circular backdrop
        let ring_bg: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(150, 32, 39, 47)));
        let ring_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0x69, 0x76, 0x85,
            ))) as Rc<dyn IImmutableBrush>),
            1.4,
            None,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        context.draw_ellipse(
            Some(&ring_bg),
            Some(&ring_pen),
            Rect::new(cx - ring_r, cy - ring_r, ring_r * 2.0, ring_r * 2.0),
        );

        // Cardinal tick marks
        let tick_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0x8C, 0x9B, 0xAC,
            ))) as Rc<dyn IImmutableBrush>),
            1.0,
            None,
            PenLineCap::Flat,
            PenLineJoin::Miter,
            10.0,
        ));
        for &(dx, dy) in &[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
            context.draw_line(
                &tick_pen,
                Point::new(cx + dx * (ring_r - 4.0), cy + dy * (ring_r - 4.0)),
                Point::new(cx + dx * (ring_r + 1.0), cy + dy * (ring_r + 1.0)),
            );
        }

        // Metallic gradient cube face (44x40px centered) matching Shadow Studio `linear-gradient(135deg,#e0e5eb,#8795a5)`
        let cube_rect = Rect::new(cx - 22.0, cy - 20.0, 44.0, 40.0);
        let grad_brush = brush_linear_diag(0xE0E5EB, 0x8795A5);
        let cube_border: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0x4A, 0x55, 0x64,
            ))) as Rc<dyn IImmutableBrush>),
            1.2,
            None,
            PenLineCap::Flat,
            PenLineJoin::Miter,
            10.0,
        ));
        context.fill_rectangle(&grad_brush, cube_rect, 2.0);
        context.draw_rectangle_outline(&cube_border, cube_rect, 2.0);

        // Inner subtle highlight bevel
        let bevel_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(
                140, 255, 255, 255,
            ))) as Rc<dyn IImmutableBrush>),
            0.8,
            None,
            PenLineCap::Flat,
            PenLineJoin::Miter,
            10.0,
        ));
        context.draw_rectangle_outline(&bevel_pen, cube_rect.deflate(1.5), 1.0);

        let dark_txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x1B, 0x22, 0x2B)));
        let light_txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xC9, 0xD3, 0xDF)));
        let north_txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x68, 0xBA, 0xFF)));

        let face = this.label.borrow().clone();
        let face_ft = FormattedText::new(
            &face,
            locale!("en-US"),
            FlowDirection::LeftToRight,
            Typeface::default(),
            10.5,
            Some(dark_txt),
        );
        let fw = face_ft.width();
        let fh = face_ft.height();
        context.draw_text(&face_ft, Point::new(cx - fw * 0.5, cy - fh * 0.5));

        // Cardinal N / E / S / W
        let n_ft = FormattedText::new(
            "N",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            Typeface::default(),
            9.5,
            Some(north_txt),
        );
        context.draw_text(&n_ft, Point::new(cx - n_ft.width() * 0.5, 1.0));

        for (ch, px, py) in [
            ("E", cx + ring_r - 1.0, cy - 5.5),
            ("W", cx - ring_r - 7.5, cy - 5.5),
            ("S", cx - 3.0, cy + ring_r - 11.0),
        ] {
            let ft = FormattedText::new(
                ch,
                locale!("en-US"),
                FlowDirection::LeftToRight,
                Typeface::default(),
                8.5,
                Some(Rc::clone(&light_txt)),
            );
            context.draw_text(&ft, Point::new(px, py));
        }

        // WCS label at bottom
        let wcs_ft = FormattedText::new(
            "WCS",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            Typeface::default(),
            9.5,
            Some(light_txt),
        );
        context.draw_text(&wcs_ft, Point::new(cx - wcs_ft.width() * 0.5, 83.0));
    }
}
