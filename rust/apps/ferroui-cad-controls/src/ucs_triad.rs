//! Bottom-left Shadow Studio CAD UCS Triad control (`cad/cad.css:44`, `studio-shell.html:29`).

use crate::theme::ui_typeface;
use ferroui_base::input::InputElementImpl;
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

struct UcsTriadCache {
    y_pen: Rc<dyn IPen>,
    x_pen: Rc<dyn IPen>,
    z_pen: Rc<dyn IPen>,
    box_pen: Rc<dyn IPen>,
    txt_brush: Rc<dyn IBrush>,
    x_2d: Option<Rc<GlyphRun>>,
    y_2d: Option<Rc<GlyphRun>>,
    x_3d: Option<Rc<GlyphRun>>,
    y_3d: Option<Rc<GlyphRun>>,
    z_3d: Option<Rc<GlyphRun>>,
}

impl UcsTriadCache {
    fn new() -> Self {
        let axis_pen = |c: Color| -> Rc<dyn IPen> {
            Rc::new(ImmutablePen::new(
                Some(Rc::new(ImmutableSolidColorBrush::new(c)) as Rc<dyn IImmutableBrush>),
                1.5,
                None,
                PenLineCap::Square,
                PenLineJoin::Miter,
                10.0,
            ))
        };
        let tf = ui_typeface();
        let gt = FontManager::current().try_get_glyph_typeface(&tf);
        let shape = |gt: &Option<Rc<GlyphTypeface>>, s: &str, em: f64| -> Option<Rc<GlyphRun>> {
            let gt = gt.as_ref()?;
            let shaped = TextShaper::current().shape_str(
                s,
                &TextShaperOptions::with_all(gt.clone(), em, 0, None, 0.0, 0.0, None),
            );
            Some(GlyphRun::new(
                gt.clone(),
                em,
                shaped.text().clone(),
                GlyphInfoList::ShapedBuffer(shaped),
                None,
                0,
            ))
        };
        Self {
            y_pen: axis_pen(Color::from_rgb(0x6D, 0xC4, 0x99)),
            x_pen: axis_pen(Color::from_rgb(0xE0, 0x7A, 0x86)),
            z_pen: axis_pen(Color::from_rgb(0x60, 0xCD, 0xFF)),
            box_pen: axis_pen(Color::from_rgb(0xD7, 0xE0, 0xEE)),
            txt_brush: Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xD7, 0xE0, 0xEE))),
            x_2d: shape(&gt, "X", 10.0),
            y_2d: shape(&gt, "Y", 10.0),
            x_3d: shape(&gt, "X", 9.5),
            y_3d: shape(&gt, "Y", 9.5),
            z_3d: shape(&gt, "Z", 9.5),
        }
    }
}

/// Native FerroUI `CadUcsTriad` rendering the bottom-left 62x62px UCS triad (`Y`, `X`, optional
/// isometric `Z` axis in 3D view modes, and origin square `□`).
#[repr(C)]
pub struct CadUcsTriad {
    base: Control,
    is_3d: Cell<bool>,
    render_cache: RefCell<Option<UcsTriadCache>>,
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
            render_cache: RefCell::new(None),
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

        let mut cache_slot = this.render_cache.borrow_mut();
        let cache = cache_slot.get_or_insert_with(UcsTriadCache::new);

        let draw_lbl = |ctx: &mut DrawingContext, gr: &Option<Rc<GlyphRun>>, pt: Point| {
            if let Some(run) = gr {
                let tok = ctx.push_transform(Matrix::create_translation(pt.x, pt.y));
                ctx.draw_glyph_run(Some(&cache.txt_brush), run);
                ctx.pop(tok);
            }
        };

        if is_3d {
            let z_end = Point::new(ox, oy - 34.0);
            let x_end = Point::new(ox + 28.0, oy + 10.0);
            let y_end = Point::new(ox - 20.0, oy - 10.0);
            context.draw_line(&cache.z_pen, Point::new(ox, oy), z_end);
            context.draw_line(&cache.x_pen, Point::new(ox, oy), x_end);
            context.draw_line(&cache.y_pen, Point::new(ox, oy), y_end);
            context.draw_rectangle_outline(&cache.box_pen, Rect::new(ox - 3.0, oy - 3.0, 6.0, 6.0), 0.0);
            draw_lbl(context, &cache.z_3d, Point::new(z_end.x + 3.0, z_end.y - 4.0));
            draw_lbl(context, &cache.x_3d, Point::new(x_end.x + 2.0, x_end.y - 6.0));
            draw_lbl(context, &cache.y_3d, Point::new(y_end.x - 8.0, y_end.y - 8.0));
            return;
        }

        // Standard 2D Plan UCS triad: Y axis (up) + X axis (right) + origin square □
        context.draw_line(&cache.y_pen, Point::new(ox, oy), Point::new(ox, oy - axis_len));
        context.draw_line(
            &cache.y_pen,
            Point::new(ox - 3.0, oy - axis_len + 5.0),
            Point::new(ox, oy - axis_len),
        );
        context.draw_line(
            &cache.y_pen,
            Point::new(ox + 3.0, oy - axis_len + 5.0),
            Point::new(ox, oy - axis_len),
        );

        context.draw_line(&cache.x_pen, Point::new(ox, oy), Point::new(ox + axis_len, oy));
        context.draw_line(
            &cache.x_pen,
            Point::new(ox + axis_len - 5.0, oy - 3.0),
            Point::new(ox + axis_len, oy),
        );
        context.draw_line(
            &cache.x_pen,
            Point::new(ox + axis_len - 5.0, oy + 3.0),
            Point::new(ox + axis_len, oy),
        );

        context.draw_rectangle_outline(&cache.box_pen, Rect::new(ox - 3.5, oy - 3.5, 7.0, 7.0), 0.0);
        draw_lbl(context, &cache.y_2d, Point::new(ox + 4.0, oy - axis_len - 4.0));
        draw_lbl(context, &cache.x_2d, Point::new(ox + axis_len + 3.0, oy - 7.0));
    }
}
