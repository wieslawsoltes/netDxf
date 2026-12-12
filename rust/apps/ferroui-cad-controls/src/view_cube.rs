//! Interactive Shadow Studio CAD ViewCube + Compass control (`cad/cad.css:40`, `studio-shell.html:27`).

use crate::theme::{brush_linear_diag, color_rgb, ui_typeface, COLOR_ACCENT, RADIUS_MD};
use ferroui_base::input::{InputElementImpl, PointerEventArgs, PointerPressedEventArgs};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::text_formatting::{TextShaper, TextShaperOptions};
use ferroui_base::media::{
    Color, DrawingContext, FontManager, GlyphInfoList, GlyphRun, GlyphTypeface, IBrush,
    IImmutableBrush, IPen, PenLineCap, PenLineJoin,
};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Matrix, Point,
    Rect, Ref, StyledElementImpl, VisualImpl,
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

struct ViewCubeCache {
    ring_bg: Rc<dyn IBrush>,
    ring_pen_idle: Rc<dyn IPen>,
    ring_pen_hover: Rc<dyn IPen>,
    home_bg_idle: Rc<dyn IBrush>,
    home_bg_hover: Rc<dyn IBrush>,
    home_border_idle: Rc<dyn IPen>,
    home_border_hover: Rc<dyn IPen>,
    home_pen: Rc<dyn IPen>,
    tick_pen: Rc<dyn IPen>,
    cube_grad_idle: Rc<dyn IBrush>,
    cube_grad_hover: Rc<dyn IBrush>,
    cube_border_idle: Rc<dyn IPen>,
    cube_border_hover: Rc<dyn IPen>,
    bevel_pen: Rc<dyn IPen>,
    dark_txt: Rc<dyn IBrush>,
    light_txt: Rc<dyn IBrush>,
    north_txt_idle: Rc<dyn IBrush>,
    north_txt_hover: Rc<dyn IBrush>,
    pill_bg: Rc<dyn IBrush>,
    glyph_typeface: Option<Rc<GlyphTypeface>>,
    n_run: Option<(Rc<GlyphRun>, f64)>,
    e_run: Option<Rc<GlyphRun>>,
    w_run: Option<Rc<GlyphRun>>,
    s_run: Option<Rc<GlyphRun>>,
    wcs_run: Option<(Rc<GlyphRun>, f64)>,
    face_label: String,
    face_run: Option<(Rc<GlyphRun>, f64, f64)>,
}

fn shape_static_run(gt: &Option<Rc<GlyphTypeface>>, text: &str, em: f64) -> Option<(Rc<GlyphRun>, f64, f64)> {
    let gt = gt.as_ref()?;
    let shaped = TextShaper::current().shape_str(
        text,
        &TextShaperOptions::with_all(gt.clone(), em, 0, None, 0.0, 0.0, None),
    );
    let gr = GlyphRun::new(
        gt.clone(),
        em,
        shaped.text().clone(),
        GlyphInfoList::ShapedBuffer(shaped),
        None,
        0,
    );
    let m = gr.metrics();
    Some((gr, m.width, m.height))
}

impl ViewCubeCache {
    fn new() -> Self {
        let mk_pen = |c: Color, w: f64, cap: PenLineCap, join: PenLineJoin| -> Rc<dyn IPen> {
            Rc::new(ImmutablePen::new(
                Some(Rc::new(ImmutableSolidColorBrush::new(c)) as Rc<dyn IImmutableBrush>),
                w,
                None,
                cap,
                join,
                10.0,
            ))
        };
        let tf = ui_typeface();
        let gt = FontManager::current().try_get_glyph_typeface(&tf);
        let n_run = shape_static_run(&gt, "N", 9.5).map(|(g, w, _)| (g, w));
        let e_run = shape_static_run(&gt, "E", 8.5).map(|(g, _, _)| g);
        let w_run = shape_static_run(&gt, "W", 8.5).map(|(g, _, _)| g);
        let s_run = shape_static_run(&gt, "S", 8.5).map(|(g, _, _)| g);
        let wcs_run = shape_static_run(&gt, "WCS", 9.0).map(|(g, w, _)| (g, w));
        Self {
            ring_bg: Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(175, 28, 34, 42))),
            ring_pen_idle: mk_pen(Color::from_rgb(0x69, 0x76, 0x85), 1.4, PenLineCap::Round, PenLineJoin::Round),
            ring_pen_hover: mk_pen(color_rgb(COLOR_ACCENT), 1.4, PenLineCap::Round, PenLineJoin::Round),
            home_bg_idle: Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(190, 38, 45, 56))),
            home_bg_hover: Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(230, 31, 109, 168))),
            home_border_idle: mk_pen(Color::from_rgb(0x55, 0x62, 0x74), 1.0, PenLineCap::Round, PenLineJoin::Round),
            home_border_hover: mk_pen(color_rgb(COLOR_ACCENT), 1.0, PenLineCap::Round, PenLineJoin::Round),
            home_pen: mk_pen(Color::from_rgb(0xE8, 0xF0, 0xFA), 1.35, PenLineCap::Round, PenLineJoin::Round),
            tick_pen: mk_pen(Color::from_rgb(0x8C, 0x9B, 0xAC), 1.0, PenLineCap::Flat, PenLineJoin::Miter),
            cube_grad_idle: brush_linear_diag(0xDCE4EE, 0x8291A3),
            cube_grad_hover: brush_linear_diag(0xECF4FC, 0x9BB5CE),
            cube_border_idle: mk_pen(Color::from_rgb(0x4A, 0x55, 0x64), 1.2, PenLineCap::Flat, PenLineJoin::Miter),
            cube_border_hover: mk_pen(color_rgb(COLOR_ACCENT), 1.6, PenLineCap::Flat, PenLineJoin::Miter),
            bevel_pen: mk_pen(Color::from_argb(140, 255, 255, 255), 0.8, PenLineCap::Flat, PenLineJoin::Miter),
            dark_txt: Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x18, 0x20, 0x2A))),
            light_txt: Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xC9, 0xD3, 0xDF))),
            north_txt_idle: Rc::new(ImmutableSolidColorBrush::new(color_rgb(COLOR_ACCENT))),
            north_txt_hover: Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xFF, 0xE1, 0x69))),
            pill_bg: Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(180, 32, 38, 48))),
            glyph_typeface: gt,
            n_run,
            e_run,
            w_run,
            s_run,
            wcs_run,
            face_label: String::new(),
            face_run: None,
        }
    }

    fn face_glyph_run(&mut self, face: &str) -> Option<(Rc<GlyphRun>, f64, f64)> {
        if self.face_label != face || self.face_run.is_none() {
            self.face_label.clear();
            self.face_label.push_str(face);
            self.face_run = shape_static_run(&self.glyph_typeface, face, 10.5);
        }
        self.face_run.as_ref().map(|(g, w, h)| (Rc::clone(g), *w, *h))
    }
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
    render_cache: RefCell<Option<ViewCubeCache>>,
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
            render_cache: RefCell::new(None),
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
        let face = this.label.borrow().clone();

        let mut cache_slot = this.render_cache.borrow_mut();
        let cache = cache_slot.get_or_insert_with(ViewCubeCache::new);

        // Subtle translucent circular Fluent compass ring
        let ring_pen = if hover != HoverZone::None {
            &cache.ring_pen_hover
        } else {
            &cache.ring_pen_idle
        };
        context.draw_ellipse(
            Some(&cache.ring_bg),
            Some(ring_pen),
            Rect::new(cx - ring_r, cy - ring_r, ring_r * 2.0, ring_r * 2.0),
        );

        // Top-left Home (⌂) Zoom Extents badge
        let home_rect = Rect::new(2.0, 2.0, 18.0, 18.0);
        let home_bg = if hover == HoverZone::Home {
            &cache.home_bg_hover
        } else {
            &cache.home_bg_idle
        };
        let home_border = if hover == HoverZone::Home {
            &cache.home_border_hover
        } else {
            &cache.home_border_idle
        };
        context.fill_rectangle(home_bg, home_rect, RADIUS_MD as f32);
        context.draw_rectangle_outline(home_border, home_rect, RADIUS_MD as f32);
        let hcx = home_rect.x + home_rect.width * 0.5;
        let hcy = home_rect.y + home_rect.height * 0.5;
        context.draw_line(&cache.home_pen, Point::new(hcx - 5.0, hcy + 0.5), Point::new(hcx, hcy - 4.5));
        context.draw_line(&cache.home_pen, Point::new(hcx, hcy - 4.5), Point::new(hcx + 5.0, hcy + 0.5));
        context.draw_line(&cache.home_pen, Point::new(hcx - 3.5, hcy - 0.5), Point::new(hcx - 3.5, hcy + 4.5));
        context.draw_line(&cache.home_pen, Point::new(hcx - 3.5, hcy + 4.5), Point::new(hcx + 3.5, hcy + 4.5));
        context.draw_line(&cache.home_pen, Point::new(hcx + 3.5, hcy + 4.5), Point::new(hcx + 3.5, hcy - 0.5));

        // Cardinal tick marks
        for &(dx, dy) in &[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
            context.draw_line(
                &cache.tick_pen,
                Point::new(cx + dx * (ring_r - 4.0), cy + dy * (ring_r - 4.0)),
                Point::new(cx + dx * (ring_r + 1.0), cy + dy * (ring_r + 1.0)),
            );
        }

        // Metallic Fluent gradient cube face (44x40px centered)
        let cube_rect = Rect::new(cx - 22.0, cy - 20.0, 44.0, 40.0);
        let grad_brush = if hover == HoverZone::Cube {
            &cache.cube_grad_hover
        } else {
            &cache.cube_grad_idle
        };
        let cube_border = if hover == HoverZone::Cube {
            &cache.cube_border_hover
        } else {
            &cache.cube_border_idle
        };
        context.fill_rectangle(grad_brush, cube_rect, RADIUS_MD as f32);
        context.draw_rectangle_outline(cube_border, cube_rect, RADIUS_MD as f32);
        context.draw_rectangle_outline(&cache.bevel_pen, cube_rect.deflate(1.5), 2.5);

        let draw_run = |ctx: &mut DrawingContext, gr: &Rc<GlyphRun>, brush: &Rc<dyn IBrush>, x: f64, y: f64| {
            let tok = ctx.push_transform(Matrix::create_translation(x, y));
            ctx.draw_glyph_run(Some(brush), gr);
            ctx.pop(tok);
        };

        if let Some((face_gr, fw, fh)) = cache.face_glyph_run(&face) {
            draw_run(context, &face_gr, &cache.dark_txt, cx - fw * 0.5, cy - fh * 0.5);
        }

        let north_txt = if hover == HoverZone::North {
            &cache.north_txt_hover
        } else {
            &cache.north_txt_idle
        };
        if let Some((ref n_gr, nw)) = cache.n_run {
            draw_run(context, n_gr, north_txt, cx - nw * 0.5, 2.0);
        }
        if let Some(ref e_gr) = cache.e_run {
            draw_run(context, e_gr, &cache.light_txt, cx + ring_r - 1.0, cy - 5.5);
        }
        if let Some(ref w_gr) = cache.w_run {
            draw_run(context, w_gr, &cache.light_txt, cx - ring_r - 7.5, cy - 5.5);
        }
        if let Some(ref s_gr) = cache.s_run {
            draw_run(context, s_gr, &cache.light_txt, cx - 3.0, cy + ring_r - 11.0);
        }

        // WCS pill badge at bottom
        if let Some((ref wcs_gr, wcs_w)) = cache.wcs_run {
            let pill_w = wcs_w + 12.0;
            let pill = Rect::new(cx - pill_w * 0.5, 83.5, pill_w, 14.5);
            context.fill_rectangle(&cache.pill_bg, pill, 3.0);
            draw_run(context, wcs_gr, &cache.light_txt, cx - wcs_w * 0.5, 84.5);
        }
    }
}
