//! Reusable vector schematic & mini-preview FerroUI `Control` (`CadSchematicCanvas`).
//!
//! Renders crisp inline vector schematics inside Studio palettes matching original Shadow Studio:
//! - Topology Graph overview thumbnail (`Graph` palette)
//! - Source Reference DAG / Condensation DAG (`References` palette)
//! - Discipline Connectivity Ports / Condensation schematic (`Modules > Connectivity`)
//! - Side-by-side Before / After Edit Preview visual comparison (`Edit Previews` palette)

use crate::theme::color_rgb;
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
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct SchematicNode {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub color: u32,
    pub label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SchematicEdge {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub color: u32,
    pub width: f64,
}

#[derive(Clone, Debug)]
pub struct SchematicSegment {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub color: u32,
    pub width: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SchematicModel {
    pub background: u32,
    pub title: String,
    pub nodes: Vec<SchematicNode>,
    pub edges: Vec<SchematicEdge>,
    pub segments: Vec<SchematicSegment>,
    pub empty_message: String,
}

/// Native FerroUI vector schematic canvas control that auto-fits its geometry into bounds.
#[repr(C)]
pub struct CadSchematicCanvas {
    base: Control,
    model: RefCell<SchematicModel>,
}

ferro_class!(CadSchematicCanvas: Control);
ferro_impl_classes!(
    CadSchematicCanvas: FerroObjectImpl,
    StyledElementImpl,
    LayoutableImpl,
    InteractiveImpl,
    ControlImpl
);
ferro_class_info!(CadSchematicCanvas { new: CadSchematicCanvas::new_empty });

impl CadSchematicCanvas {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            model: RefCell::new(SchematicModel {
                background: 0x1E242C,
                ..Default::default()
            }),
        }
    }

    pub fn new_empty() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_height(150.0);
        this
    }

    pub fn with_model(model: SchematicModel, height: f64) -> Ref<Self> {
        let this = Self::new_empty();
        this.set_height(height);
        *this.model.borrow_mut() = model;
        this
    }
}

impl InputElementImpl for CadSchematicCanvas {}

impl VisualImpl for CadSchematicCanvas {
    fn render(this: &Self, context: &mut DrawingContext) {
        let bounds = this.bounds();
        let w = bounds.width.max(40.0);
        let h = bounds.height.max(40.0);
        let model = this.model.borrow();

        // Background + subtle CAD border
        let bg: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(color_rgb(
            if model.background == 0 {
                0x1E242C
            } else {
                model.background
            },
        )));
        let border_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0x46, 0x50, 0x5E,
            ))) as Rc<dyn IImmutableBrush>),
            1.0,
            None,
            PenLineCap::Flat,
            PenLineJoin::Miter,
            10.0,
        ));
        let frame_rect = Rect::new(0.0, 0.0, w, h);
        context.fill_rectangle(&bg, frame_rect, crate::theme::RADIUS_MD as f32);
        context.draw_rectangle_outline(&border_pen, frame_rect, crate::theme::RADIUS_MD as f32);
        let clip = context.push_clip(Rect::new(1.0, 1.0, (w - 2.0).max(1.0), (h - 2.0).max(1.0)));

        // Compute world bounds across all nodes, edges, and segments
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut include = |x: f64, y: f64| {
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        };
        for n in &model.nodes {
            include(n.x, n.y);
        }
        for e in &model.edges {
            include(e.x0, e.y0);
            include(e.x1, e.y1);
        }
        for s in &model.segments {
            include(s.x0, s.y0);
            include(s.x1, s.y1);
        }

        if !min_x.is_finite() {
            let msg = if model.empty_message.is_empty() {
                "No schematic geometry"
            } else {
                &model.empty_message
            };
            let muted: Rc<dyn IBrush> =
                Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0x8E, 0x99, 0xAA)));
            let ft = FormattedText::new(
                msg,
                locale!("en-US"),
                FlowDirection::LeftToRight,
                Typeface::default(),
                10.5,
                Some(muted),
            );
            context.draw_text(
                &ft,
                Point::new((w - ft.width()) * 0.5, (h - ft.height()) * 0.5),
            );
            context.pop(clip);
            return;
        }

        let pad_x = 14.0;
        let pad_top = if model.title.is_empty() { 12.0 } else { 24.0 };
        let pad_bot = 12.0;
        let span_x = (max_x - min_x).max(1e-6);
        let span_y = (max_y - min_y).max(1e-6);
        let avail_w = (w - pad_x * 2.0).max(10.0);
        let avail_h = (h - pad_top - pad_bot).max(10.0);
        let scale = (avail_w / span_x).min(avail_h / span_y);
        let ox = pad_x + (avail_w - span_x * scale) * 0.5;
        let oy = pad_top + (avail_h - span_y * scale) * 0.5;

        let to_screen = |x: f64, y: f64| -> Point {
            let sx = ox + (x - min_x) * scale;
            let sy = oy + (max_y - y) * scale;
            Point::new(sx, sy)
        };

        // Render geometry segments
        for seg in &model.segments {
            if !(seg.x0.is_finite() && seg.y0.is_finite() && seg.x1.is_finite() && seg.y1.is_finite()) {
                continue;
            }
            let width = if seg.width.is_finite() {
                seg.width.clamp(0.8, 12.0)
            } else {
                1.0
            };
            let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
                Some(Rc::new(ImmutableSolidColorBrush::new(color_rgb(seg.color)))
                    as Rc<dyn IImmutableBrush>),
                width,
                None,
                PenLineCap::Round,
                PenLineJoin::Round,
                10.0,
            ));
            context.draw_line(&pen, to_screen(seg.x0, seg.y0), to_screen(seg.x1, seg.y1));
        }

        // Render graph edges
        for edge in &model.edges {
            if !(edge.x0.is_finite() && edge.y0.is_finite() && edge.x1.is_finite() && edge.y1.is_finite()) {
                continue;
            }
            let width = if edge.width.is_finite() {
                edge.width.clamp(1.0, 12.0)
            } else {
                1.0
            };
            let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
                Some(Rc::new(ImmutableSolidColorBrush::new(color_rgb(edge.color)))
                    as Rc<dyn IImmutableBrush>),
                width,
                None,
                PenLineCap::Round,
                PenLineJoin::Round,
                10.0,
            ));
            context.draw_line(
                &pen,
                to_screen(edge.x0, edge.y0),
                to_screen(edge.x1, edge.y1),
            );
        }

        // Render graph nodes
        let label_brush: Rc<dyn IBrush> =
            Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xDF, 0xE7, 0xF2)));
        let node_ring: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                0x16, 0x1B, 0x22,
            ))) as Rc<dyn IImmutableBrush>),
            1.0,
            None,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        for node in &model.nodes {
            if !(node.x.is_finite() && node.y.is_finite()) {
                continue;
            }
            let pt = to_screen(node.x, node.y);
            let fill: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(color_rgb(node.color)));
            let r = if node.radius.is_finite() {
                node.radius.clamp(2.2, 8.0)
            } else {
                3.5
            };
            context.draw_ellipse(
                Some(&fill),
                Some(&node_ring),
                Rect::new(pt.x - r, pt.y - r, r * 2.0, r * 2.0),
            );
            if let Some(ref lbl) = node.label {
                let ft = FormattedText::new(
                    lbl,
                    locale!("en-US"),
                    FlowDirection::LeftToRight,
                    Typeface::default(),
                    9.0,
                    Some(Rc::clone(&label_brush)),
                );
                context.draw_text(&ft, Point::new(pt.x + r + 3.0, pt.y - 6.0));
            }
        }

        // Title badge top-left
        if !model.title.is_empty() {
            let title_brush: Rc<dyn IBrush> =
                Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(0xA4, 0xB8, 0xCF)));
            let ft = FormattedText::new(
                &model.title,
                locale!("en-US"),
                FlowDirection::LeftToRight,
                Typeface::default(),
                10.0,
                Some(title_brush),
            );
            context.draw_text(&ft, Point::new(7.0, 4.0));
        }
        context.pop(clip);
    }
}
