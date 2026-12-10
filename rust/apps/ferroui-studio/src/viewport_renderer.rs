//! High-throughput dual-backend (ProGPU + Skia) CAD viewport rendering engine.
//!
//! Designed around FerroUI ProGPU's fastest GPU submission paths while maintaining 100% visual
//! parity on Skia:
//! - **World-space retained `StreamGeometry` stroke batches**: groups static unclipped CAD
//!   contours by `(argb, width)` in origin-centered local world coordinates and renders under a
//!   single `push_transform(world_to_screen)` matrix, hitting ProGPU's internal
//!   `PathData::cached_stroke_polylines` cache with zero per-frame vertex projection on pan.
//! - **ProGPU 4092px path-atlas safety**: static filled regions that fit within
//!   `PROGPU_MAX_PATH_RASTER_EXTENT` (3600px) draw directly from cached world-space
//!   `StreamGeometry`; deeply zoomed oversized regions are Sutherland-Hodgman clipped to the
//!   viewport so ProGPU never skips them.
//! - **Analytic batching**: grid lines collapse from up to 800 `draw_line` calls into 2
//!   `StreamGeometry` stroke batches; dot markers and graph nodes emit consecutively so ProGPU
//!   coalesces up to 4096 analytic shapes per draw call.
//! - **Zero per-frame churn**: pools `IBrush`, `IPen`, and shaped `FormattedText` instances.

use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{
    Color, DrawingContext, FillRule, FlowDirection, FormattedText, Geometry, IBrush,
    IImmutableBrush, IPen, PenLineCap, PenLineJoin, StreamGeometry,
};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::utilities::locale;
use ferroui_base::{Matrix, Point, Rect, Ref};
use ferroui_cad_controls::theme;
use netdxf_shadow::{Bounds2, Vec3};
use netdxf_shadow_rendering::{RenderContour, RenderItem, RenderScene, Viewport};
use netdxf_shadow_rendering_progpu::{clip_polygon_to_rect, PROGPU_MAX_PATH_RASTER_EXTENT};
use netdxf_shadow_studio_ui::{ViewportFrameData, ViewportRenderStats};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Instant;

const MAX_BRUSH_CACHE: usize = 512;
const MAX_PEN_CACHE: usize = 1024;
const MAX_TEXT_CACHE: usize = 2048;

type ScreenSegment = ((f64, f64), (f64, f64));
type StrokeFigure = (Vec<Point>, bool);
type StrokeBucketMap = BTreeMap<(u32, u32), Vec<StrokeFigure>>;
type WorldStrokeBucketMap = BTreeMap<(u32, u32), (Vec<StrokeFigure>, Bounds2)>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct StaticSceneKey {
    document_id: String,
    revision: i64,
    layout: String,
    show_lwt: bool,
    item_count: usize,
}

struct StaticStrokeBatch {
    argb: u32,
    screen_width: f64,
    geometry: Ref<StreamGeometry>,
    bounds: Bounds2,
}

struct StaticFillEntry {
    item_index: usize,
    region_index: usize,
    argb: u32,
    world_bounds: Bounds2,
    geometry: Ref<StreamGeometry>,
}

struct StaticDot {
    world_pos: Vec3,
    argb: u32,
    radius: f64,
}

struct StaticSceneCache {
    key: StaticSceneKey,
    origin: Vec3,
    stroke_batches: Vec<StaticStrokeBatch>,
    fill_entries: Vec<StaticFillEntry>,
    dots: Vec<StaticDot>,
    dashed_items: Vec<usize>,
    clipped_items: Vec<usize>,
    text_items: Vec<usize>,
    entity_index: HashMap<netdxf_shadow::ObjectId, Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextCacheKey {
    text: String,
    size_tenths: u32,
    argb: u32,
}

/// Persistent per-viewport renderer state holding cached GPU-ready geometries, brushes, pens,
/// shaped text runs, and live frame telemetry.
pub struct ViewportRendererState {
    brushes: HashMap<u32, Rc<dyn IBrush>>,
    imm_brushes: HashMap<u32, Rc<dyn IImmutableBrush>>,
    pens: HashMap<(u32, u64), Rc<dyn IPen>>,
    text_cache: HashMap<TextCacheKey, FormattedText>,
    static_cache: Option<StaticSceneCache>,
    stats: ViewportRenderStats,
}

impl Default for ViewportRendererState {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewportRendererState {
    pub fn new() -> Self {
        Self {
            brushes: HashMap::new(),
            imm_brushes: HashMap::new(),
            pens: HashMap::new(),
            text_cache: HashMap::new(),
            static_cache: None,
            stats: ViewportRenderStats::default(),
        }
    }

    pub fn stats(&self) -> ViewportRenderStats {
        self.stats
    }

    pub fn clear_caches(&mut self) {
        self.static_cache = None;
        self.text_cache.clear();
        self.pens.clear();
        self.brushes.clear();
        self.imm_brushes.clear();
    }

    pub fn brush(&mut self, argb: u32) -> Rc<dyn IBrush> {
        if let Some(b) = self.brushes.get(&argb) {
            return Rc::clone(b);
        }
        if self.brushes.len() >= MAX_BRUSH_CACHE {
            self.brushes.clear();
        }
        let b: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(argb_to_color(argb)));
        self.brushes.insert(argb, Rc::clone(&b));
        b
    }

    fn imm_brush(&mut self, argb: u32) -> Rc<dyn IImmutableBrush> {
        if let Some(b) = self.imm_brushes.get(&argb) {
            return Rc::clone(b);
        }
        if self.imm_brushes.len() >= MAX_BRUSH_CACHE {
            self.imm_brushes.clear();
        }
        let b: Rc<dyn IImmutableBrush> =
            Rc::new(ImmutableSolidColorBrush::new(argb_to_color(argb)));
        self.imm_brushes.insert(argb, Rc::clone(&b));
        b
    }

    pub fn pen(&mut self, argb: u32, thickness: f64) -> Rc<dyn IPen> {
        let clamped = if thickness.is_finite() {
            thickness.max(1e-6)
        } else {
            1.0
        };
        // Quantize to 4 significant decimal bits of mantissa to maximize pen reuse across zoom.
        let key_bits = (clamped * 10_000.0).round().max(1.0) as u64;
        if let Some(p) = self.pens.get(&(argb, key_bits)) {
            return Rc::clone(p);
        }
        if self.pens.len() >= MAX_PEN_CACHE {
            self.pens.clear();
        }
        let brush = self.imm_brush(argb);
        let p: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(brush),
            clamped,
            None,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        self.pens.insert((argb, key_bits), Rc::clone(&p));
        p
    }

    fn draw_cached_cad_text(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
    ) {
        let size_tenths = (size * 10.0).round().clamp(15.0, 2560.0) as u32;
        let key = TextCacheKey {
            text: text.to_string(),
            size_tenths,
            argb,
        };
        if !self.text_cache.contains_key(&key) {
            if self.text_cache.len() >= MAX_TEXT_CACHE {
                self.text_cache.clear();
            }
            let brush = self.brush(argb);
            let ft = FormattedText::new(
                text,
                locale!("en-US"),
                FlowDirection::LeftToRight,
                theme::ui_typeface(),
                f64::from(size_tenths) * 0.1,
                Some(brush),
            );
            self.text_cache.insert(key.clone(), ft);
        }
        if let Some(ft) = self.text_cache.get(&key) {
            context.draw_text(ft, Point::new(x, y));
        }
    }

    /// Draws the engineering grid and world axes in 2 batched `StreamGeometry` calls instead of
    /// up to 800 separate `draw_line` calls.
    pub fn draw_grid_batched(
        &mut self,
        context: &mut DrawingContext,
        frame: &ViewportFrameData,
        w: f64,
        h: f64,
    ) {
        let vp = frame.viewport;
        if !vp.zoom.is_finite() || vp.zoom <= 0.0 || !w.is_finite() || !h.is_finite() {
            return;
        }
        let base_step = if frame.aids.grid_spacing.is_finite() {
            frame.aids.grid_spacing.max(1.0)
        } else {
            10.0
        };
        let mut step = base_step;
        for _ in 0..32 {
            if step * vp.zoom >= 18.0 || !step.is_finite() {
                break;
            }
            step *= 5.0;
        }
        for _ in 0..32 {
            if step * vp.zoom <= 140.0 || step <= 0.05 || !step.is_finite() {
                break;
            }
            step /= 5.0;
        }
        if !step.is_finite() || step <= 0.0 {
            return;
        }

        let tl = vp.screen_to_world(Vec3::xy(0.0, 0.0));
        let br = vp.screen_to_world(Vec3::xy(w, h));
        let min_x = tl.x.min(br.x);
        let max_x = tl.x.max(br.x);
        let min_y = tl.y.min(br.y);
        let max_y = tl.y.max(br.y);
        if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
            return;
        }

        let minor_geom = StreamGeometry::new();
        let major_geom = StreamGeometry::new();
        let mut has_minor = false;
        let mut has_major = false;

        {
            let mut minor_ctx = minor_geom.open();
            let mut major_ctx = major_geom.open();

            let fx0 = (min_x / step).floor();
            let fx1 = (max_x / step).ceil();
            if fx0.is_finite() && fx1.is_finite() && (fx1 - fx0) >= 0.0 && (fx1 - fx0) < 400.0 {
                let ix0 = fx0 as i64;
                let ix1 = fx1 as i64;
                if ix0 <= ix1 && ix1.saturating_sub(ix0) < 400 {
                    for ix in ix0..=ix1 {
                        let wx = (ix as f64) * step;
                        let sx = vp.world_to_screen(Vec3::xy(wx, 0.0)).x;
                        if ix % 5 == 0 {
                            major_ctx.begin_figure(Point::new(sx, 0.0), false);
                            major_ctx.line_to(Point::new(sx, h), true);
                            major_ctx.end_figure(false);
                            has_major = true;
                        } else {
                            minor_ctx.begin_figure(Point::new(sx, 0.0), false);
                            minor_ctx.line_to(Point::new(sx, h), true);
                            minor_ctx.end_figure(false);
                            has_minor = true;
                        }
                    }
                }
            }

            let fy0 = (min_y / step).floor();
            let fy1 = (max_y / step).ceil();
            if fy0.is_finite() && fy1.is_finite() && (fy1 - fy0) >= 0.0 && (fy1 - fy0) < 400.0 {
                let iy0 = fy0 as i64;
                let iy1 = fy1 as i64;
                if iy0 <= iy1 && iy1.saturating_sub(iy0) < 400 {
                    for iy in iy0..=iy1 {
                        let wy = (iy as f64) * step;
                        let sy = vp.world_to_screen(Vec3::xy(0.0, wy)).y;
                        if iy % 5 == 0 {
                            major_ctx.begin_figure(Point::new(0.0, sy), false);
                            major_ctx.line_to(Point::new(w, sy), true);
                            major_ctx.end_figure(false);
                            has_major = true;
                        } else {
                            minor_ctx.begin_figure(Point::new(0.0, sy), false);
                            minor_ctx.line_to(Point::new(w, sy), true);
                            minor_ctx.end_figure(false);
                            has_minor = true;
                        }
                    }
                }
            }
        }

        if has_minor {
            let minor_pen = self.pen(0xFF29_313B, 1.0);
            let base: &Ref<Geometry> = minor_geom.upcast_ref();
            context.draw_geometry(None, Some(&minor_pen), base);
        }
        if has_major {
            let major_pen = self.pen(0xFF33_3E49, 1.0);
            let base: &Ref<Geometry> = major_geom.upcast_ref();
            context.draw_geometry(None, Some(&major_pen), base);
        }

        // World origin X (`#72404B`) and Y (`#386356`) axes
        let origin = vp.world_to_screen(Vec3::ZERO);
        if origin.y >= 0.0 && origin.y <= h {
            let x_axis = self.pen(0xFF72_404B, 1.25);
            context.draw_line(&x_axis, Point::new(0.0, origin.y), Point::new(w, origin.y));
        }
        if origin.x >= 0.0 && origin.x <= w {
            let y_axis = self.pen(0xFF38_6356, 1.25);
            context.draw_line(&y_axis, Point::new(origin.x, 0.0), Point::new(origin.x, h));
        }
    }

    /// Renders the topology graph overlay using 1 batched `StreamGeometry` for edges followed by
    /// consecutive analytic ellipses for nodes (coalesced into 1 ProGPU draw call).
    pub fn draw_graph_overlay_batched(
        &mut self,
        context: &mut DrawingContext,
        edges: &[ScreenSegment],
    ) {
        if edges.is_empty() {
            return;
        }
        let geom = StreamGeometry::new();
        {
            let mut gctx = geom.open();
            for &((x0, y0), (x1, y1)) in edges {
                gctx.begin_figure(Point::new(x0, y0), false);
                gctx.line_to(Point::new(x1, y1), true);
                gctx.end_figure(false);
            }
        }
        let edge_pen = self.pen(0xBB38_BDF8, 1.25);
        let base: &Ref<Geometry> = geom.upcast_ref();
        context.draw_geometry(None, Some(&edge_pen), base);

        let node_brush = self.brush(0xFF0E_A5E9);
        for &((x0, y0), (x1, y1)) in edges {
            context.draw_ellipse(
                Some(&node_brush),
                None,
                Rect::new(x0 - 3.0, y0 - 3.0, 6.0, 6.0),
            );
            context.draw_ellipse(
                Some(&node_brush),
                None,
                Rect::new(x1 - 3.0, y1 - 3.0, 6.0, 6.0),
            );
        }
    }

    /// Renders OTRACK acquisition ticks in a single `StreamGeometry` stroke batch.
    pub fn draw_otrack_markers_batched(
        &mut self,
        context: &mut DrawingContext,
        markers: &[(f64, f64)],
    ) {
        if markers.is_empty() {
            return;
        }
        let geom = StreamGeometry::new();
        {
            let mut gctx = geom.open();
            for &(mx, my) in markers {
                gctx.begin_figure(Point::new(mx - 4.0, my), false);
                gctx.line_to(Point::new(mx + 4.0, my), true);
                gctx.end_figure(false);
                gctx.begin_figure(Point::new(mx, my - 4.0), false);
                gctx.line_to(Point::new(mx, my + 4.0), true);
                gctx.end_figure(false);
            }
        }
        let tick_pen = self.pen(0xFFA8_EF68, 1.4);
        let base: &Ref<Geometry> = geom.upcast_ref();
        context.draw_geometry(None, Some(&tick_pen), base);
    }

    /// Renders the full CAD scene using retained origin-centered world-space GPU stroke/fill
    /// batches, ProGPU 4092px oversized-fill viewport clipping, batched overlays, analytic dot
    /// coalescing, and cached shaped text runs.
    pub fn draw_vector_scene_fast(
        &mut self,
        context: &mut DrawingContext,
        frame: &ViewportFrameData,
        w: f64,
        h: f64,
    ) {
        let start = Instant::now();
        let vp = frame.viewport;
        let show_lwt = frame.aids.lineweight_display;
        let scene = &frame.scene;

        let desired_key = StaticSceneKey {
            document_id: scene.document_id.clone(),
            revision: scene.revision,
            layout: scene.layout.clone(),
            show_lwt,
            item_count: scene.items.len(),
        };

        let cache_hit = self
            .static_cache
            .as_ref()
            .is_some_and(|c| c.key == desired_key);
        if cache_hit {
            self.stats.cache_hits = self.stats.cache_hits.saturating_add(1);
        } else {
            self.static_cache = Some(build_static_scene_cache(desired_key, scene, show_lwt));
            self.stats.cache_rebuilds = self.stats.cache_rebuilds.saturating_add(1);
        }

        // Take static cache temporarily out of `self` so we can borrow `self.pen/brush/text_cache`
        // mutably without cloning any `StreamGeometry` or `Vec`.
        let cache = self
            .static_cache
            .take()
            .expect("static_cache initialized immediately above");

        let mut stroke_batches_drawn = 0usize;
        let mut fill_batches_drawn = 0usize;
        let mut dot_instances_drawn = 0usize;
        let mut text_runs_drawn = 0usize;
        let mut oversized_fills_clipped = 0usize;

        let visible_world = visible_world_bounds(vp, w, h);

        // 1. Retained World-Space Pass (single Matrix transform — ZERO per-frame vertex projection!)
        if vp.zoom.is_finite() && vp.zoom > 1e-9 {
            let world_matrix = world_local_to_screen_matrix(vp, cache.origin);
            let pushed_world = context.push_transform(world_matrix);

            // 1a. Cached filled regions (oversized regions > 3600px collected for viewport-clipped pass)
            let mut oversized_fills: Vec<(usize, usize, u32)> = Vec::new();
            for entry in &cache.fill_entries {
                if !bounds_intersects(entry.world_bounds, visible_world) {
                    continue;
                }
                let sw = entry.world_bounds.width() * vp.zoom;
                let sh = entry.world_bounds.height() * vp.zoom;
                if sw > PROGPU_MAX_PATH_RASTER_EXTENT || sh > PROGPU_MAX_PATH_RASTER_EXTENT {
                    oversized_fills.push((entry.item_index, entry.region_index, entry.argb));
                    continue;
                }
                let brush = self.brush(entry.argb);
                let base: &Ref<Geometry> = entry.geometry.upcast_ref();
                context.draw_geometry(Some(&brush), None, base);
                fill_batches_drawn += 1;
            }

            // 1b. Cached static stroke batches (constant screen-space lineweight via `width / zoom`)
            for batch in &cache.stroke_batches {
                if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                    continue;
                }
                let world_thickness = batch.screen_width / vp.zoom;
                let pen = self.pen(batch.argb, world_thickness);
                let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                stroke_batches_drawn += 1;
            }

            context.pop(pushed_world);

            // 1c. Oversized fills clipped cleanly in screen space (prevents ProGPU 4092px atlas drop)
            for (item_idx, region_idx, fill_argb) in oversized_fills {
                if let Some(item) = scene.items.get(item_idx)
                    && let Some(region) = item.regions.get(region_idx)
                    && draw_clipped_screen_region(
                        self,
                        context,
                        region,
                        fill_argb,
                        vp,
                        (-4.0, -4.0, w + 4.0, h + 4.0),
                    )
                {
                    fill_batches_drawn += 1;
                    oversized_fills_clipped += 1;
                }
            }
        }

        // 2. Dashed items (batched by (argb, width) in screen space — single StreamGeometry::open per bucket)
        let mut screen_stroke_buckets: StrokeBucketMap = BTreeMap::new();
        let mut screen_dots: Vec<(f64, f64, f64, u32)> = Vec::new();

        for &idx in &cache.dashed_items {
            let item = &scene.items[idx];
            if !item_in_viewport(item, vp, w, h) {
                continue;
            }
            let argb = ensure_dark_bg_contrast(item.paint.argb);
            let width = item_base_stroke_width(item, show_lwt);
            let w_key = (width * 10.0).round().max(10.0) as u32;
            let dot_r = (width * 0.75).max(1.0);
            for c in item.contours.iter().chain(item.strokes.iter()) {
                if let Some(ref pat) = item.paint.pattern
                    && !pat.dashes.is_empty()
                {
                    let period_px: f64 = pat.dashes.iter().map(|d| d.abs() * vp.zoom).sum();
                    if period_px >= 2.5 {
                        for styled in pat.apply(c) {
                            append_screen_contour(
                                &styled,
                                vp,
                                argb,
                                w_key,
                                dot_r,
                                &mut screen_stroke_buckets,
                                &mut screen_dots,
                            );
                        }
                        continue;
                    }
                }
                append_screen_contour(
                    c,
                    vp,
                    argb,
                    w_key,
                    dot_r,
                    &mut screen_stroke_buckets,
                    &mut screen_dots,
                );
            }
        }

        for ((argb, w_key), figures) in screen_stroke_buckets {
            if let Some(geom) = build_stroke_geometry(&figures) {
                let pen = self.pen(argb, f64::from(w_key) * 0.1);
                let base: &Ref<Geometry> = geom.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                stroke_batches_drawn += 1;
            }
        }

        // 3. Paper-space clipped items (each clip pushed once per item)
        for &idx in &cache.clipped_items {
            let item = &scene.items[idx];
            if !item_in_viewport(item, vp, w, h) {
                continue;
            }
            let (clip_rect_tuple, clip_token) = match item
                .clips
                .first()
                .or(item.clip.as_ref())
                .filter(|c| !c.bounds.is_empty())
            {
                Some(c) => {
                    let c0 = vp.world_to_screen(Vec3::xy(c.bounds.min_x, c.bounds.min_y));
                    let c1 = vp.world_to_screen(Vec3::xy(c.bounds.max_x, c.bounds.max_y));
                    let cx0 = c0.x.min(c1.x);
                    let cy0 = c0.y.min(c1.y);
                    let cw = (c0.x - c1.x).abs().max(1.0);
                    let ch = (c0.y - c1.y).abs().max(1.0);
                    (
                        (cx0, cy0, cx0 + cw, cy0 + ch),
                        Some(context.push_clip(Rect::new(cx0, cy0, cw, ch))),
                    )
                }
                None => ((-4.0, -4.0, w + 4.0, h + 4.0), None),
            };
            let argb = item_effective_argb(item, frame);
            let width = item_effective_stroke_width(item, frame, show_lwt);
            let dot_r = (width * 0.75).max(1.0);

            for region in &item.regions {
                let fill_argb = ensure_dark_bg_contrast(region.argb.unwrap_or(argb));
                if draw_clipped_screen_region(self, context, region, fill_argb, vp, clip_rect_tuple)
                {
                    fill_batches_drawn += 1;
                }
            }
            let mut local_buckets: StrokeBucketMap = BTreeMap::new();
            let mut local_dots: Vec<(f64, f64, f64, u32)> = Vec::new();
            let w_key = (width * 10.0).round().max(10.0) as u32;
            for c in item.contours.iter().chain(item.strokes.iter()) {
                if let Some(ref pat) = item.paint.pattern
                    && !pat.dashes.is_empty()
                    && pat.dashes.iter().map(|d| d.abs() * vp.zoom).sum::<f64>() >= 2.5
                {
                    for styled in pat.apply(c) {
                        append_screen_contour(
                            &styled,
                            vp,
                            argb,
                            w_key,
                            dot_r,
                            &mut local_buckets,
                            &mut local_dots,
                        );
                    }
                } else {
                    append_screen_contour(
                        c,
                        vp,
                        argb,
                        w_key,
                        dot_r,
                        &mut local_buckets,
                        &mut local_dots,
                    );
                }
            }
            for grp in &item.stroke_groups {
                let g_argb = if frame.selection.contains(&item.entity) {
                    0xFF38_BDF8
                } else {
                    ensure_dark_bg_contrast(grp.argb.unwrap_or(item.paint.argb))
                };
                for c in &grp.contours {
                    append_screen_contour(
                        c,
                        vp,
                        g_argb,
                        w_key,
                        dot_r,
                        &mut local_buckets,
                        &mut local_dots,
                    );
                }
            }
            for ((b_argb, b_wk), figures) in local_buckets {
                if let Some(geom) = build_stroke_geometry(&figures) {
                    let pen = self.pen(b_argb, f64::from(b_wk) * 0.1);
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
            }
            for (dx, dy, dr, d_argb) in local_dots {
                let brush = self.brush(d_argb);
                context.draw_ellipse(
                    Some(&brush),
                    None,
                    Rect::new(dx - dr, dy - dr, dr * 2.0, dr * 2.0),
                );
                dot_instances_drawn += 1;
            }
            text_runs_drawn += draw_item_text(self, context, item, frame, vp, argb);
            if let Some(tok) = clip_token {
                context.pop(tok);
            }
        }

        // 4. Selection / Hover / Diff Highlight Overlay Pass (keeps StaticSceneCache 100% warm!)
        let has_highlights = !frame.selection.is_empty()
            || frame.hover_highlight_id.is_some()
            || !frame.diff_added.is_empty()
            || !frame.diff_changed.is_empty()
            || !frame.diff_removed.is_empty();
        if has_highlights {
            let mut hi_buckets: StrokeBucketMap = BTreeMap::new();
            let mut visited: Vec<usize> = Vec::new();
            for id in frame
                .selection
                .iter()
                .chain(frame.hover_highlight_id.iter())
                .chain(frame.diff_added.iter())
                .chain(frame.diff_changed.iter())
                .chain(frame.diff_removed.iter())
            {
                if let Some(indices) = cache.entity_index.get(id) {
                    for &idx in indices {
                        if !visited.contains(&idx) {
                            visited.push(idx);
                        }
                    }
                }
            }
            for idx in visited {
                let item = &scene.items[idx];
                if has_item_clip(item) || !item_in_viewport(item, vp, w, h) {
                    continue;
                }
                let argb = item_effective_argb(item, frame);
                let width = item_effective_stroke_width(item, frame, show_lwt);
                let w_key = (width * 10.0).round().max(10.0) as u32;
                let dot_r = (width * 0.75).max(1.0);
                for c in item
                    .contours
                    .iter()
                    .chain(item.strokes.iter())
                    .chain(item.stroke_groups.iter().flat_map(|g| g.contours.iter()))
                {
                    append_screen_contour(
                        c,
                        vp,
                        argb,
                        w_key,
                        dot_r,
                        &mut hi_buckets,
                        &mut screen_dots,
                    );
                }
            }
            for ((argb, w_key), figures) in hi_buckets {
                if let Some(geom) = build_stroke_geometry(&figures) {
                    let pen = self.pen(argb, f64::from(w_key) * 0.1);
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
            }
        }

        // 5. Analytic Dot Pass (consecutive `draw_ellipse` calls coalesce into 1 ProGPU batch)
        for dot in &cache.dots {
            let s = vp.world_to_screen(dot.world_pos);
            if s.x < -8.0 || s.x > w + 8.0 || s.y < -8.0 || s.y > h + 8.0 {
                continue;
            }
            let brush = self.brush(dot.argb);
            context.draw_ellipse(
                Some(&brush),
                None,
                Rect::new(
                    s.x - dot.radius,
                    s.y - dot.radius,
                    dot.radius * 2.0,
                    dot.radius * 2.0,
                ),
            );
            dot_instances_drawn += 1;
        }
        for (dx, dy, dr, d_argb) in screen_dots {
            let brush = self.brush(d_argb);
            context.draw_ellipse(
                Some(&brush),
                None,
                Rect::new(dx - dr, dy - dr, dr * 2.0, dr * 2.0),
            );
            dot_instances_drawn += 1;
        }

        // 6. Unclipped CAD Text Pass (reuses cached FormattedText runs)
        for &idx in &cache.text_items {
            let item = &scene.items[idx];
            if !item_in_viewport(item, vp, w, h) {
                continue;
            }
            let argb = item_effective_argb(item, frame);
            text_runs_drawn += draw_item_text(self, context, item, frame, vp, argb);
        }

        // Restore static cache and record live render telemetry
        self.static_cache = Some(cache);

        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let total = scene.items.len();
        let visible = scene
            .items
            .iter()
            .filter(|i| item_in_viewport(i, vp, w, h))
            .count();
        self.stats.last_frame_ms = elapsed_ms;
        self.stats.total_frames = self.stats.total_frames.saturating_add(1);
        self.stats.avg_frame_ms = if self.stats.total_frames == 1 {
            elapsed_ms
        } else {
            self.stats.avg_frame_ms * 0.9 + elapsed_ms * 0.1
        };
        self.stats.scene_items = total;
        self.stats.visible_items = visible;
        self.stats.culled_items = total.saturating_sub(visible);
        self.stats.stroke_batches = stroke_batches_drawn;
        self.stats.fill_batches = fill_batches_drawn;
        self.stats.dot_instances = dot_instances_drawn;
        self.stats.text_runs = text_runs_drawn;
        self.stats.oversized_fills_clipped = oversized_fills_clipped;
    }
}

fn build_static_scene_cache(
    key: StaticSceneKey,
    scene: &RenderScene,
    show_lwt: bool,
) -> StaticSceneCache {
    let origin = if scene.bounds.is_empty() {
        Vec3::ZERO
    } else {
        scene.bounds.center()
    };

    let mut stroke_builders: WorldStrokeBucketMap = BTreeMap::new();
    let mut fill_entries: Vec<StaticFillEntry> = Vec::new();
    let mut dots: Vec<StaticDot> = Vec::new();
    let mut dashed_items: Vec<usize> = Vec::new();
    let mut clipped_items: Vec<usize> = Vec::new();
    let mut text_items: Vec<usize> = Vec::new();
    let mut entity_index: HashMap<netdxf_shadow::ObjectId, Vec<usize>> = HashMap::new();

    for (idx, item) in scene.items.iter().enumerate() {
        entity_index.entry(item.entity.clone()).or_default().push(idx);

        if has_item_clip(item) {
            clipped_items.push(idx);
            continue;
        }

        let base_argb = ensure_dark_bg_contrast(item.paint.argb);
        let base_width = item_base_stroke_width(item, show_lwt);
        let width_key = (base_width * 10.0).round().max(10.0) as u32;
        let dot_r = (base_width * 0.75).max(1.0);

        // Filled regions -> origin-centered local-world StreamGeometry
        for (r_idx, region) in item.regions.iter().enumerate() {
            if region.contours.is_empty() {
                continue;
            }
            let fill_argb = ensure_dark_bg_contrast(region.argb.unwrap_or(base_argb));
            let geom = StreamGeometry::new();
            let mut has_fig = false;
            let mut r_bounds = Bounds2::EMPTY;
            {
                let mut gctx = geom.open();
                gctx.set_fill_rule(match region.fill_rule {
                    netdxf_shadow_geometry::CadFillRule::NonZero => FillRule::NonZero,
                    netdxf_shadow_geometry::CadFillRule::EvenOdd => FillRule::EvenOdd,
                });
                for c in &region.contours {
                    if c.points.len() < 3 {
                        continue;
                    }
                    let p0 = c.points[0];
                    r_bounds = r_bounds.include(p0);
                    gctx.begin_figure(Point::new(p0.x - origin.x, p0.y - origin.y), true);
                    for &pt in &c.points[1..] {
                        r_bounds = r_bounds.include(pt);
                        gctx.line_to(Point::new(pt.x - origin.x, pt.y - origin.y), true);
                    }
                    gctx.end_figure(true);
                    has_fig = true;
                }
            }
            if has_fig {
                fill_entries.push(StaticFillEntry {
                    item_index: idx,
                    region_index: r_idx,
                    argb: fill_argb,
                    world_bounds: r_bounds,
                    geometry: geom,
                });
            }
        }

        let is_dashed = item
            .paint
            .pattern
            .as_ref()
            .is_some_and(|p| !p.dashes.is_empty());
        if is_dashed {
            dashed_items.push(idx);
        } else {
            for c in item.contours.iter().chain(item.strokes.iter()) {
                append_world_contour(
                    c,
                    origin,
                    base_argb,
                    width_key,
                    dot_r,
                    &mut stroke_builders,
                    &mut dots,
                );
            }
        }

        for grp in &item.stroke_groups {
            let g_argb = ensure_dark_bg_contrast(grp.argb.unwrap_or(item.paint.argb));
            for c in &grp.contours {
                append_world_contour(
                    c,
                    origin,
                    g_argb,
                    width_key,
                    dot_r,
                    &mut stroke_builders,
                    &mut dots,
                );
            }
        }

        if (item.cad_text.is_some() && item.text_layout.is_some())
            || item.text.as_ref().is_some_and(|t| !t.trim().is_empty())
        {
            text_items.push(idx);
        }
    }

    let stroke_batches = stroke_builders
        .into_iter()
        .filter_map(|((argb, w_key), (figures, bounds))| {
            let geometry = build_stroke_geometry(&figures)?;
            Some(StaticStrokeBatch {
                argb,
                screen_width: f64::from(w_key) * 0.1,
                geometry,
                bounds,
            })
        })
        .collect();

    StaticSceneCache {
        key,
        origin,
        stroke_batches,
        fill_entries,
        dots,
        dashed_items,
        clipped_items,
        text_items,
        entity_index,
    }
}

fn build_stroke_geometry(figures: &[(Vec<Point>, bool)]) -> Option<Ref<StreamGeometry>> {
    if figures.is_empty() {
        return None;
    }
    let geom = StreamGeometry::new();
    let mut has_any = false;
    {
        let mut gctx = geom.open();
        for (pts, closed) in figures {
            if pts.len() < 2 {
                continue;
            }
            gctx.begin_figure(pts[0], false);
            for &pt in &pts[1..] {
                gctx.line_to(pt, true);
            }
            gctx.end_figure(*closed);
            has_any = true;
        }
    }
    if has_any { Some(geom) } else { None }
}

fn append_world_contour(
    c: &RenderContour,
    origin: Vec3,
    argb: u32,
    width_key: u32,
    dot_r: f64,
    builders: &mut WorldStrokeBucketMap,
    dots: &mut Vec<StaticDot>,
) {
    if c.points.is_empty() {
        return;
    }
    if c.points.len() == 1
        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
    {
        dots.push(StaticDot {
            world_pos: c.points[0],
            argb,
            radius: dot_r,
        });
        return;
    }
    let (figures, bounds) = builders
        .entry((argb, width_key))
        .or_insert_with(|| (Vec::new(), Bounds2::EMPTY));
    let mut pts = Vec::with_capacity(c.points.len());
    for &p in &c.points {
        *bounds = bounds.include(p);
        pts.push(Point::new(p.x - origin.x, p.y - origin.y));
    }
    if pts.len() >= 2 {
        figures.push((pts, c.closed));
    }
}

fn append_screen_contour(
    c: &RenderContour,
    vp: Viewport,
    argb: u32,
    width_key: u32,
    dot_r: f64,
    buckets: &mut StrokeBucketMap,
    dots: &mut Vec<(f64, f64, f64, u32)>,
) {
    if c.points.is_empty() {
        return;
    }
    if c.points.len() == 1
        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
    {
        let s = vp.world_to_screen(c.points[0]);
        if s.x.is_finite() && s.y.is_finite() {
            dots.push((s.x, s.y, dot_r, argb));
        }
        return;
    }
    let mut pts = Vec::with_capacity(c.points.len());
    for &p in &c.points {
        let s = vp.world_to_screen(p);
        if s.x.is_finite() && s.y.is_finite() {
            pts.push(Point::new(s.x, s.y));
        }
    }
    if pts.len() >= 2 {
        buckets
            .entry((argb, width_key))
            .or_default()
            .push((pts, c.closed));
    }
}

fn draw_clipped_screen_region(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    region: &netdxf_shadow_rendering::RenderRegion,
    fill_argb: u32,
    vp: Viewport,
    clip_bounds: (f64, f64, f64, f64),
) -> bool {
    if region.contours.is_empty() {
        return false;
    }
    let (cx0, cy0, cx1, cy1) = clip_bounds;
    let mut projected: Vec<Vec<(f64, f64)>> = Vec::with_capacity(region.contours.len());
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for c in &region.contours {
        if c.points.len() < 3 {
            continue;
        }
        let mut pts = Vec::with_capacity(c.points.len());
        for &pt in &c.points {
            let s = vp.world_to_screen(pt);
            if s.x.is_finite() && s.y.is_finite() {
                min_x = min_x.min(s.x);
                min_y = min_y.min(s.y);
                max_x = max_x.max(s.x);
                max_y = max_y.max(s.y);
                pts.push((s.x, s.y));
            }
        }
        if pts.len() >= 3 {
            projected.push(pts);
        }
    }
    if projected.is_empty() {
        return false;
    }

    let needs_clip = (max_x - min_x) > PROGPU_MAX_PATH_RASTER_EXTENT
        || (max_y - min_y) > PROGPU_MAX_PATH_RASTER_EXTENT;
    let geom = StreamGeometry::new();
    let mut has_fig = false;
    {
        let mut gctx = geom.open();
        gctx.set_fill_rule(match region.fill_rule {
            netdxf_shadow_geometry::CadFillRule::NonZero => FillRule::NonZero,
            netdxf_shadow_geometry::CadFillRule::EvenOdd => FillRule::EvenOdd,
        });
        for poly in projected {
            let final_pts = if needs_clip {
                clip_polygon_to_rect(&poly, cx0, cy0, cx1, cy1)
            } else {
                poly
            };
            if final_pts.len() < 3 {
                continue;
            }
            gctx.begin_figure(Point::new(final_pts[0].0, final_pts[0].1), true);
            for &(x, y) in &final_pts[1..] {
                gctx.line_to(Point::new(x, y), true);
            }
            gctx.end_figure(true);
            has_fig = true;
        }
    }
    if has_fig {
        let brush = state.brush(fill_argb);
        let base: &Ref<Geometry> = geom.upcast_ref();
        context.draw_geometry(Some(&brush), None, base);
        true
    } else {
        false
    }
}

fn draw_item_text(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    item: &RenderItem,
    frame: &ViewportFrameData,
    vp: Viewport,
    stroke_argb: u32,
) -> usize {
    let is_selected = frame.selection.contains(&item.entity);
    let is_hover = frame.hover_highlight_id.as_ref() == Some(&item.entity);
    let mut runs_drawn = 0usize;

    if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
        let y_scale = ct.y_axis.length().max(1e-6);
        let angle_rad = (-ct.x_axis.y).atan2(ct.x_axis.x);
        let has_rot = angle_rad.abs() > 1e-3;
        for run in &layout.runs {
            if run.text.is_empty() {
                continue;
            }
            let font_px = run.style.height * y_scale * vp.zoom;
            if !font_px.is_finite() || font_px < 1.4 {
                continue;
            }
            let draw_px = font_px.clamp(1.5, 256.0);
            let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
            let s = vp.world_to_screen(world_base);
            let run_argb = if is_selected || is_hover {
                stroke_argb
            } else {
                ensure_dark_bg_contrast(run.style.argb.unwrap_or(item.paint.argb))
            };
            if has_rot {
                let pushed = context.push_transform(Matrix::create_rotation_at(
                    angle_rad,
                    Point::new(s.x, s.y),
                ));
                state.draw_cached_cad_text(
                    context,
                    &run.text,
                    s.x,
                    s.y - draw_px * 0.92,
                    draw_px,
                    run_argb,
                );
                context.pop(pushed);
            } else {
                state.draw_cached_cad_text(
                    context,
                    &run.text,
                    s.x,
                    s.y - draw_px * 0.92,
                    draw_px,
                    run_argb,
                );
            }
            runs_drawn += 1;
        }
        for rule in &layout.rules {
            let p0 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
            let p1 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
            if (p1.x - p0.x).hypot(p1.y - p0.y) < 1.5 {
                continue;
            }
            let r_argb = if is_selected || is_hover {
                stroke_argb
            } else {
                ensure_dark_bg_contrast(rule.color.unwrap_or(item.paint.argb))
            };
            let rw = rule.thickness * y_scale * vp.zoom;
            let r_pen = state.pen(
                r_argb,
                if rw.is_finite() { rw.clamp(0.75, 3.0) } else { 1.0 },
            );
            context.draw_line(&r_pen, Point::new(p0.x, p0.y), Point::new(p1.x, p1.y));
        }
    } else if let Some(ref text) = item.text
        && !text.trim().is_empty()
    {
        let origin = if !item.bounds.is_empty() {
            Vec3::xy(item.bounds.min_x, item.bounds.max_y)
        } else {
            item.source_to_world.point(Vec3::ZERO)
        };
        let s = vp.world_to_screen(origin);
        let world_h = if !item.bounds.is_empty() && item.bounds.height() > 0.05 {
            item.bounds.height()
        } else {
            2.5
        };
        let font_px = world_h * vp.zoom;
        if font_px >= 1.4 {
            state.draw_cached_cad_text(
                context,
                text,
                s.x,
                s.y,
                font_px.clamp(1.5, 256.0),
                stroke_argb,
            );
            runs_drawn += 1;
        }
    }
    runs_drawn
}

#[inline]
fn world_local_to_screen_matrix(vp: Viewport, origin: Vec3) -> Matrix {
    let z = vp.zoom;
    let tx = (origin.x - vp.center.x) * z + vp.width * 0.5;
    let ty = vp.height * 0.5 - (origin.y - vp.center.y) * z;
    Matrix::new(z, 0.0, 0.0, -z, tx, ty)
}

#[inline]
fn visible_world_bounds(vp: Viewport, w: f64, h: f64) -> Bounds2 {
    let tl = vp.screen_to_world(Vec3::xy(-16.0, -16.0));
    let br = vp.screen_to_world(Vec3::xy(w + 16.0, h + 16.0));
    Bounds2::new(
        tl.x.min(br.x),
        tl.y.min(br.y),
        tl.x.max(br.x),
        tl.y.max(br.y),
    )
}

#[inline]
fn bounds_intersects(a: Bounds2, b: Bounds2) -> bool {
    if a.is_empty() || b.is_empty() {
        return true;
    }
    a.max_x >= b.min_x && a.min_x <= b.max_x && a.max_y >= b.min_y && a.min_y <= b.max_y
}

#[inline]
fn item_in_viewport(item: &RenderItem, vp: Viewport, w: f64, h: f64) -> bool {
    if item.bounds.is_empty() {
        return true;
    }
    let s0 = vp.world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.min_y));
    let s1 = vp.world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.max_y));
    let sx_min = s0.x.min(s1.x);
    let sx_max = s0.x.max(s1.x);
    let sy_min = s0.y.min(s1.y);
    let sy_max = s0.y.max(s1.y);
    !(sx_max < -16.0 || sx_min > w + 16.0 || sy_max < -16.0 || sy_min > h + 16.0)
}

#[inline]
fn has_item_clip(item: &RenderItem) -> bool {
    item.clips
        .first()
        .or(item.clip.as_ref())
        .is_some_and(|c| !c.bounds.is_empty())
}

#[inline]
fn item_base_stroke_width(item: &RenderItem, show_lwt: bool) -> f64 {
    if show_lwt {
        (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0)
    } else {
        1.0
    }
}

#[inline]
fn item_effective_argb(item: &RenderItem, frame: &ViewportFrameData) -> u32 {
    if frame.hover_highlight_id.as_ref() == Some(&item.entity) {
        0xFF22_D3EE
    } else if frame.diff_added.contains(&item.entity) {
        0xFF4A_DE80
    } else if frame.diff_changed.contains(&item.entity) {
        0xFFF5_9E0B
    } else if frame.diff_removed.contains(&item.entity) {
        0xFFEF_4444
    } else if frame.selection.contains(&item.entity) {
        0xFF38_BDF8
    } else {
        ensure_dark_bg_contrast(item.paint.argb)
    }
}

#[inline]
fn item_effective_stroke_width(item: &RenderItem, frame: &ViewportFrameData, show_lwt: bool) -> f64 {
    if frame.hover_highlight_id.as_ref() == Some(&item.entity)
        || frame.diff_added.contains(&item.entity)
        || frame.diff_changed.contains(&item.entity)
        || frame.diff_removed.contains(&item.entity)
    {
        2.6
    } else if frame.selection.contains(&item.entity) {
        2.4
    } else {
        item_base_stroke_width(item, show_lwt)
    }
}

#[inline]
pub fn ensure_dark_bg_contrast(argb: u32) -> u32 {
    let a = if (argb >> 24) == 0 {
        0xFF00_0000
    } else {
        argb & 0xFF00_0000
    };
    a | (argb & 0x00FF_FFFF)
}

#[inline]
pub fn argb_to_color(argb: u32) -> Color {
    Color::new(
        ((argb >> 24) & 0xFF) as u8,
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
    )
}
