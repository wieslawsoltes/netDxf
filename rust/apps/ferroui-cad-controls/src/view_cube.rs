//! Interactive Shadow Studio CAD ViewCube + Compass control (`cad/cad.css:40`, `studio-shell.html:27`).

use crate::theme::{brush_linear_diag, color_rgb, ui_typeface, COLOR_ACCENT, RADIUS_MD};
use ferroui_base::input::{InputElementImpl, PointerEventArgs, PointerPressedEventArgs};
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
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Callback = Rc<dyn Fn()>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverZone {
    None,
    Home,
    North,
    Cube,
}

/// Native FerroUI `CadViewCube` rendering a circular compass ring, metallic Fluent gradient
/// `TOP`/`ISO`/`PERSP` cube face, cardinal `N/E/S/W` labels, top-left Home (`⌂`) reset/extents
/// hotspot, live hover highlights, and `WCS` indicator.
#[repr(C)]
pub struct CadViewCube {
    base: Control,
    label: RefCell<String>,
    hover: Cell<HoverZone>,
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
            hover: Cell::new(HoverZone::None),
            on_cube_click: RefCell::new(None),
            on_north_click: RefCell::new(None),
        }
    }

    pub fn new_empty() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_width(88.0);
        this.set_height(100.0);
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

    fn hit_zone(pos: Point) -> HoverZone {
        if pos.x <= 22.0 && pos.y <= 22.0 {
            HoverZone::Home
        } else if pos.y < 18.0 && (26.0..=62.0).contains(&pos.x) {
            HoverZone::North
        } else if (20.0..=68.0).contains(&pos.x) && (22.0..=68.0).contains(&pos.y) {
            HoverZone::Cube
        } else {
            HoverZone::None
        }
    }
}

impl InputElementImpl for CadViewCube {
    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        let pos = e.get_position(Some(this));
        let next = Self::hit_zone(pos);
        if this.hover.get() != next {
            this.hover.set(next);
            this.invalidate_visual();
        }
    }

    fn on_pointer_exited(this: &Self, _e: &PointerEventArgs) {
        if this.hover.get() != HoverZone::None {
            this.hover.set(HoverZone::None);
            this.invalidate_visual();
        }
    }

    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        let pos = e.get_position(Some(this));
        match Self::hit_zone(pos) {
            HoverZone::Home | HoverZone::North => {
                if let Some(cb) = this.on_north_click.borrow().clone() {
                    cb();
                }
            }
            HoverZone::Cube | HoverZone::None => {
                if let Some(cb) = this.on_cube_click.borrow().clone() {
                    cb();
                }
            }
        }
        e.set_handled(true);
    }
}

impl VisualImpl for CadViewCube {
    fn render(this: &Self, context: &mut DrawingContext) {
        let cx = 44.0;
        let cy = 46.0;
        let ring_r = 36.0;
        let hover = this.hover.get();
        let tf = ui_typeface();

        // Subtle translucent circular Fluent compass ring
        let ring_bg: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(175, 28, 34, 42)));
        let ring_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(if hover != HoverZone::None {
                color_rgb(COLOR_ACCENT)
            } else {
                Color::from_rgb(0x69, 0x76, 0x85)
            })) as Rc<dyn IImmutableBrush>),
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

        // Top-left Home (⌂) Zoom Extents badge
        let home_rect = Rect::new(2.0, 2.0, 18.0, 18.0);
        let home_bg: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(
            if hover == HoverZone::Home {
                Color::from_argb(230, 31, 109, 168)
            } else {
                Color::from_argb(190, 38, 45, 56)
            },
        ));
        let home_border: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(
                if hover == HoverZone::Home {
                    color_rgb(COLOR_ACCENT)
                } else {
                    Color::from_rgb(0x55, 0x62, 0x74)
                },
            )) as Rc<dyn IImmutableBrush>),
            1.0,
            None,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        context.fill_rectangle(&home_bg, home_rect, RADIUS_MD as f32);
        context.draw_rectangle_outline(&home_border, home_rect, RADIUS_MD as f32);
        // Vector Home house glyph (works identically on desktop and WebAssembly without system fallback fonts)
        let home_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0xE8, 0xF0, 0xFA,
            ))) as Rc<dyn IImmutableBrush>),
            1.35,
            None,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        let hcx = home_rect.x + home_rect.width * 0.5;
        let hcy = home_rect.y + home_rect.height * 0.5;
        context.draw_line(&home_pen, Point::new(hcx - 5.0, hcy + 0.5), Point::new(hcx, hcy - 4.5));
        context.draw_line(&home_pen, Point::new(hcx, hcy - 4.5), Point::new(hcx + 5.0, hcy + 0.5));
        context.draw_line(&home_pen, Point::new(hcx - 3.5, hcy - 0.5), Point::new(hcx - 3.5, hcy + 4.5));
        context.draw_line(&home_pen, Point::new(hcx - 3.5, hcy + 4.5), Point::new(hcx + 3.5, hcy + 4.5));
        context.draw_line(&home_pen, Point::new(hcx + 3.5, hcy + 4.5), Point::new(hcx + 3.5, hcy - 0.5));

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

        // Metallic Fluent gradient cube face (44x40px centered)
        let cube_rect = Rect::new(cx - 22.0, cy - 20.0, 44.0, 40.0);
        let grad_brush = if hover == HoverZone::Cube {
            brush_linear_diag(0xECF4FC, 0x9BB5CE)
        } else {
            brush_linear_diag(0xDCE4EE, 0x8291A3)
        };
        let cube_border: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(
                if hover == HoverZone::Cube {
                    color_rgb(COLOR_ACCENT)
                } else {
                    Color::from_rgb(0x4A, 0x55, 0x64)
                },
            )) as Rc<dyn IImmutableBrush>),
            if hover == HoverZone::Cube { 1.6 } else { 1.2 },
            None,
            PenLineCap::Flat,
            PenLineJoin::Miter,
            10.0,
        ));
        context.fill_rectangle(&grad_brush, cube_rect, RADIUS_MD as f32);
        context.draw_rectangle_outline(&cube_border, cube_rect, RADIUS_MD as f32);

        // Inner subtle Fluent highlight bevel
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
        context.draw_rectangle_outline(&bevel_pen, cube_rect.deflate(1.5), 2.5);

        let dark_txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x18, 0x20, 0x2A)));
        let light_txt: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xC9, 0xD3, 0xDF)));
        let north_txt: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(
            if hover == HoverZone::North {
                Color::from_rgb(0xFF, 0xE1, 0x69)
            } else {
                color_rgb(COLOR_ACCENT)
            },
        ));

        let face = this.label.borrow().clone();
        let face_ft = FormattedText::new(
            &face,
            locale!("en-US"),
            FlowDirection::LeftToRight,
            tf.clone(),
            10.5,
            Some(dark_txt),
        );
        context.draw_text(
            &face_ft,
            Point::new(cx - face_ft.width() * 0.5, cy - face_ft.height() * 0.5),
        );

        // Cardinal N / E / S / W
        let n_ft = FormattedText::new(
            "N",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            tf.clone(),
            9.5,
            Some(north_txt),
        );
        context.draw_text(&n_ft, Point::new(cx - n_ft.width() * 0.5, 2.0));

        for (ch, px, py) in [
            ("E", cx + ring_r - 1.0, cy - 5.5),
            ("W", cx - ring_r - 7.5, cy - 5.5),
            ("S", cx - 3.0, cy + ring_r - 11.0),
        ] {
            let ft = FormattedText::new(
                ch,
                locale!("en-US"),
                FlowDirection::LeftToRight,
                tf.clone(),
                8.5,
                Some(Rc::clone(&light_txt)),
            );
            context.draw_text(&ft, Point::new(px, py));
        }

        // WCS pill badge at bottom
        let wcs_ft = FormattedText::new(
            "WCS",
            locale!("en-US"),
            FlowDirection::LeftToRight,
            tf,
            9.0,
            Some(light_txt),
        );
        let pill_w = wcs_ft.width() + 12.0;
        let pill = Rect::new(cx - pill_w * 0.5, 83.5, pill_w, 14.5);
        let pill_bg: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(180, 32, 38, 48)));
        context.fill_rectangle(&pill_bg, pill, 3.0);
        context.draw_text(
            &wcs_ft,
            Point::new(cx - wcs_ft.width() * 0.5, 84.5),
        );
    }
}
