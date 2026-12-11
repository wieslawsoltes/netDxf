//! High-throughput dual-backend (ProGPU + Skia) CAD viewport rendering engine.
//!
//! Designed around FerroUI ProGPU's fastest GPU submission paths while maintaining 100% visual
//! parity on Skia:
//! - **Spatially chunked world-space `StreamGeometry` stroke batches**: partitions static CAD
//!   contours into an adaptive spatial grid keyed by `(tile_x, tile_y, argb, width)` in
//!   origin-centered local world coordinates so zoomed-in views frustum-cull 90–98% of offscreen
//!   geometry while panning hits ProGPU's `PathData::cached_stroke_polylines` cache with zero
//!   per-frame vertex projection.
//! - **Spatial fill tiling + ProGPU analytic rectangle fast path**: axis-aligned 4-vertex solid
//!   fills route directly to `fill_rectangle` (up to 4,096 coalesced quads per GPU draw call,
//!   bypassing the 4092px path-atlas limit); polygonal solid fills coalesce per spatial tile into
//!   1 GPU `draw_paths` call whenever the tile fits within `PROGPU_MAX_PATH_RASTER_EXTENT`
//!   (3600px), falling back to per-region / Sutherland-Hodgman viewport clipping when deeply zoomed.
//! - **Pre-compiled world-space dashed batches**: `StrokePattern::apply` runs once on cache build
//!   into retained world-space dashed + solid-fallback `StreamGeometry` pairs (zero per-frame dash
//!   tessellation on pan/zoom).
//! - **Retained paper-space clipped viewport groups**: groups clipped items by shared clip chain
//!   (supporting both rectangular `push_clip` and polygonal `push_geometry_clip`) and draws their
//!   cached world-space batches inside a single clip push per viewport.
//! - **Full CAD appearance parity**: `item.filled`, `CadGradient` (`ImmutableLinearGradientBrush` /
//!   `ImmutableRadialGradientBrush`), alpha inheritance, 2×2 text affine (rotation/oblique/width
//!   factor/bold/italic), and folded static text rules.
//! - **Zero per-frame churn**: pools `IBrush`, `IPen`, dashed `IPen`, two-level `&str`-indexed
//!   `FormattedText` caches, cached grid `StreamGeometry` (`reopen()`), and reusable overlay
//!   `StreamGeometry` scratch buffers.

use ferroui_base::media::immutable::{
    ImmutableDashStyle, ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutablePen,
    ImmutableRadialGradientBrush, ImmutableSolidColorBrush, ImmutableTransform,
};
use ferroui_base::media::{
    Color, DrawingContext, FillRule, FlowDirection, FontStretch, FontStyle, FontWeight,
    FormattedText, Geometry, GradientSpreadMethod, IBrush, IImmutableBrush, IPen, PenLineCap,
    PenLineJoin, StreamGeometry, Typeface,
};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::utilities::locale;
use ferroui_base::{Matrix, Point, Rect, Ref, RelativePoint, RelativeScalar, RelativeUnit};
use ferroui_cad_controls::theme;
use netdxf_shadow::{Bounds2, Vec3};
use netdxf_shadow_geometry::{CadFillRule, CadGradient};
use netdxf_shadow_rendering::{
    GradientPlan, RenderClip, RenderContour, RenderItem, RenderRegion, RenderScene, Viewport,
};
use netdxf_shadow_rendering_progpu::{clip_polygon_to_rect, PROGPU_MAX_PATH_RASTER_EXTENT};
use netdxf_shadow_studio_ui::{ViewportFrameData, ViewportRenderStats};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Instant;

const MAX_BRUSH_CACHE: usize = 512;
const MAX_PEN_CACHE: usize = 1024;
const MAX_TEXT_BUCKETS: usize = 512;
const MAX_TEXT_ENTRIES_TOTAL: usize = 2048;
const SPATIAL_GRID_THRESHOLD: usize = 128;
const SPATIAL_GRID_DIVISIONS: i32 = 8;

/// Built-in overlay dash pattern identifiers for pooled dashed pens.
pub const DASH_OTRACK: u8 = 1;
pub const DASH_POLAR: u8 = 2;
pub const DASH_PREVIEW: u8 = 3;
pub const DASH_GRIP_DRAG: u8 = 4;
pub const DASH_MARQUEE: u8 = 5;
pub const DASH_APERTURE: u8 = 6;

type ScreenSegment = ((f64, f64), (f64, f64));
type StrokeFigure = (Vec<Point>, bool);
type StrokeBucketMap = BTreeMap<(u32, u32), Vec<StrokeFigure>>;
type WorldStrokeBucketKey = (i32, i32, u32, u32);
type WorldStrokeBucketMap = HashMap<WorldStrokeBucketKey, (Vec<StrokeFigure>, Bounds2, usize)>;
type DashedBucketKey = (i32, i32, u32, u32, u32);
type DashedBucketVal = (Vec<StrokeFigure>, Vec<StrokeFigure>, f64, Bounds2, usize);
type DashedBucketMap = HashMap<DashedBucketKey, DashedBucketVal>;
type FillTileKey = (i32, i32, u32, u8);

#[derive(Debug, Clone, PartialEq, Eq)]
struct StaticSceneKey {
    document_id: String,
    revision: i64,
    layout: String,
    show_lwt: bool,
    item_count: usize,
}

impl StaticSceneKey {
    #[inline]
    fn matches(&self, scene: &RenderScene, show_lwt: bool) -> bool {
        self.revision == scene.revision
            && self.show_lwt == show_lwt
            && self.item_count == scene.items.len()
            && self.document_id == scene.document_id
            && self.layout == scene.layout
    }
}

struct SpatialGrid {
    enabled: bool,
    min_x: f64,
    min_y: f64,
    inv_cell_w: f64,
    inv_cell_h: f64,
}

impl SpatialGrid {
    fn from_scene(scene: &RenderScene) -> Self {
        let b = scene.bounds;
        let w = b.width();
        let h = b.height();
        if scene.items.len() >= SPATIAL_GRID_THRESHOLD
            && !b.is_empty()
            && w.is_finite()
            && h.is_finite()
            && w > 1e-6
            && h > 1e-6
        {
            Self {
                enabled: true,
                min_x: b.min_x,
                min_y: b.min_y,
                inv_cell_w: f64::from(SPATIAL_GRID_DIVISIONS) / w,
                inv_cell_h: f64::from(SPATIAL_GRID_DIVISIONS) / h,
            }
        } else {
            Self {
                enabled: false,
                min_x: 0.0,
                min_y: 0.0,
                inv_cell_w: 0.0,
                inv_cell_h: 0.0,
            }
        }
    }

    #[inline]
    fn tile_for_bounds(&self, b: Bounds2) -> (i32, i32) {
        if !self.enabled || b.is_empty() {
            return (0, 0);
        }
        let span_x = b.width() * self.inv_cell_w;
        let span_y = b.height() * self.inv_cell_h;
        if span_x > 2.25 || span_y > 2.25 {
            // Spanning entity goes into a dedicated global bucket rather than duplicating across tiles.
            return (-1, -1);
        }
        let cx = ((b.min_x + b.max_x) * 0.5 - self.min_x) * self.inv_cell_w;
        let cy = ((b.min_y + b.max_y) * 0.5 - self.min_y) * self.inv_cell_h;
        (
            (cx.floor() as i32).clamp(0, SPATIAL_GRID_DIVISIONS - 1),
            (cy.floor() as i32).clamp(0, SPATIAL_GRID_DIVISIONS - 1),
        )
    }
}

struct StaticStrokeBatch {
    argb: u32,
    screen_width: f64,
    geometry: Ref<StreamGeometry>,
    bounds: Bounds2,
    item_count: usize,
}

struct StaticDashedBatch {
    argb: u32,
    screen_width: f64,
    min_period_world: f64,
    dashed_geometry: Ref<StreamGeometry>,
    solid_geometry: Ref<StreamGeometry>,
    bounds: Bounds2,
    item_count: usize,
}

#[derive(Clone, Copy)]
struct StaticFillRegionRef {
    item_index: usize,
    /// `Some(r_idx)` for `item.regions[r_idx]`; `None` for `item.filled` closed `item.contours`.
    region_index: Option<usize>,
    argb: u32,
    world_bounds: Bounds2,
}

struct StaticFillTile {
    argb: u32,
    world_bounds: Bounds2,
    geometry: Ref<StreamGeometry>,
    regions: Vec<StaticFillRegionRef>,
}

struct StaticAnalyticRect {
    local_rect: Rect,
    world_bounds: Bounds2,
    argb: u32,
}

struct StaticGradientFill {
    item_index: usize,
    region_index: usize,
    world_bounds: Bounds2,
    geometry: Ref<StreamGeometry>,
    brush: Rc<dyn IBrush>,
}

struct StaticDot {
    world_pos: Vec3,
    argb: u32,
    radius: f64,
}

enum CachedClip {
    Rect {
        local_rect: Rect,
        world_bounds: Bounds2,
    },
    Polygon {
        geometry: Ref<StreamGeometry>,
        world_bounds: Bounds2,
    },
}

struct StaticClipGroup {
    clips: Vec<CachedClip>,
    world_bounds: Bounds2,
    analytic_rects: Vec<StaticAnalyticRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tiles: Vec<StaticFillTile>,
    stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    dots: Vec<StaticDot>,
    text_items: Vec<usize>,
    item_count: usize,
}

struct StaticSceneCache {
    key: StaticSceneKey,
    origin: Vec3,
    analytic_rects: Vec<StaticAnalyticRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tiles: Vec<StaticFillTile>,
    stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    dots: Vec<StaticDot>,
    clip_groups: Vec<StaticClipGroup>,
    text_items: Vec<usize>,
    entity_index: HashMap<netdxf_shadow::ObjectId, Vec<usize>>,
}

type FillTileBuildEntry = (Vec<(Vec<Point>, bool)>, Bounds2, Vec<StaticFillRegionRef>);
type FinalizedLayerBuckets = (
    Vec<StaticAnalyticRect>,
    Vec<StaticGradientFill>,
    Vec<StaticFillTile>,
    Vec<StaticStrokeBatch>,
    Vec<StaticDashedBatch>,
    Vec<StaticDot>,
    Vec<usize>,
    usize,
);

#[derive(Default)]
struct LayerBucketAccumulator {
    analytic_rects: Vec<StaticAnalyticRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tile_builders: HashMap<FillTileKey, FillTileBuildEntry>,
    stroke_builders: WorldStrokeBucketMap,
    dashed_builders: DashedBucketMap,
    dots: Vec<StaticDot>,
    text_items: Vec<usize>,
    item_count: usize,
}

impl LayerBucketAccumulator {
    fn finalize(mut self) -> FinalizedLayerBuckets {
        // Sort analytic rects & dots by ARGB to maximize ProGPU analytic batching & brush locality.
        self.analytic_rects.sort_by_key(|r| r.argb);
        self.dots.sort_by_key(|d| d.argb);

        let mut fill_tiles = Vec::with_capacity(self.fill_tile_builders.len());
        for ((_, _, argb, rule_tag), (figures, world_bounds, regions)) in self.fill_tile_builders {
            let fill_rule = if rule_tag == 1 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            };
            if let Some(geometry) = build_fill_geometry(&figures, fill_rule) {
                fill_tiles.push(StaticFillTile {
                    argb,
                    world_bounds,
                    geometry,
                    regions,
                });
            }
        }
        fill_tiles.sort_by_key(|t| t.argb);

        let mut stroke_batches = Vec::with_capacity(self.stroke_builders.len());
        for ((_, _, argb, w_key), (figures, bounds, item_count)) in self.stroke_builders {
            if let Some(geometry) = build_stroke_geometry(&figures) {
                stroke_batches.push(StaticStrokeBatch {
                    argb,
                    screen_width: f64::from(w_key) * 0.1,
                    geometry,
                    bounds,
                    item_count,
                });
            }
        }
        stroke_batches.sort_by_key(|b| (b.argb, (b.screen_width * 10.0) as u32));

        let mut dashed_batches = Vec::with_capacity(self.dashed_builders.len());
        for ((_, _, argb, w_key, _), (dashed_figs, solid_figs, min_period_world, bounds, item_count))
            in self.dashed_builders
        {
            if let (Some(dashed_geometry), Some(solid_geometry)) = (
                build_stroke_geometry(&dashed_figs),
                build_stroke_geometry(&solid_figs),
            ) {
                dashed_batches.push(StaticDashedBatch {
                    argb,
                    screen_width: f64::from(w_key) * 0.1,
                    min_period_world,
                    dashed_geometry,
                    solid_geometry,
                    bounds,
                    item_count,
                });
            }
        }

        (
            self.analytic_rects,
            self.gradient_fills,
            fill_tiles,
            stroke_batches,
            dashed_batches,
            self.dots,
            self.text_items,
            self.item_count,
        )
    }
}

/// Persistent per-viewport renderer state holding cached GPU-ready geometries, brushes, pens,
/// shaped text runs, reusable overlay scratch geometries, and live frame telemetry.
pub struct ViewportRendererState {
    brushes: HashMap<u32, Rc<dyn IBrush>>,
    imm_brushes: HashMap<u32, Rc<dyn IImmutableBrush>>,
    pens: HashMap<(u32, u64, u8), Rc<dyn IPen>>,
    dash_styles: HashMap<u8, Rc<ImmutableDashStyle>>,
    /// Two-level text cache keyed by `(argb, size_tenths, style_bits)` -> `&str` lookup (zero String alloc on hit!).
    text_cache: HashMap<(u32, u32, u8), HashMap<String, FormattedText>>,
    text_cache_entries: usize,
    ui_typefaces: [Typeface; 4],
    mono_typeface: Typeface,
    static_cache: Option<StaticSceneCache>,
    // Cached engineering grid StreamGeometries (reused via `reopen()`)
    grid_minor_geom: Ref<StreamGeometry>,
    grid_major_geom: Ref<StreamGeometry>,
    grid_has_minor: bool,
    grid_has_major: bool,
    last_grid_key: Option<(u64, u64, u64, u64, u64, u64)>,
    // Reusable scratch StreamGeometries for per-frame overlays
    scratch_overlay_geom: Ref<StreamGeometry>,
    scratch_overlay_geom2: Ref<StreamGeometry>,
    scratch_clip_buf_a: Vec<(f64, f64)>,
    stats: ViewportRenderStats,
}

impl Default for ViewportRendererState {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewportRendererState {
    pub fn new() -> Self {
        let base_ui = theme::ui_typeface();
        let fam = base_ui.font_family().clone();
        let ui_typefaces = [
            Typeface::with_style(fam.clone(), FontStyle::Normal, FontWeight::Normal, FontStretch::Normal),
            Typeface::with_style(fam.clone(), FontStyle::Italic, FontWeight::Normal, FontStretch::Normal),
            Typeface::with_style(fam.clone(), FontStyle::Normal, FontWeight::Bold, FontStretch::Normal),
            Typeface::with_style(fam, FontStyle::Italic, FontWeight::Bold, FontStretch::Normal),
        ];
        Self {
            brushes: HashMap::new(),
            imm_brushes: HashMap::new(),
            pens: HashMap::new(),
            dash_styles: HashMap::new(),
            text_cache: HashMap::new(),
            text_cache_entries: 0,
            ui_typefaces,
            mono_typeface: theme::mono_typeface(),
            static_cache: None,
            grid_minor_geom: StreamGeometry::new(),
            grid_major_geom: StreamGeometry::new(),
            grid_has_minor: false,
            grid_has_major: false,
            last_grid_key: None,
            scratch_overlay_geom: StreamGeometry::new(),
            scratch_overlay_geom2: StreamGeometry::new(),
            scratch_clip_buf_a: Vec::new(),
            stats: ViewportRenderStats::default(),
        }
    }

    pub fn stats(&self) -> ViewportRenderStats {
        self.stats
    }

    pub fn clear_caches(&mut self) {
        self.static_cache = None;
        self.text_cache.clear();
        self.text_cache_entries = 0;
        self.pens.clear();
        self.brushes.clear();
        self.imm_brushes.clear();
        self.last_grid_key = None;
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

    fn dash_style(&mut self, dash_id: u8) -> Option<Rc<ImmutableDashStyle>> {
        if dash_id == 0 {
            return None;
        }
        if let Some(d) = self.dash_styles.get(&dash_id) {
            return Some(Rc::clone(d));
        }
        let dashes: &[f64] = match dash_id {
            DASH_OTRACK => &[3.0, 4.0],
            DASH_POLAR => &[5.0, 4.0],
            DASH_PREVIEW => &[6.0, 3.0],
            DASH_GRIP_DRAG => &[4.0, 3.0],
            DASH_MARQUEE => &[5.0, 3.0],
            DASH_APERTURE => &[2.0, 2.0],
            _ => return None,
        };
        let style = Rc::new(ImmutableDashStyle::new(Some(dashes), 0.0));
        self.dash_styles.insert(dash_id, Rc::clone(&style));
        Some(style)
    }

    pub fn pen(&mut self, argb: u32, thickness: f64) -> Rc<dyn IPen> {
        self.dashed_pen(argb, thickness, 0)
    }

    pub fn dashed_pen(&mut self, argb: u32, thickness: f64, dash_id: u8) -> Rc<dyn IPen> {
        let clamped = if thickness.is_finite() {
            thickness.max(1e-6)
        } else {
            1.0
        };
        let key_bits = (clamped * 10_000.0).round().max(1.0) as u64;
        if let Some(p) = self.pens.get(&(argb, key_bits, dash_id)) {
            return Rc::clone(p);
        }
        if self.pens.len() >= MAX_PEN_CACHE {
            self.pens.clear();
        }
        let brush = self.imm_brush(argb);
        let dash = self.dash_style(dash_id);
        let p: Rc<dyn IPen> = Rc::new(ImmutablePen::new(
            Some(brush),
            clamped,
            dash,
            PenLineCap::Round,
            PenLineJoin::Round,
            10.0,
        ));
        self.pens.insert((argb, key_bits, dash_id), Rc::clone(&p));
        p
    }

    /// Zero-allocation cached monospace HUD/overlay label draw (used by `viewport_control.rs`).
    pub fn draw_cached_mono_label(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
    ) {
        self.draw_cached_text_styled(context, text, x, y, size, argb, 0b100);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cached_cad_text(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
        bold: bool,
        italic: bool,
    ) {
        let style_bits = ((bold as u8) << 1) | (italic as u8);
        self.draw_cached_text_styled(context, text, x, y, size, argb, style_bits);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cached_text_styled(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
        style_bits: u8,
    ) {
        let size_tenths = (size * 10.0).round().clamp(15.0, 2560.0) as u32;
        let bucket_key = (argb, size_tenths, style_bits);
        if let Some(bucket) = self.text_cache.get(&bucket_key)
            && let Some(ft) = bucket.get(text)
        {
            context.draw_text(ft, Point::new(x, y));
            return;
        }
        if self.text_cache_entries >= MAX_TEXT_ENTRIES_TOTAL
            || self.text_cache.len() >= MAX_TEXT_BUCKETS
        {
            self.text_cache.clear();
            self.text_cache_entries = 0;
        }
        let brush = self.brush(argb);
        let typeface = if (style_bits & 0b100) != 0 {
            self.mono_typeface.clone()
        } else {
            self.ui_typefaces[(style_bits & 0b11) as usize].clone()
        };
        let ft = FormattedText::new(
            text,
            locale!("en-US"),
            FlowDirection::LeftToRight,
            typeface,
            f64::from(size_tenths) * 0.1,
            Some(brush),
        );
        context.draw_text(&ft, Point::new(x, y));
        self.text_cache
            .entry(bucket_key)
            .or_default()
            .insert(text.to_string(), ft);
        self.text_cache_entries += 1;
    }

    /// Draws an arbitrary list of screen-space line segments in ONE batched `StreamGeometry` call
    /// reusing a persistent scratch geometry (`reopen()`).
    pub fn draw_segments_batched(
        &mut self,
        context: &mut DrawingContext,
        segments: &[ScreenSegment],
        argb: u32,
        thickness: f64,
        dash_id: u8,
    ) {
        if segments.is_empty() {
            return;
        }
        {
            let mut gctx = self.scratch_overlay_geom.reopen();
            for &((x0, y0), (x1, y1)) in segments {
                gctx.begin_figure(Point::new(x0, y0), false);
                gctx.line_to(Point::new(x1, y1), true);
                gctx.end_figure(false);
            }
        }
        let pen = self.dashed_pen(argb, thickness, dash_id);
        let base: &Ref<Geometry> = self.scratch_overlay_geom.upcast_ref();
        context.draw_geometry(None, Some(&pen), base);
    }

    /// Draws an arbitrary list of screen-space line segments with a dual halo+foreground pass
    /// (e.g. AutoSnap markers) using a single reusable `StreamGeometry`.
    pub fn draw_segments_halo_and_fg(
        &mut self,
        context: &mut DrawingContext,
        segments: &[ScreenSegment],
        halo_argb: u32,
        halo_w: f64,
        fg_argb: u32,
        fg_w: f64,
    ) {
        if segments.is_empty() {
            return;
        }
        {
            let mut gctx = self.scratch_overlay_geom.reopen();
            for &((x0, y0), (x1, y1)) in segments {
                gctx.begin_figure(Point::new(x0, y0), false);
                gctx.line_to(Point::new(x1, y1), true);
                gctx.end_figure(false);
            }
        }
        let halo_pen = self.pen(halo_argb, halo_w);
        let fg_pen = self.pen(fg_argb, fg_w);
        let base: &Ref<Geometry> = self.scratch_overlay_geom.upcast_ref();
        context.draw_geometry(None, Some(&halo_pen), base);
        context.draw_geometry(None, Some(&fg_pen), base);
    }

    /// Draws the engineering grid and world axes using cached `StreamGeometry`s updated via
    /// `reopen()` only when viewport or grid spacing changes.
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
        let grid_key = (
            vp.center.x.to_bits(),
            vp.center.y.to_bits(),
            vp.zoom.to_bits(),
            w.to_bits(),
            h.to_bits(),
            base_step.to_bits(),
        );
        if self.last_grid_key != Some(grid_key) {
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

            let mut has_minor = false;
            let mut has_major = false;
            {
                let mut minor_ctx = self.grid_minor_geom.reopen();
                let mut major_ctx = self.grid_major_geom.reopen();
                let step_px = step * vp.zoom;

                let fx0 = (min_x / step).floor();
                let fx1 = (max_x / step).ceil();
                if fx0.is_finite() && fx1.is_finite() && (fx1 - fx0) >= 0.0 && (fx1 - fx0) < 400.0 {
                    let ix0 = fx0 as i64;
                    let ix1 = fx1 as i64;
                    if ix0 <= ix1 && ix1.saturating_sub(ix0) < 400 {
                        let mut sx = vp.world_to_screen(Vec3::xy((ix0 as f64) * step, 0.0)).x;
                        for ix in ix0..=ix1 {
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
                            sx += step_px;
                        }
                    }
                }

                let fy0 = (min_y / step).floor();
                let fy1 = (max_y / step).ceil();
                if fy0.is_finite() && fy1.is_finite() && (fy1 - fy0) >= 0.0 && (fy1 - fy0) < 400.0 {
                    let iy0 = fy0 as i64;
                    let iy1 = fy1 as i64;
                    if iy0 <= iy1 && iy1.saturating_sub(iy0) < 400 {
                        let mut sy = vp.world_to_screen(Vec3::xy(0.0, (iy0 as f64) * step)).y;
                        for iy in iy0..=iy1 {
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
                            sy -= step_px;
                        }
                    }
                }
            }
            self.grid_has_minor = has_minor;
            self.grid_has_major = has_major;
            self.last_grid_key = Some(grid_key);
        }

        if self.grid_has_minor {
            let minor_pen = self.pen(0xFF29_313B, 1.0);
            let base: &Ref<Geometry> = self.grid_minor_geom.upcast_ref();
            context.draw_geometry(None, Some(&minor_pen), base);
        }
        if self.grid_has_major {
            let major_pen = self.pen(0xFF33_3E49, 1.0);
            let base: &Ref<Geometry> = self.grid_major_geom.upcast_ref();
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

    /// Renders the topology graph overlay using 1 reused `StreamGeometry` for edges followed by
    /// consecutive analytic ellipses for nodes (coalesced into 1 ProGPU draw call).
    pub fn draw_graph_overlay_batched(
        &mut self,
        context: &mut DrawingContext,
        edges: &[ScreenSegment],
    ) {
        if edges.is_empty() {
            return;
        }
        {
            let mut gctx = self.scratch_overlay_geom.reopen();
            for &((x0, y0), (x1, y1)) in edges {
                gctx.begin_figure(Point::new(x0, y0), false);
                gctx.line_to(Point::new(x1, y1), true);
                gctx.end_figure(false);
            }
        }
        let edge_pen = self.pen(0xBB38_BDF8, 1.25);
        let base: &Ref<Geometry> = self.scratch_overlay_geom.upcast_ref();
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

    /// Renders OTRACK acquisition ticks in a single reused `StreamGeometry` stroke batch.
    pub fn draw_otrack_markers_batched(
        &mut self,
        context: &mut DrawingContext,
        markers: &[(f64, f64)],
    ) {
        if markers.is_empty() {
            return;
        }
        {
            let mut gctx = self.scratch_overlay_geom2.reopen();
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
        let base: &Ref<Geometry> = self.scratch_overlay_geom2.upcast_ref();
        context.draw_geometry(None, Some(&tick_pen), base);
    }

    /// Renders the full CAD scene using spatially chunked retained world-space GPU batches,
    /// analytic rect fast paths, spatial fill tiling with 4092px atlas clipping fallback,
    /// pre-compiled dashed batches, retained clipped viewport groups, and cached text runs.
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
        let scene: &RenderScene = &frame.scene;

        let cache_hit = self
            .static_cache
            .as_ref()
            .is_some_and(|c| c.key.matches(scene, show_lwt));
        if cache_hit {
            self.stats.cache_hits = self.stats.cache_hits.saturating_add(1);
        } else {
            let key = StaticSceneKey {
                document_id: scene.document_id.clone(),
                revision: scene.revision,
                layout: scene.layout.clone(),
                show_lwt,
                item_count: scene.items.len(),
            };
            self.static_cache = Some(build_static_scene_cache(key, scene, show_lwt));
            self.stats.cache_rebuilds = self.stats.cache_rebuilds.saturating_add(1);
        }

        let cache = self
            .static_cache
            .take()
            .expect("static_cache initialized immediately above");

        let mut stroke_batches_drawn = 0usize;
        let mut fill_batches_drawn = 0usize;
        let mut dot_instances_drawn = 0usize;
        let mut text_runs_drawn = 0usize;
        let mut oversized_fills_clipped = 0usize;
        let mut visible_items_est = 0usize;

        let visible_world = visible_world_bounds(vp, w, h);
        let screen_clip_rect = (-4.0, -4.0, w + 4.0, h + 4.0);

        // 1. Retained World-Space Unclipped Pass (single Matrix transform — ZERO vertex projection!)
        if vp.zoom.is_finite() && vp.zoom > 1e-9 {
            let world_matrix = world_local_to_screen_matrix(vp, cache.origin);
            let pushed_world = context.push_transform(world_matrix);

            // 1a. Analytic solid rectangle fills (ProGPU coalesces 4,096 quads/draw call, no 4092px cap!)
            let mut last_rect_argb: Option<u32> = None;
            let mut last_rect_brush: Option<Rc<dyn IBrush>> = None;
            for ar in &cache.analytic_rects {
                if !bounds_intersects(ar.world_bounds, visible_world) {
                    continue;
                }
                if last_rect_argb != Some(ar.argb) {
                    last_rect_brush = Some(self.brush(ar.argb));
                    last_rect_argb = Some(ar.argb);
                }
                if let Some(ref brush) = last_rect_brush {
                    context.fill_rectangle(brush, ar.local_rect, 0.0);
                    fill_batches_drawn += 1;
                    visible_items_est += 1;
                }
            }

            // 1b. Gradient fills (oversized > 3600px collected for viewport-clipped fallback)
            let mut oversized_fills: Vec<(StaticFillRegionRef, Option<Rc<dyn IBrush>>)> = Vec::new();
            for gf in &cache.gradient_fills {
                if !bounds_intersects(gf.world_bounds, visible_world) {
                    continue;
                }
                let sw = gf.world_bounds.width() * vp.zoom;
                let sh = gf.world_bounds.height() * vp.zoom;
                if sw > PROGPU_MAX_PATH_RASTER_EXTENT || sh > PROGPU_MAX_PATH_RASTER_EXTENT {
                    oversized_fills.push((
                        StaticFillRegionRef {
                            item_index: gf.item_index,
                            region_index: Some(gf.region_index),
                            argb: 0,
                            world_bounds: gf.world_bounds,
                        },
                        Some(Rc::clone(&gf.brush)),
                    ));
                    continue;
                }
                let base: &Ref<Geometry> = gf.geometry.upcast_ref();
                context.draw_geometry(Some(&gf.brush), None, base);
                fill_batches_drawn += 1;
                visible_items_est += 1;
            }

            // 1c. Spatially tiled solid filled regions (1 GPU draw_paths per tile when <= 3600px!)
            for tile in &cache.fill_tiles {
                if !bounds_intersects(tile.world_bounds, visible_world) {
                    continue;
                }
                let sw = tile.world_bounds.width() * vp.zoom;
                let sh = tile.world_bounds.height() * vp.zoom;
                if sw <= PROGPU_MAX_PATH_RASTER_EXTENT && sh <= PROGPU_MAX_PATH_RASTER_EXTENT {
                    let brush = self.brush(tile.argb);
                    let base: &Ref<Geometry> = tile.geometry.upcast_ref();
                    context.draw_geometry(Some(&brush), None, base);
                    fill_batches_drawn += 1;
                    visible_items_est += tile.regions.len();
                } else {
                    for &rref in &tile.regions {
                        if bounds_intersects(rref.world_bounds, visible_world) {
                            oversized_fills.push((rref, None));
                        }
                    }
                }
            }

            // 1d. Spatially chunked static stroke batches
            for batch in &cache.stroke_batches {
                if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                    continue;
                }
                let world_thickness = batch.screen_width / vp.zoom;
                let pen = self.pen(batch.argb, world_thickness);
                let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                stroke_batches_drawn += 1;
                visible_items_est += batch.item_count;
            }

            // 1e. Pre-compiled world-space dashed stroke batches (zero per-frame pat.apply!)
            for batch in &cache.dashed_batches {
                if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                    continue;
                }
                let world_thickness = batch.screen_width / vp.zoom;
                let pen = self.pen(batch.argb, world_thickness);
                let geom = if batch.min_period_world * vp.zoom >= 2.5 {
                    &batch.dashed_geometry
                } else {
                    &batch.solid_geometry
                };
                let base: &Ref<Geometry> = geom.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                stroke_batches_drawn += 1;
                visible_items_est += batch.item_count;
            }

            // 1f. Retained Paper-Space / XCLIP Viewport Groups (each clip pushed ONCE per group!)
            for group in &cache.clip_groups {
                if !bounds_intersects(group.world_bounds, visible_world) {
                    continue;
                }
                let mut pushed_clips = Vec::with_capacity(group.clips.len());
                for clip in &group.clips {
                    match clip {
                        CachedClip::Rect { local_rect, .. } => {
                            pushed_clips.push(context.push_clip(*local_rect));
                        }
                        CachedClip::Polygon { geometry, .. } => {
                            let base: &Ref<Geometry> = geometry.upcast_ref();
                            pushed_clips.push(context.push_geometry_clip(base));
                        }
                    }
                }

                for ar in &group.analytic_rects {
                    if !bounds_intersects(ar.world_bounds, visible_world) {
                        continue;
                    }
                    let brush = self.brush(ar.argb);
                    context.fill_rectangle(&brush, ar.local_rect, 0.0);
                    fill_batches_drawn += 1;
                }
                for gf in &group.gradient_fills {
                    if !bounds_intersects(gf.world_bounds, visible_world) {
                        continue;
                    }
                    let base: &Ref<Geometry> = gf.geometry.upcast_ref();
                    context.draw_geometry(Some(&gf.brush), None, base);
                    fill_batches_drawn += 1;
                }
                for tile in &group.fill_tiles {
                    if !bounds_intersects(tile.world_bounds, visible_world) {
                        continue;
                    }
                    let sw = tile.world_bounds.width() * vp.zoom;
                    let sh = tile.world_bounds.height() * vp.zoom;
                    if sw <= PROGPU_MAX_PATH_RASTER_EXTENT && sh <= PROGPU_MAX_PATH_RASTER_EXTENT {
                        let brush = self.brush(tile.argb);
                        let base: &Ref<Geometry> = tile.geometry.upcast_ref();
                        context.draw_geometry(Some(&brush), None, base);
                        fill_batches_drawn += 1;
                    } else {
                        for &rref in &tile.regions {
                            if bounds_intersects(rref.world_bounds, visible_world) {
                                oversized_fills.push((rref, None));
                            }
                        }
                    }
                }
                for batch in &group.stroke_batches {
                    if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                        continue;
                    }
                    let pen = self.pen(batch.argb, batch.screen_width / vp.zoom);
                    let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
                for batch in &group.dashed_batches {
                    if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                        continue;
                    }
                    let pen = self.pen(batch.argb, batch.screen_width / vp.zoom);
                    let geom = if batch.min_period_world * vp.zoom >= 2.5 {
                        &batch.dashed_geometry
                    } else {
                        &batch.solid_geometry
                    };
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
                visible_items_est += group.item_count;

                for tok in pushed_clips.into_iter().rev() {
                    context.pop(tok);
                }
            }

            context.pop(pushed_world);

            // 1g. Oversized fills (> 3600px on screen) clipped cleanly in screen space
            for (rref, grad_brush) in oversized_fills {
                if let Some(item) = scene.items.get(rref.item_index) {
                    let drawn = if let Some(r_idx) = rref.region_index {
                        item.regions.get(r_idx).is_some_and(|region| {
                            draw_clipped_screen_region(
                                self,
                                context,
                                &region.contours,
                                region.fill_rule,
                                rref.argb,
                                grad_brush,
                                vp,
                                screen_clip_rect,
                            )
                        })
                    } else {
                        draw_clipped_screen_region(
                            self,
                            context,
                            &item.contours,
                            CadFillRule::EvenOdd,
                            rref.argb,
                            None,
                            vp,
                            screen_clip_rect,
                        )
                    };
                    if drawn {
                        fill_batches_drawn += 1;
                        oversized_fills_clipped += 1;
                        visible_items_est += 1;
                    }
                }
            }
        }

        // 2. Clipped-group screen dots & text (inside clip rects)
        for group in &cache.clip_groups {
            if !bounds_intersects(group.world_bounds, visible_world) {
                continue;
            }
            if group.dots.is_empty() && group.text_items.is_empty() {
                continue;
            }
            let mut pushed_clips = Vec::with_capacity(group.clips.len());
            if vp.zoom.is_finite() && vp.zoom > 1e-9 {
                // Push screen-space rectangular clip for screen-space dots/text
                for clip in &group.clips {
                    let wb = match clip {
                        CachedClip::Rect { world_bounds, .. }
                        | CachedClip::Polygon { world_bounds, .. } => *world_bounds,
                    };
                    let c0 = vp.world_to_screen(Vec3::xy(wb.min_x, wb.min_y));
                    let c1 = vp.world_to_screen(Vec3::xy(wb.max_x, wb.max_y));
                    let rx = c0.x.min(c1.x);
                    let ry = c0.y.min(c1.y);
                    let rw = (c0.x - c1.x).abs().max(1.0);
                    let rh = (c0.y - c1.y).abs().max(1.0);
                    pushed_clips.push(context.push_clip(Rect::new(rx, ry, rw, rh)));
                }
            }
            for dot in &group.dots {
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
            for &idx in &group.text_items {
                let item = &scene.items[idx];
                if !bounds_intersects(item.bounds, visible_world) {
                    continue;
                }
                let argb = item_effective_argb(item, frame);
                text_runs_drawn += draw_item_text(self, context, item, frame, vp, argb, false);
            }
            for tok in pushed_clips.into_iter().rev() {
                context.pop(tok);
            }
        }

        // 3. Selection / Hover / Diff Highlight Overlay Pass (keeps StaticSceneCache 100% warm!)
        let mut screen_dots: Vec<(f64, f64, f64, u32)> = Vec::new();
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
                if !bounds_intersects(item.bounds, visible_world) {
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

        // 4. Analytic Dot Pass (sorted by argb so consecutive `draw_ellipse` calls coalesce in ProGPU)
        let mut last_dot_argb: Option<u32> = None;
        let mut last_dot_brush: Option<Rc<dyn IBrush>> = None;
        for dot in &cache.dots {
            let s = vp.world_to_screen(dot.world_pos);
            if s.x < -8.0 || s.x > w + 8.0 || s.y < -8.0 || s.y > h + 8.0 {
                continue;
            }
            if last_dot_argb != Some(dot.argb) {
                last_dot_brush = Some(self.brush(dot.argb));
                last_dot_argb = Some(dot.argb);
            }
            if let Some(ref brush) = last_dot_brush {
                context.draw_ellipse(
                    Some(brush),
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

        // 5. Unclipped CAD Text Pass (zero-alloc two-level cache + full 2x2 affine when needed)
        for &idx in &cache.text_items {
            let item = &scene.items[idx];
            if !bounds_intersects(item.bounds, visible_world) {
                continue;
            }
            let argb = item_effective_argb(item, frame);
            let is_highlighted = frame.selection.contains(&item.entity)
                || frame.hover_highlight_id.as_ref() == Some(&item.entity);
            text_runs_drawn += draw_item_text(self, context, item, frame, vp, argb, is_highlighted);
            visible_items_est += 1;
        }

        self.static_cache = Some(cache);

        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let total = scene.items.len();
        let visible = visible_items_est.min(total);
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
    let grid = SpatialGrid::from_scene(scene);

    let mut unclipped = LayerBucketAccumulator::default();
    let mut clip_group_map: HashMap<u64, (Vec<RenderClip>, LayerBucketAccumulator)> = HashMap::new();
    let mut entity_index: HashMap<netdxf_shadow::ObjectId, Vec<usize>> =
        HashMap::with_capacity(scene.items.len());

    for (idx, item) in scene.items.iter().enumerate() {
        entity_index.entry(item.entity.clone()).or_default().push(idx);

        let clips = collect_item_clips(item);
        if !clips.is_empty() {
            let clip_hash = hash_clip_chain(&clips);
            let (_, acc) = clip_group_map
                .entry(clip_hash)
                .or_insert_with(|| (clips, LayerBucketAccumulator::default()));
            ingest_item_into_accumulator(idx, item, origin, &grid, show_lwt, acc);
        } else {
            ingest_item_into_accumulator(idx, item, origin, &grid, show_lwt, &mut unclipped);
        }
    }

    let (
        analytic_rects,
        gradient_fills,
        fill_tiles,
        stroke_batches,
        dashed_batches,
        dots,
        text_items,
        _,
    ) = unclipped.finalize();

    let mut clip_groups = Vec::with_capacity(clip_group_map.len());
    for (_, (raw_clips, acc)) in clip_group_map {
        let mut group_bounds = Bounds2::EMPTY;
        let mut cached_clips = Vec::with_capacity(raw_clips.len());
        for c in raw_clips {
            if c.bounds.is_empty() {
                continue;
            }
            group_bounds = if group_bounds.is_empty() {
                c.bounds
            } else {
                group_bounds.union(c.bounds)
            };
            if is_rectangular_clip(&c) {
                cached_clips.push(CachedClip::Rect {
                    local_rect: Rect::new(
                        c.bounds.min_x - origin.x,
                        c.bounds.min_y - origin.y,
                        c.bounds.width(),
                        c.bounds.height(),
                    ),
                    world_bounds: c.bounds,
                });
            } else {
                let geom = StreamGeometry::new();
                {
                    let mut gctx = geom.open();
                    gctx.set_fill_rule(FillRule::EvenOdd);
                    let p0 = c.polygon[0];
                    gctx.begin_figure(Point::new(p0.x - origin.x, p0.y - origin.y), true);
                    for &pt in &c.polygon[1..] {
                        gctx.line_to(Point::new(pt.x - origin.x, pt.y - origin.y), true);
                    }
                    gctx.end_figure(true);
                }
                cached_clips.push(CachedClip::Polygon {
                    geometry: geom,
                    world_bounds: c.bounds,
                });
            }
        }
        let (
            g_rects,
            g_grads,
            g_tiles,
            g_strokes,
            g_dashed,
            g_dots,
            g_texts,
            g_count,
        ) = acc.finalize();
        if !cached_clips.is_empty() {
            clip_groups.push(StaticClipGroup {
                clips: cached_clips,
                world_bounds: group_bounds,
                analytic_rects: g_rects,
                gradient_fills: g_grads,
                fill_tiles: g_tiles,
                stroke_batches: g_strokes,
                dashed_batches: g_dashed,
                dots: g_dots,
                text_items: g_texts,
                item_count: g_count,
            });
        }
    }

    StaticSceneCache {
        key,
        origin,
        analytic_rects,
        gradient_fills,
        fill_tiles,
        stroke_batches,
        dashed_batches,
        dots,
        clip_groups,
        text_items,
        entity_index,
    }
}

fn ingest_item_into_accumulator(
    idx: usize,
    item: &RenderItem,
    origin: Vec3,
    grid: &SpatialGrid,
    show_lwt: bool,
    acc: &mut LayerBucketAccumulator,
) {
    acc.item_count += 1;
    let base_argb = ensure_dark_bg_contrast(item.paint.argb);
    let inherited_alpha = ((base_argb >> 24) & 0xFF) as u8;
    let base_width = item_base_stroke_width(item, show_lwt);
    let width_key = (base_width * 10.0).round().max(10.0) as u32;
    let dot_r = (base_width * 0.75).max(1.0);
    let tile = grid.tile_for_bounds(item.bounds);

    // 1. Filled regions (analytic rects, gradients, or tiled solid fills)
    for (r_idx, region) in item.regions.iter().enumerate() {
        if region.contours.is_empty() {
            continue;
        }
        let r_bounds = contours_bounds(&region.contours);
        if r_bounds.is_empty() {
            continue;
        }
        if let Some(ref gradient) = region.gradient {
            if let Some(gf) = build_gradient_fill(idx, r_idx, region, gradient, inherited_alpha, origin, r_bounds) {
                acc.gradient_fills.push(gf);
            }
            continue;
        }
        let fill_argb = resolve_argb(region.argb, base_argb);
        if let Some(local_rect) = try_axis_aligned_rect(&region.contours, origin) {
            acc.analytic_rects.push(StaticAnalyticRect {
                local_rect,
                world_bounds: r_bounds,
                argb: fill_argb,
            });
            continue;
        }
        let r_tile = grid.tile_for_bounds(r_bounds);
        let rule_tag = match region.fill_rule {
            CadFillRule::NonZero => 1u8,
            CadFillRule::EvenOdd => 0u8,
        };
        let entry = acc
            .fill_tile_builders
            .entry((r_tile.0, r_tile.1, fill_argb, rule_tag))
            .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, Vec::new()));
        for c in &region.contours {
            if c.points.len() < 3 {
                continue;
            }
            let pts: Vec<Point> = c
                .points
                .iter()
                .map(|&p| Point::new(p.x - origin.x, p.y - origin.y))
                .collect();
            entry.0.push((pts, true));
        }
        entry.1 = if entry.1.is_empty() {
            r_bounds
        } else {
            entry.1.union(r_bounds)
        };
        entry.2.push(StaticFillRegionRef {
            item_index: idx,
            region_index: Some(r_idx),
            argb: fill_argb,
            world_bounds: r_bounds,
        });
    }

    // 2. `item.filled == true` (SOLID, TRACE, 3DFACE, arrowheads in Model space)
    if item.filled && !item.contours.is_empty() {
        let f_bounds = contours_bounds(&item.contours);
        if !f_bounds.is_empty() {
            if let Some(local_rect) = try_axis_aligned_rect(&item.contours, origin) {
                acc.analytic_rects.push(StaticAnalyticRect {
                    local_rect,
                    world_bounds: f_bounds,
                    argb: base_argb,
                });
            } else {
                let f_tile = grid.tile_for_bounds(f_bounds);
                let entry = acc
                    .fill_tile_builders
                    .entry((f_tile.0, f_tile.1, base_argb, 0u8))
                    .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, Vec::new()));
                let mut added = false;
                for c in &item.contours {
                    if c.points.len() < 3 {
                        continue;
                    }
                    let pts: Vec<Point> = c
                        .points
                        .iter()
                        .map(|&p| Point::new(p.x - origin.x, p.y - origin.y))
                        .collect();
                    entry.0.push((pts, true));
                    added = true;
                }
                if added {
                    entry.1 = if entry.1.is_empty() {
                        f_bounds
                    } else {
                        entry.1.union(f_bounds)
                    };
                    entry.2.push(StaticFillRegionRef {
                        item_index: idx,
                        region_index: None,
                        argb: base_argb,
                        world_bounds: f_bounds,
                    });
                }
            }
        }
    }

    // 3. Strokes (world-space solid OR pre-compiled world-space dashed batches)
    let dashed_pat = item
        .paint
        .pattern
        .as_ref()
        .filter(|p| !p.dashes.is_empty());
    if let Some(pat) = dashed_pat {
        let period_world: f64 = pat.dashes.iter().map(|d| d.abs()).sum();
        if period_world > 1e-9 && period_world.is_finite() {
            // Quantize period into octave buckets so zoom-threshold switching stays accurate
            let period_bucket = (period_world.log2().floor() as i32).clamp(-16, 32) as u32;
            let key = (tile.0, tile.1, base_argb, width_key, period_bucket);
            let entry = acc
                .dashed_builders
                .entry(key)
                .or_insert_with(|| (Vec::new(), Vec::new(), f64::INFINITY, Bounds2::EMPTY, 0));
            entry.2 = entry.2.min(period_world);
            entry.4 += 1;
            for c in item.contours.iter().chain(item.strokes.iter()) {
                push_contour_world_figs(c, origin, base_argb, dot_r, &mut entry.1, &mut entry.3, &mut acc.dots);
                for styled in pat.apply(c) {
                    push_contour_world_figs(
                        &styled,
                        origin,
                        base_argb,
                        dot_r,
                        &mut entry.0,
                        &mut entry.3,
                        &mut acc.dots,
                    );
                }
            }
        } else {
            for c in item.contours.iter().chain(item.strokes.iter()) {
                append_world_contour(
                    c,
                    origin,
                    tile,
                    base_argb,
                    width_key,
                    dot_r,
                    &mut acc.stroke_builders,
                    &mut acc.dots,
                );
            }
        }
    } else {
        for c in item.contours.iter().chain(item.strokes.iter()) {
            append_world_contour(
                c,
                origin,
                tile,
                base_argb,
                width_key,
                dot_r,
                &mut acc.stroke_builders,
                &mut acc.dots,
            );
        }
    }

    // 4. Stroke groups (with alpha inheritance)
    for grp in &item.stroke_groups {
        let g_argb = resolve_argb(grp.argb, base_argb);
        for c in &grp.contours {
            append_world_contour(
                c,
                origin,
                tile,
                g_argb,
                width_key,
                dot_r,
                &mut acc.stroke_builders,
                &mut acc.dots,
            );
        }
    }

    // 5. Text items + fold static underline/overline/strikethrough rules into world stroke batches
    if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
        acc.text_items.push(idx);
        for rule in &layout.rules {
            let p0 = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
            let p1 = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
            let r_argb = resolve_argb(rule.color, base_argb);
            let contour = RenderContour {
                points: vec![p0, p1],
                closed: false,
            };
            append_world_contour(
                &contour,
                origin,
                tile,
                r_argb,
                width_key,
                dot_r,
                &mut acc.stroke_builders,
                &mut acc.dots,
            );
        }
    } else if item.text.as_ref().is_some_and(|t| !t.trim().is_empty()) {
        acc.text_items.push(idx);
    }
}

fn build_gradient_fill(
    item_index: usize,
    region_index: usize,
    region: &RenderRegion,
    gradient: &CadGradient,
    inherited_alpha: u8,
    origin: Vec3,
    world_bounds: Bounds2,
) -> Option<StaticGradientFill> {
    let mut figures = Vec::with_capacity(region.contours.len());
    for c in &region.contours {
        if c.points.len() < 3 {
            continue;
        }
        let pts: Vec<Point> = c
            .points
            .iter()
            .map(|&p| Point::new(p.x - origin.x, p.y - origin.y))
            .collect();
        figures.push((pts, true));
    }
    let fill_rule = match region.fill_rule {
        CadFillRule::NonZero => FillRule::NonZero,
        CadFillRule::EvenOdd => FillRule::EvenOdd,
    };
    let geometry = build_fill_geometry(&figures, fill_rule)?;
    let brush = build_gradient_brush(gradient, inherited_alpha, origin);
    Some(StaticGradientFill {
        item_index,
        region_index,
        world_bounds,
        geometry,
        brush,
    })
}

fn build_gradient_brush(
    gradient: &CadGradient,
    inherited_alpha: u8,
    origin: Vec3,
) -> Rc<dyn IBrush> {
    let plan = GradientPlan::from_cad_gradient(gradient, inherited_alpha);
    let stops: Vec<ImmutableGradientStop> = plan
        .colors
        .iter()
        .zip(plan.positions.iter())
        .map(|(&c, &pos)| ImmutableGradientStop::new(pos, argb_to_color(ensure_dark_bg_contrast(c))))
        .collect();
    let f = gradient.frame;
    let local_mat = Matrix::new(
        f.x.x,
        f.x.y,
        f.y.x,
        f.y.y,
        f.translation.x - origin.x,
        f.translation.y - origin.y,
    );
    let transform = Some(Rc::new(ImmutableTransform::new(local_mat)));
    let transform_origin = Some(RelativePoint::new(0.0, 0.0, RelativeUnit::Absolute));
    if plan.radial {
        let center = Some(RelativePoint::new(
            plan.start.x,
            plan.start.y,
            RelativeUnit::Absolute,
        ));
        let rad = Some(RelativeScalar::new(
            plan.radius.max(1e-6),
            RelativeUnit::Absolute,
        ));
        Rc::new(ImmutableRadialGradientBrush::new(
            &stops,
            1.0,
            transform,
            transform_origin,
            GradientSpreadMethod::Pad,
            center,
            center,
            rad,
            rad,
            None,
        ))
    } else {
        Rc::new(ImmutableLinearGradientBrush::new(
            &stops,
            1.0,
            transform,
            transform_origin,
            GradientSpreadMethod::Pad,
            Some(RelativePoint::new(
                plan.start.x,
                plan.start.y,
                RelativeUnit::Absolute,
            )),
            Some(RelativePoint::new(
                plan.end.x,
                plan.end.y,
                RelativeUnit::Absolute,
            )),
            None,
        ))
    }
}

fn try_axis_aligned_rect(contours: &[RenderContour], origin: Vec3) -> Option<Rect> {
    if contours.len() != 1 {
        return None;
    }
    let pts = &contours[0].points;
    let unique = if pts.len() == 4
        || (pts.len() == 5 && Vec3::distance(pts[0], pts[4]) <= 1e-6)
    {
        &pts[..4]
    } else {
        return None;
    };
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in unique {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    if !(w.is_finite() && h.is_finite()) || w <= 1e-9 || h <= 1e-9 {
        return None;
    }
    let eps = (w.max(h)) * 1e-5 + 1e-7;
    // Every vertex must lie on a corner of the AABB, and every edge must be axis-aligned.
    for i in 0..4 {
        let a = unique[i];
        let b = unique[(i + 1) % 4];
        let on_x = (a.x - min_x).abs() <= eps || (a.x - max_x).abs() <= eps;
        let on_y = (a.y - min_y).abs() <= eps || (a.y - max_y).abs() <= eps;
        if !(on_x && on_y) {
            return None;
        }
        let horiz = (a.y - b.y).abs() <= eps && (a.x - b.x).abs() > eps;
        let vert = (a.x - b.x).abs() <= eps && (a.y - b.y).abs() > eps;
        if !(horiz || vert) {
            return None;
        }
    }
    Some(Rect::new(min_x - origin.x, min_y - origin.y, w, h))
}

fn contours_bounds(contours: &[RenderContour]) -> Bounds2 {
    let mut b = Bounds2::EMPTY;
    for c in contours {
        for &p in &c.points {
            b = b.include(p);
        }
    }
    b
}

fn collect_item_clips(item: &RenderItem) -> Vec<RenderClip> {
    if !item.clips.is_empty() {
        item.clips
            .iter()
            .filter(|c| !c.bounds.is_empty())
            .cloned()
            .collect()
    } else if let Some(ref c) = item.clip
        && !c.bounds.is_empty()
    {
        vec![c.clone()]
    } else {
        Vec::new()
    }
}

fn hash_clip_chain(clips: &[RenderClip]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    clips.len().hash(&mut h);
    for c in clips {
        c.bounds.min_x.to_bits().hash(&mut h);
        c.bounds.min_y.to_bits().hash(&mut h);
        c.bounds.max_x.to_bits().hash(&mut h);
        c.bounds.max_y.to_bits().hash(&mut h);
        c.polygon.len().hash(&mut h);
        for p in &c.polygon {
            p.x.to_bits().hash(&mut h);
            p.y.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

fn is_rectangular_clip(clip: &RenderClip) -> bool {
    if clip.polygon.len() < 3 {
        return true;
    }
    let unique = if clip.polygon.len() == 4
        || (clip.polygon.len() == 5
            && Vec3::distance(clip.polygon[0], clip.polygon[4]) <= 1e-6)
    {
        &clip.polygon[..4]
    } else {
        return false;
    };
    let b = clip.bounds;
    let eps = b.width().max(b.height()) * 1e-4 + 1e-6;
    unique.iter().all(|p| {
        ((p.x - b.min_x).abs() <= eps || (p.x - b.max_x).abs() <= eps)
            && ((p.y - b.min_y).abs() <= eps || (p.y - b.max_y).abs() <= eps)
    })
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

fn build_fill_geometry(
    figures: &[(Vec<Point>, bool)],
    fill_rule: FillRule,
) -> Option<Ref<StreamGeometry>> {
    if figures.is_empty() {
        return None;
    }
    let geom = StreamGeometry::new();
    let mut has_any = false;
    {
        let mut gctx = geom.open();
        gctx.set_fill_rule(fill_rule);
        for (pts, _) in figures {
            if pts.len() < 3 {
                continue;
            }
            gctx.begin_figure(pts[0], true);
            for &pt in &pts[1..] {
                gctx.line_to(pt, true);
            }
            gctx.end_figure(true);
            has_any = true;
        }
    }
    if has_any { Some(geom) } else { None }
}

fn push_contour_world_figs(
    c: &RenderContour,
    origin: Vec3,
    argb: u32,
    dot_r: f64,
    figures: &mut Vec<StrokeFigure>,
    bounds: &mut Bounds2,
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
    let mut pts = Vec::with_capacity(c.points.len());
    for &p in &c.points {
        *bounds = bounds.include(p);
        pts.push(Point::new(p.x - origin.x, p.y - origin.y));
    }
    if pts.len() >= 2 {
        figures.push((pts, c.closed));
    }
}

#[allow(clippy::too_many_arguments)]
fn append_world_contour(
    c: &RenderContour,
    origin: Vec3,
    tile: (i32, i32),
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
    let (figures, bounds, count) = builders
        .entry((tile.0, tile.1, argb, width_key))
        .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, 0));
    let mut pts = Vec::with_capacity(c.points.len());
    for &p in &c.points {
        *bounds = bounds.include(p);
        pts.push(Point::new(p.x - origin.x, p.y - origin.y));
    }
    if pts.len() >= 2 {
        figures.push((pts, c.closed));
        *count += 1;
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

#[allow(clippy::too_many_arguments)]
fn draw_clipped_screen_region(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    contours: &[RenderContour],
    fill_rule: CadFillRule,
    fill_argb: u32,
    override_brush: Option<Rc<dyn IBrush>>,
    vp: Viewport,
    clip_bounds: (f64, f64, f64, f64),
) -> bool {
    if contours.is_empty() {
        return false;
    }
    let (cx0, cy0, cx1, cy1) = clip_bounds;
    let mut projected: Vec<Vec<(f64, f64)>> = Vec::with_capacity(contours.len());
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for c in contours {
        if c.points.len() < 3 {
            continue;
        }
        state.scratch_clip_buf_a.clear();
        state.scratch_clip_buf_a.reserve(c.points.len());
        for &pt in &c.points {
            let s = vp.world_to_screen(pt);
            if s.x.is_finite() && s.y.is_finite() {
                min_x = min_x.min(s.x);
                min_y = min_y.min(s.y);
                max_x = max_x.max(s.x);
                max_y = max_y.max(s.y);
                state.scratch_clip_buf_a.push((s.x, s.y));
            }
        }
        if state.scratch_clip_buf_a.len() >= 3 {
            projected.push(state.scratch_clip_buf_a.clone());
        }
    }
    if projected.is_empty() {
        return false;
    }

    let needs_clip = (max_x - min_x) > PROGPU_MAX_PATH_RASTER_EXTENT
        || (max_y - min_y) > PROGPU_MAX_PATH_RASTER_EXTENT;
    let mut has_fig = false;
    {
        let mut gctx = state.scratch_overlay_geom.reopen();
        gctx.set_fill_rule(match fill_rule {
            CadFillRule::NonZero => FillRule::NonZero,
            CadFillRule::EvenOdd => FillRule::EvenOdd,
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
        let brush = override_brush.unwrap_or_else(|| state.brush(fill_argb));
        let base: &Ref<Geometry> = state.scratch_overlay_geom.upcast_ref();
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
    draw_highlighted_rules: bool,
) -> usize {
    let is_selected = frame.selection.contains(&item.entity);
    let is_hover = frame.hover_highlight_id.as_ref() == Some(&item.entity);
    let base_argb = ensure_dark_bg_contrast(item.paint.argb);
    let mut runs_drawn = 0usize;

    if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
        let x_len = ct.x_axis.length().max(1e-6);
        let y_len = ct.y_axis.length().max(1e-6);
        // Unit screen basis vectors of text axes (Y flipped in screen coordinates)
        let ux_x = ct.x_axis.x / x_len;
        let ux_y = -ct.x_axis.y / x_len;
        let uy_x = -ct.y_axis.x / y_len;
        let uy_y = ct.y_axis.y / y_len;
        let x_to_y = x_len / y_len;
        let base_non_identity = (ux_x - 1.0).abs() > 1e-3
            || ux_y.abs() > 1e-3
            || uy_x.abs() > 1e-3
            || (uy_y - 1.0).abs() > 1e-3
            || (x_to_y - 1.0).abs() > 1e-3;

        for run in &layout.runs {
            if run.text.is_empty() {
                continue;
            }
            let font_px = run.style.height * y_len * vp.zoom;
            if !font_px.is_finite() || font_px < 1.4 {
                continue;
            }
            let draw_px = font_px.clamp(1.5, 256.0);
            let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
            let s = vp.world_to_screen(world_base);
            let run_argb = if is_selected || is_hover {
                stroke_argb
            } else {
                resolve_argb(run.style.argb, base_argb)
            };
            let wf = if run.style.width_factor.is_finite() && run.style.width_factor > 0.05 {
                run.style.width_factor
            } else {
                1.0
            };
            let ob_rad = if run.style.oblique_degrees.is_finite() {
                run.style.oblique_degrees.clamp(-85.0, 85.0).to_radians()
            } else {
                0.0
            };
            let needs_affine =
                base_non_identity || (wf - 1.0).abs() > 1e-3 || ob_rad.abs() > 1e-3;
            if needs_affine {
                let shear = -ob_rad.tan();
                let sx = wf * x_to_y;
                // Compose local text affine around screen baseline point `s`:
                // M_local = [sx, 0; shear, 1], M_basis = [ux_x, ux_y; uy_x, uy_y]
                let m11 = sx * ux_x;
                let m12 = sx * ux_y;
                let m21 = shear * ux_x + uy_x;
                let m22 = shear * ux_y + uy_y;
                let mat = Matrix::new(m11, m12, m21, m22, s.x, s.y);
                let pushed = context.push_transform(mat);
                state.draw_cached_cad_text(
                    context,
                    &run.text,
                    0.0,
                    -draw_px * 0.92,
                    draw_px,
                    run_argb,
                    run.style.bold,
                    run.style.italic,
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
                    run.style.bold,
                    run.style.italic,
                );
            }
            runs_drawn += 1;
        }
        // Static rules are folded into world-space StaticStrokeBatch; only redraw rules when
        // highlighted so selection/hover tints them cleanly in 1 batched geometry call.
        if draw_highlighted_rules && !layout.rules.is_empty() {
            let mut segs: Vec<ScreenSegment> = Vec::with_capacity(layout.rules.len());
            for rule in &layout.rules {
                let p0 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
                let p1 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
                if (p1.x - p0.x).hypot(p1.y - p0.y) >= 1.5 {
                    segs.push(((p0.x, p0.y), (p1.x, p1.y)));
                }
            }
            if !segs.is_empty() {
                state.draw_segments_batched(context, &segs, stroke_argb, 1.5, 0);
            }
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
                false,
                false,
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

/// Multiplies a local override color's alpha by the inherited item alpha (matching C# `RenderPaint.Resolve`).
#[inline]
fn resolve_argb(local: Option<u32>, inherited: u32) -> u32 {
    let Some(c) = local else {
        return inherited;
    };
    let lc = ensure_dark_bg_contrast(c);
    let la = (lc >> 24) & 0xFF;
    let ia = (inherited >> 24) & 0xFF;
    let a = ((la * ia + 127) / 255).min(255);
    (lc & 0x00FF_FFFF) | (a << 24)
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
