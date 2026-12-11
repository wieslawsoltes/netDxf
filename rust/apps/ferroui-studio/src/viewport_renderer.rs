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

use ferroui_base::media::imaging::Bitmap;
use ferroui_base::media::immutable::{
    ImmutableDashStyle, ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutablePen,
    ImmutableRadialGradientBrush, ImmutableSolidColorBrush, ImmutableTransform,
};
use ferroui_base::media::text_formatting::{GlyphInfo, TextShaper, TextShaperOptions};
use ferroui_base::media::{
    Color, DrawingContext, EdgeMode, FillRule, FontFamily, FontManager, FontStretch, FontStyle,
    FontWeight, Geometry, GlyphInfoList, GlyphRun, GlyphTypeface, GradientSpreadMethod, IBrush,
    IImmutableBrush, IPen, PenLineCap, PenLineJoin, RenderOptions, StreamGeometry, Typeface,
};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::utilities::ReadOnlyMemory;
use ferroui_base::{Matrix, Point, Rect, Ref, RelativePoint, RelativeScalar, RelativeUnit, Vector};
use ferroui_cad_controls::theme;
use netdxf_shadow::{Bounds2, ObjectId, Vec3};
use netdxf_shadow_geometry::{CadFillRule, CadGradient};
use netdxf_shadow_rendering::{
    GradientPlan, RenderClip, RenderContour, RenderItem, RenderRegion, RenderScene, Viewport,
};
use netdxf_shadow_rendering_progpu::{clip_polygon_to_rect_into, PROGPU_MAX_PATH_RASTER_EXTENT};
use netdxf_shadow_studio_ui::{ViewportFrameData, ViewportRenderStats};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::rc::Rc;
use std::time::Instant;

const MAX_BRUSH_CACHE: usize = 512;
const MAX_PEN_CACHE: usize = 1024;
const MAX_TEXT_BUCKETS: usize = 512;
const MAX_TEXT_ENTRIES_TOTAL: usize = 2048;
const MAX_IMAGE_CACHE: usize = 64;
const SPATIAL_GRID_THRESHOLD: usize = 512;
const WHOLE_SCENE_VISIBILITY_THRESHOLD: f64 = 0.40;
const CANONICAL_AFFINE_EM: f64 = 16.0;
/// Maximum logical screen area (px²) for a merged overview fill batch before falling back to
/// tight spatial `fill_tiles`. Keeps ProGPU's 4096×4096 path-atlas cache from thrashing/clearing
/// on sparse fills spread across a large drawing!
const MAX_WHOLE_FILL_SCREEN_AREA: f64 = 262_144.0;
/// Maximum density ratio (`union_area / sum(tile_areas)`) allowed to merge fills into a single
/// whole-scene overview path.
const MAX_WHOLE_FILL_SPARSITY_RATIO: f64 = 2.5;
/// Logical pixel height below which CAD text is culled completely.
const TEXT_SKIP_PX: f64 = 1.2;
/// Logical pixel height below which upright CAD text draws a fast analytic greeking bar instead
/// of rasterizing tiny unreadable sub-pixel glyphs.
const TEXT_GREEK_PX: f64 = 2.5;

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
    divisions: i32,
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
            let divisions = if scene.items.len() >= 8_192 { 8 } else { 4 };
            Self {
                enabled: true,
                divisions,
                min_x: b.min_x,
                min_y: b.min_y,
                inv_cell_w: f64::from(divisions) / w,
                inv_cell_h: f64::from(divisions) / h,
            }
        } else {
            Self {
                enabled: false,
                divisions: 1,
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
            (cx.floor() as i32).clamp(0, self.divisions - 1),
            (cy.floor() as i32).clamp(0, self.divisions - 1),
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

/// Rotated 4-vertex orthogonal solid rectangle drawn via `push_transform + fill_rectangle`,
/// bypassing ProGPU's 8×8 compute path-atlas rasterizer for rotated filled bars/rectangles.
struct StaticOrientedRect {
    local_rect: Rect,
    local_transform: Matrix,
    world_bounds: Bounds2,
    argb: u32,
}

/// Retained CAD raster image (`IMAGE` or `OLE2FRAME` raster preview) with affine quad mapping
/// in origin-centered local world space, optional clip geometry, and fade opacity.
struct StaticImageItem {
    file_name: String,
    /// Maps unit image space `[0..1] × [0..1]` (top-left origin) to local world coordinates.
    unit_to_local: Matrix,
    clip_geometry: Option<Ref<StreamGeometry>>,
    world_bounds: Bounds2,
    opacity: f64,
}

/// Retained CAD text rule (underline, overline, strikethrough, or stacked fraction bar) drawn
/// AFTER background masks alongside CAD text with its true rule thickness.
struct StaticTextRule {
    local_p0: Point,
    local_p1: Point,
    argb: u32,
    thickness_world: f64,
    world_bounds: Bounds2,
    entity: ObjectId,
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

/// Pre-shaped upright CAD text run in uniform `text_unit_scale` world space (kept for highlight
/// fallback and analytic greeking bars when zoomed far out).
struct StaticUprightTextRun {
    glyph_run: Rc<GlyphRun>,
    /// Text bounding box in `world_text_matrix` space for fast analytic greeking bars.
    text_local_rect: Rect,
    argb: u32,
    world_bounds: Bounds2,
    world_height: f64,
    entity: ObjectId,
}

/// Coalesced batch of upright CAD text runs sharing `(argb, typeface, quantized_em_bucket)`,
/// merged into ONE `Rc<GlyphRun>` via `GlyphInfoList::List` so Skia locks `text_blob_cache`
/// once per batch and ProGPU submits all matching glyphs in a single draw call!
struct StaticMergedUprightTextBatch {
    glyph_run: Rc<GlyphRun>,
    argb: u32,
    world_bounds: Bounds2,
    world_height: f64,
}

type MergedUprightKey = (u32, String, u8, i32);
struct MergedUprightBuilder {
    glyph_typeface: Rc<GlyphTypeface>,
    em_local: f64,
    world_height: f64,
    world_bounds: Bounds2,
    glyphs: Vec<GlyphInfo>,
}

/// Pre-shaped rotated/oblique/stretched CAD text run shaped once at `CANONICAL_AFFINE_EM`.
struct StaticAffineTextRun {
    glyph_run: Rc<GlyphRun>,
    world_base: Vec3,
    m11: f64,
    m12: f64,
    m21: f64,
    m22: f64,
    argb: u32,
    world_bounds: Bounds2,
    world_height: f64,
    entity: ObjectId,
}

enum CachedClip {
    Rect {
        local_rect: Rect,
    },
    Polygon {
        geometry: Ref<StreamGeometry>,
    },
}

type OversizedFillEntry = (StaticFillRegionRef, Option<Rc<dyn IBrush>>, Option<usize>);

struct StaticClipGroup {
    clips: Vec<CachedClip>,
    world_bounds: Bounds2,
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tiles: Vec<StaticFillTile>,
    stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    item_count: usize,
}

struct StaticSceneCache {
    key: StaticSceneKey,
    origin: Vec3,
    scene_bounds: Bounds2,
    grid_enabled: bool,
    text_unit_scale: f64,
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tiles: Vec<StaticFillTile>,
    whole_fill_batches: Vec<StaticFillTile>,
    stroke_batches: Vec<StaticStrokeBatch>,
    whole_stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    whole_dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    clip_groups: Vec<StaticClipGroup>,
    entity_index: HashMap<ObjectId, Vec<usize>>,
}

type FillTileBuildEntry = (Vec<(Vec<Point>, bool)>, Bounds2, Vec<StaticFillRegionRef>);
struct FinalizedLayerBuckets {
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tiles: Vec<StaticFillTile>,
    whole_fill_batches: Vec<StaticFillTile>,
    stroke_batches: Vec<StaticStrokeBatch>,
    whole_stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    whole_dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    item_count: usize,
}

#[derive(Default)]
struct LayerBucketAccumulator {
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_tile_builders: HashMap<FillTileKey, FillTileBuildEntry>,
    stroke_builders: WorldStrokeBucketMap,
    dashed_builders: DashedBucketMap,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tile_builders: HashMap<FillTileKey, FillTileBuildEntry>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_builders: HashMap<MergedUprightKey, MergedUprightBuilder>,
    affine_texts: Vec<StaticAffineTextRun>,
    item_count: usize,
}

impl LayerBucketAccumulator {
    fn finalize(mut self, build_whole_lod: bool, overview_decimate_eps: f64) -> FinalizedLayerBuckets {
        // Sort analytic rects, oriented rects, masks, dots, text rules, and upright text by ARGB for batch locality.
        self.analytic_rects.sort_by_key(|r| r.argb);
        self.oriented_rects.sort_by_key(|r| r.argb);
        self.mask_rects.sort_by_key(|r| r.argb);
        self.mask_oriented_rects.sort_by_key(|r| r.argb);
        self.dots.sort_by_key(|d| d.argb);
        self.text_rules.sort_by_key(|r| r.argb);
        self.upright_texts.sort_by_key(|t| t.argb);

        // Track tile area sums per (argb, rule_tag) so sparse fills spread across a large drawing
        // stay in tight spatial `fill_tiles` instead of creating a huge mostly-empty union AABB
        // that thrashes ProGPU's 4096×4096 path-atlas cache!
        type WholeFillAcc = (Vec<(Vec<Point>, bool)>, Bounds2, Vec<StaticFillRegionRef>, f64, usize);
        let mut whole_fill_builders: HashMap<(u32, u8), WholeFillAcc> = HashMap::new();
        let mut fill_tiles = Vec::with_capacity(self.fill_tile_builders.len());
        for ((_, _, argb, rule_tag), (figures, world_bounds, regions)) in self.fill_tile_builders {
            let fill_rule = if rule_tag == 1 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            };
            if build_whole_lod {
                let wf = whole_fill_builders
                    .entry((argb, rule_tag))
                    .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, Vec::new(), 0.0, 0));
                wf.0.extend(figures.iter().cloned());
                wf.1 = if wf.1.is_empty() {
                    world_bounds
                } else {
                    wf.1.union(world_bounds)
                };
                wf.2.extend(regions.iter().copied());
                wf.3 += world_bounds.width().max(0.0) * world_bounds.height().max(0.0);
                wf.4 += 1;
            }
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

        let all_whole_fills_dense = !whole_fill_builders.is_empty()
            && whole_fill_builders.values().all(|(_, wb, _, tile_area_sum, count)| {
                if *count <= 1 {
                    return true;
                }
                let union_area = wb.width().max(0.0) * wb.height().max(0.0);
                union_area <= tile_area_sum.max(1e-9) * MAX_WHOLE_FILL_SPARSITY_RATIO
            });
        let mut whole_fill_batches = Vec::new();
        if all_whole_fills_dense {
            whole_fill_batches.reserve(whole_fill_builders.len());
            for ((argb, rule_tag), (figures, world_bounds, regions, _, _)) in whole_fill_builders {
                let fill_rule = if rule_tag == 1 {
                    FillRule::NonZero
                } else {
                    FillRule::EvenOdd
                };
                if let Some(geometry) = build_fill_geometry(&figures, fill_rule) {
                    whole_fill_batches.push(StaticFillTile {
                        argb,
                        world_bounds,
                        geometry,
                        regions,
                    });
                }
            }
            whole_fill_batches.sort_by_key(|t| t.argb);
        }

        let mut mask_tiles = Vec::with_capacity(self.mask_tile_builders.len());
        for ((_, _, argb, rule_tag), (figures, world_bounds, regions)) in self.mask_tile_builders {
            let fill_rule = if rule_tag == 1 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            };
            if let Some(geometry) = build_fill_geometry(&figures, fill_rule) {
                mask_tiles.push(StaticFillTile {
                    argb,
                    world_bounds,
                    geometry,
                    regions,
                });
            }
        }

        let mut whole_stroke_builders: HashMap<(u32, u32), (Vec<StrokeFigure>, Bounds2, usize)> =
            HashMap::new();
        let mut stroke_batches = Vec::with_capacity(self.stroke_builders.len());
        for ((_, _, argb, w_key), (figures, bounds, item_count)) in self.stroke_builders {
            if build_whole_lod {
                let ws = whole_stroke_builders
                    .entry((argb, w_key))
                    .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, 0));
                if overview_decimate_eps > 0.0 {
                    decimate_overview_figures_into(&figures, overview_decimate_eps, &mut ws.0);
                } else {
                    ws.0.extend(figures.iter().cloned());
                }
                ws.1 = if ws.1.is_empty() {
                    bounds
                } else {
                    ws.1.union(bounds)
                };
                ws.2 += item_count;
            }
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

        let mut whole_stroke_batches = Vec::with_capacity(whole_stroke_builders.len());
        for ((argb, w_key), (figures, bounds, item_count)) in whole_stroke_builders {
            if let Some(geometry) = build_stroke_geometry(&figures) {
                whole_stroke_batches.push(StaticStrokeBatch {
                    argb,
                    screen_width: f64::from(w_key) * 0.1,
                    geometry,
                    bounds,
                    item_count,
                });
            }
        }
        whole_stroke_batches.sort_by_key(|b| (b.argb, (b.screen_width * 10.0) as u32));

        let mut whole_dashed_builders: HashMap<(u32, u32, u32), DashedBucketVal> = HashMap::new();
        let mut dashed_batches = Vec::with_capacity(self.dashed_builders.len());
        for (
            (_, _, argb, w_key, p_bucket),
            (dashed_figs, solid_figs, min_period_world, bounds, item_count),
        ) in self.dashed_builders
        {
            if build_whole_lod {
                let wd = whole_dashed_builders
                    .entry((argb, w_key, p_bucket))
                    .or_insert_with(|| (Vec::new(), Vec::new(), f64::INFINITY, Bounds2::EMPTY, 0));
                if overview_decimate_eps > 0.0 {
                    decimate_overview_figures_into(&dashed_figs, overview_decimate_eps, &mut wd.0);
                    decimate_overview_figures_into(&solid_figs, overview_decimate_eps, &mut wd.1);
                } else {
                    wd.0.extend(dashed_figs.iter().cloned());
                    wd.1.extend(solid_figs.iter().cloned());
                }
                wd.2 = wd.2.min(min_period_world);
                wd.3 = if wd.3.is_empty() {
                    bounds
                } else {
                    wd.3.union(bounds)
                };
                wd.4 += item_count;
            }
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

        let mut whole_dashed_batches = Vec::with_capacity(whole_dashed_builders.len());
        for (
            (argb, w_key, _),
            (dashed_figs, solid_figs, min_period_world, bounds, item_count),
        ) in whole_dashed_builders
        {
            if let (Some(dashed_geometry), Some(solid_geometry)) = (
                build_stroke_geometry(&dashed_figs),
                build_stroke_geometry(&solid_figs),
            ) {
                whole_dashed_batches.push(StaticDashedBatch {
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

        let mut merged_upright_batches = Vec::with_capacity(self.merged_upright_builders.len());
        for ((argb, _, _, _), b) in self.merged_upright_builders {
            if b.glyphs.is_empty() {
                continue;
            }
            let glyph_run = GlyphRun::new(
                b.glyph_typeface,
                b.em_local,
                ReadOnlyMemory::empty(),
                GlyphInfoList::from(b.glyphs),
                Some(Point::new(0.0, 0.0)),
                0,
            );
            merged_upright_batches.push(StaticMergedUprightTextBatch {
                glyph_run,
                argb,
                world_bounds: b.world_bounds,
                world_height: b.world_height,
            });
        }
        merged_upright_batches.sort_by_key(|b| b.argb);

        FinalizedLayerBuckets {
            images: self.images,
            analytic_rects: self.analytic_rects,
            oriented_rects: self.oriented_rects,
            gradient_fills: self.gradient_fills,
            fill_tiles,
            whole_fill_batches,
            stroke_batches,
            whole_stroke_batches,
            dashed_batches,
            whole_dashed_batches,
            mask_rects: self.mask_rects,
            mask_oriented_rects: self.mask_oriented_rects,
            mask_tiles,
            dots: self.dots,
            text_rules: self.text_rules,
            upright_texts: self.upright_texts,
            merged_upright_batches,
            affine_texts: self.affine_texts,
            item_count: self.item_count,
        }
    }
}

/// Persistent per-viewport renderer state holding cached GPU-ready geometries, brushes, pens,
/// pre-shaped `GlyphRun`s, decoded raster bitmaps, reusable overlay scratch buffers, and telemetry.
pub struct ViewportRendererState {
    brushes: HashMap<u32, Rc<dyn IBrush>>,
    imm_brushes: HashMap<u32, Rc<dyn IImmutableBrush>>,
    pens: HashMap<(u32, u64, u8, bool), Rc<dyn IPen>>,
    dash_styles: HashMap<u8, Rc<ImmutableDashStyle>>,
    /// Color-independent two-level pre-shaped GlyphRun cache keyed by `(size_tenths, style_bits)` -> `&str`!
    glyph_cache: HashMap<(u32, u8), HashMap<String, Rc<GlyphRun>>>,
    glyph_cache_entries: usize,
    ui_typefaces: [Typeface; 4],
    mono_typeface: Typeface,
    ui_glyph_typefaces: [Option<Rc<GlyphTypeface>>; 4],
    mono_glyph_typeface: Option<Rc<GlyphTypeface>>,
    font_glyph_typefaces: HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
    glyph_typefaces_resolved: bool,
    image_cache: HashMap<String, Option<Rc<Bitmap>>>,
    static_cache: Option<StaticSceneCache>,
    // Reusable scratch StreamGeometries & grid coordinate buffers for zero per-frame allocations
    scratch_overlay_geom: Ref<StreamGeometry>,
    scratch_overlay_geom2: Ref<StreamGeometry>,
    scratch_clip_buf_a: Vec<(f64, f64)>,
    scratch_clip_buf_b: Vec<(f64, f64)>,
    scratch_grid_minor_x: Vec<f64>,
    scratch_grid_minor_y: Vec<f64>,
    scratch_grid_major_x: Vec<f64>,
    scratch_grid_major_y: Vec<f64>,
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
            glyph_cache: HashMap::new(),
            glyph_cache_entries: 0,
            ui_typefaces,
            mono_typeface: theme::mono_typeface(),
            ui_glyph_typefaces: [None, None, None, None],
            mono_glyph_typeface: None,
            font_glyph_typefaces: HashMap::new(),
            glyph_typefaces_resolved: false,
            image_cache: HashMap::new(),
            static_cache: None,
            scratch_overlay_geom: StreamGeometry::new(),
            scratch_overlay_geom2: StreamGeometry::new(),
            scratch_clip_buf_a: Vec::new(),
            scratch_clip_buf_b: Vec::new(),
            scratch_grid_minor_x: Vec::new(),
            scratch_grid_minor_y: Vec::new(),
            scratch_grid_major_x: Vec::new(),
            scratch_grid_major_y: Vec::new(),
            stats: ViewportRenderStats::default(),
        }
    }

    fn ensure_glyph_typefaces(&mut self) {
        if self.glyph_typefaces_resolved {
            return;
        }
        let fm = FontManager::current();
        for (i, tf) in self.ui_typefaces.iter().enumerate() {
            self.ui_glyph_typefaces[i] = fm.try_get_glyph_typeface(tf);
        }
        self.mono_glyph_typeface = fm.try_get_glyph_typeface(&self.mono_typeface);
        self.glyph_typefaces_resolved = true;
    }

    fn resolve_image_bitmap(&mut self, file_name: &str) -> Option<Rc<Bitmap>> {
        if let Some(cached) = self.image_cache.get(file_name) {
            return cached.clone();
        }
        if self.image_cache.len() >= MAX_IMAGE_CACHE {
            self.image_cache.clear();
        }
        let loaded = load_cad_bitmap(file_name).map(Rc::new);
        self.image_cache.insert(file_name.to_string(), loaded.clone());
        loaded
    }

    pub fn stats(&self) -> ViewportRenderStats {
        self.stats
    }

    pub fn clear_caches(&mut self) {
        self.static_cache = None;
        self.glyph_cache.clear();
        self.glyph_cache_entries = 0;
        self.font_glyph_typefaces.clear();
        self.image_cache.clear();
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
        self.dashed_pen_styled(argb, thickness, 0, thickness <= 1.25)
    }

    pub fn dashed_pen(&mut self, argb: u32, thickness: f64, dash_id: u8) -> Rc<dyn IPen> {
        self.dashed_pen_styled(argb, thickness, dash_id, thickness <= 1.25)
    }

    fn cad_world_pen(&mut self, argb: u32, screen_width: f64, world_thickness: f64) -> Rc<dyn IPen> {
        self.dashed_pen_styled(argb, world_thickness, 0, screen_width <= 1.25)
    }

    fn dashed_pen_styled(
        &mut self,
        argb: u32,
        thickness: f64,
        dash_id: u8,
        hairline: bool,
    ) -> Rc<dyn IPen> {
        let clamped = if thickness.is_finite() {
            thickness.max(1e-6)
        } else {
            1.0
        };
        let key_bits = (clamped * 2048.0).round().max(1.0) as u64;
        if let Some(p) = self.pens.get(&(argb, key_bits, dash_id, hairline)) {
            return Rc::clone(p);
        }
        if self.pens.len() >= MAX_PEN_CACHE {
            self.pens.clear();
        }
        let brush = self.imm_brush(argb);
        let dash = self.dash_style(dash_id);
        let (cap, join) = if hairline {
            (PenLineCap::Flat, PenLineJoin::Bevel)
        } else {
            (PenLineCap::Round, PenLineJoin::Round)
        };
        let p: Rc<dyn IPen> = Rc::new(ImmutablePen::new(Some(brush), clamped, dash, cap, join, 10.0));
        self.pens
            .insert((argb, key_bits, dash_id, hairline), Rc::clone(&p));
        p
    }

    /// Zero-allocation cached monospace HUD/overlay label draw (pre-shaped `Rc<GlyphRun>`,
    /// zero per-frame HarfBuzz shaping!).
    pub fn draw_cached_mono_label(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
    ) {
        self.draw_cached_glyph_run_styled(context, text, x, y, size, argb, 0b100);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cached_glyph_run_styled(
        &mut self,
        context: &mut DrawingContext,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        argb: u32,
        style_bits: u8,
    ) {
        if text.is_empty() {
            return;
        }
        let size_tenths = (size * 10.0).round().clamp(15.0, 2560.0) as u32;
        let bucket_key = (size_tenths, style_bits);
        let brush = self.brush(argb);
        if let Some(bucket) = self.glyph_cache.get(&bucket_key)
            && let Some(gr) = bucket.get(text)
        {
            let tok = context.push_transform(Matrix::create_translation(x, y));
            context.draw_glyph_run(Some(&brush), gr);
            context.pop(tok);
            return;
        }
        self.ensure_glyph_typefaces();
        let gt_opt = if (style_bits & 0b100) != 0 {
            self.mono_glyph_typeface.clone()
        } else {
            self.ui_glyph_typefaces[(style_bits & 0b11) as usize].clone()
        };
        let Some(gt) = gt_opt else {
            return;
        };
        if self.glyph_cache_entries >= MAX_TEXT_ENTRIES_TOTAL
            || self.glyph_cache.len() >= MAX_TEXT_BUCKETS
        {
            self.glyph_cache.clear();
            self.glyph_cache_entries = 0;
        }
        let em = f64::from(size_tenths) * 0.1;
        let shaped = TextShaper::current().shape_str(
            text,
            &TextShaperOptions::with_all(gt.clone(), em, 0, None, 0.0, 0.0, None),
        );
        let gr = GlyphRun::new(
            gt,
            em,
            shaped.text().clone(),
            GlyphInfoList::ShapedBuffer(shaped),
            None,
            0,
        );
        let tok = context.push_transform(Matrix::create_translation(x, y));
        context.draw_glyph_run(Some(&brush), &gr);
        context.pop(tok);
        self.glyph_cache
            .entry(bucket_key)
            .or_default()
            .insert(text.to_string(), gr);
        self.glyph_cache_entries += 1;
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

    /// Draws the engineering grid and world origin axes using axis-aligned 1px analytic
    /// `fill_rectangle` calls grouped by color — coalesces directly into 1 ProGPU analytic quad
    /// draw call with ZERO `StreamGeometry::reopen()` or stroke tessellation on pan/zoom!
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

        let step_px = step * vp.zoom;
        let fx0 = (min_x / step).floor();
        let fx1 = (max_x / step).ceil();
        let fy0 = (min_y / step).floor();
        let fy1 = (max_y / step).ceil();
        let has_x = fx0.is_finite() && fx1.is_finite() && (fx1 - fx0) >= 0.0 && (fx1 - fx0) < 400.0;
        let has_y = fy0.is_finite() && fy1.is_finite() && (fy1 - fy0) >= 0.0 && (fy1 - fy0) < 400.0;

        // Collect minor & major grid line coordinates in a SINGLE pass into reusable scratch Vecs
        self.scratch_grid_minor_x.clear();
        self.scratch_grid_major_x.clear();
        self.scratch_grid_minor_y.clear();
        self.scratch_grid_major_y.clear();

        if has_x {
            let ix0 = fx0 as i64;
            let ix1 = fx1 as i64;
            if ix0 <= ix1 && ix1.saturating_sub(ix0) < 400 {
                let mut sx = vp.world_to_screen(Vec3::xy((ix0 as f64) * step, 0.0)).x;
                for ix in ix0..=ix1 {
                    let snapped = sx.floor();
                    if ix % 5 == 0 {
                        self.scratch_grid_major_x.push(snapped);
                    } else {
                        self.scratch_grid_minor_x.push(snapped);
                    }
                    sx += step_px;
                }
            }
        }
        if has_y {
            let iy0 = fy0 as i64;
            let iy1 = fy1 as i64;
            if iy0 <= iy1 && iy1.saturating_sub(iy0) < 400 {
                let mut sy = vp.world_to_screen(Vec3::xy(0.0, (iy0 as f64) * step)).y;
                for iy in iy0..=iy1 {
                    let snapped = sy.floor();
                    if iy % 5 == 0 {
                        self.scratch_grid_major_y.push(snapped);
                    } else {
                        self.scratch_grid_minor_y.push(snapped);
                    }
                    sy -= step_px;
                }
            }
        }

        let minor_brush = self.brush(0xFF29_313B);
        let major_brush = self.brush(0xFF33_3E49);

        // Aliased edge mode for integer-aligned 1px grid lines -> Skia hits fast aliased blitter!
        let pushed_aliased = context.push_render_options(RenderOptions {
            edge_mode: EdgeMode::Aliased,
            ..RenderOptions::default()
        });
        for &sx in &self.scratch_grid_minor_x {
            context.fill_rectangle(&minor_brush, Rect::new(sx, 0.0, 1.0, h), 0.0);
        }
        for &sy in &self.scratch_grid_minor_y {
            context.fill_rectangle(&minor_brush, Rect::new(0.0, sy, w, 1.0), 0.0);
        }
        for &sx in &self.scratch_grid_major_x {
            context.fill_rectangle(&major_brush, Rect::new(sx, 0.0, 1.0, h), 0.0);
        }
        for &sy in &self.scratch_grid_major_y {
            context.fill_rectangle(&major_brush, Rect::new(0.0, sy, w, 1.0), 0.0);
        }
        context.pop(pushed_aliased);

        // Pass 3: World origin X (`#72404B`) and Y (`#386356`) axes as crisp 1.25px analytic bars
        let origin = vp.world_to_screen(Vec3::ZERO);
        if origin.y >= 0.0 && origin.y <= h {
            let x_axis = self.brush(0xFF72_404B);
            context.fill_rectangle(&x_axis, Rect::new(0.0, origin.y - 0.625, w, 1.25), 0.0);
        }
        if origin.x >= 0.0 && origin.x <= w {
            let y_axis = self.brush(0xFF38_6356);
            context.fill_rectangle(&y_axis, Rect::new(origin.x - 0.625, 0.0, 1.25, h), 0.0);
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
            self.ensure_glyph_typefaces();
            let key = StaticSceneKey {
                document_id: scene.document_id.clone(),
                revision: scene.revision,
                layout: scene.layout.clone(),
                show_lwt,
                item_count: scene.items.len(),
            };
            self.static_cache = Some(build_static_scene_cache(
                key,
                scene,
                show_lwt,
                &self.ui_glyph_typefaces,
                &mut self.font_glyph_typefaces,
            ));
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
        let use_whole_lod = !cache.grid_enabled
            || scene_visibility_ratio(cache.scene_bounds, visible_world)
                >= WHOLE_SCENE_VISIBILITY_THRESHOLD;
        let has_highlights = !frame.selection.is_empty()
            || frame.hover_highlight_id.is_some()
            || !frame.diff_added.is_empty()
            || !frame.diff_changed.is_empty()
            || !frame.diff_removed.is_empty();

        // 1. Retained World-Space Unclipped Pass (single Matrix transform — ZERO vertex projection!)
        if vp.zoom.is_finite() && vp.zoom > 1e-9 {
            let world_matrix = world_local_to_screen_matrix(vp, cache.origin);
            let pushed_world = context.push_transform(world_matrix);

            // 1a0. Raster images (`IMAGE` / `OLE2FRAME` previews) drawn behind vectors
            draw_static_images(self, context, &cache.images, visible_world, &mut visible_items_est);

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
            for or in &cache.oriented_rects {
                if !bounds_intersects(or.world_bounds, visible_world) {
                    continue;
                }
                if last_rect_argb != Some(or.argb) {
                    last_rect_brush = Some(self.brush(or.argb));
                    last_rect_argb = Some(or.argb);
                }
                if let Some(ref brush) = last_rect_brush {
                    let pushed = context.push_transform(or.local_transform);
                    context.fill_rectangle(brush, or.local_rect, 0.0);
                    context.pop(pushed);
                    fill_batches_drawn += 1;
                    visible_items_est += 1;
                }
            }

            // 1b. Gradient fills (oversized > 3600px collected for viewport-clipped fallback)
            let mut oversized_fills: Vec<OversizedFillEntry> = Vec::new();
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
                        None,
                    ));
                    continue;
                }
                let base: &Ref<Geometry> = gf.geometry.upcast_ref();
                context.draw_geometry(Some(&gf.brush), None, base);
                fill_batches_drawn += 1;
                visible_items_est += 1;
            }

            // 1c. Dual-LOD filled regions: dense merged overview batches when zoomed out AND
            //     compact on screen (`sw * sh <= MAX_WHOLE_FILL_SCREEN_AREA`), otherwise tight
            //     spatial `fill_tiles` so ProGPU's 4096×4096 path-atlas cache never thrashes!
            let active_fill_tiles = if use_whole_lod && !cache.whole_fill_batches.is_empty() {
                let all_fit = cache.whole_fill_batches.iter().all(|t| {
                    let sw = t.world_bounds.width() * vp.zoom;
                    let sh = t.world_bounds.height() * vp.zoom;
                    sw <= PROGPU_MAX_PATH_RASTER_EXTENT
                        && sh <= PROGPU_MAX_PATH_RASTER_EXTENT
                        && (sw * sh) <= MAX_WHOLE_FILL_SCREEN_AREA
                });
                if all_fit {
                    &cache.whole_fill_batches
                } else {
                    &cache.fill_tiles
                }
            } else {
                &cache.fill_tiles
            };
            for tile in active_fill_tiles {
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
                            oversized_fills.push((rref, None, None));
                        }
                    }
                }
            }

            // 1d. Dual-LOD static stroke batches (decimated overview when zoomed out, full-res tiles when zoomed in!)
            let active_strokes = if use_whole_lod && !cache.whole_stroke_batches.is_empty() {
                &cache.whole_stroke_batches
            } else {
                &cache.stroke_batches
            };
            for batch in active_strokes {
                if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                    continue;
                }
                let world_thickness = batch.screen_width / vp.zoom;
                let pen = self.cad_world_pen(batch.argb, batch.screen_width, world_thickness);
                let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                stroke_batches_drawn += 1;
                visible_items_est += batch.item_count;
            }

            // 1e. Dual-LOD pre-compiled world-space dashed stroke batches
            let active_dashed = if use_whole_lod && !cache.whole_dashed_batches.is_empty() {
                &cache.whole_dashed_batches
            } else {
                &cache.dashed_batches
            };
            for batch in active_dashed {
                if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                    continue;
                }
                let world_thickness = batch.screen_width / vp.zoom;
                let pen = self.cad_world_pen(batch.argb, batch.screen_width, world_thickness);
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

            // 1e2. Background masks (Wipeout / MText masks) drawn AFTER strokes so they properly
            // occlude underlying geometry while staying behind CAD text & text rules!
            let mut last_mask_argb: Option<u32> = None;
            let mut last_mask_brush: Option<Rc<dyn IBrush>> = None;
            for mr in &cache.mask_rects {
                if !bounds_intersects(mr.world_bounds, visible_world) {
                    continue;
                }
                if last_mask_argb != Some(mr.argb) {
                    last_mask_brush = Some(self.brush(mr.argb));
                    last_mask_argb = Some(mr.argb);
                }
                if let Some(ref brush) = last_mask_brush {
                    context.fill_rectangle(brush, mr.local_rect, 0.0);
                    fill_batches_drawn += 1;
                }
            }
            for mor in &cache.mask_oriented_rects {
                if !bounds_intersects(mor.world_bounds, visible_world) {
                    continue;
                }
                if last_mask_argb != Some(mor.argb) {
                    last_mask_brush = Some(self.brush(mor.argb));
                    last_mask_argb = Some(mor.argb);
                }
                if let Some(ref brush) = last_mask_brush {
                    let pushed = context.push_transform(mor.local_transform);
                    context.fill_rectangle(brush, mor.local_rect, 0.0);
                    context.pop(pushed);
                    fill_batches_drawn += 1;
                }
            }
            for tile in &cache.mask_tiles {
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
                            oversized_fills.push((rref, None, None));
                        }
                    }
                }
            }

            // 1e3. Unclipped CAD text rules (underline/overline/fraction bar) drawn AFTER masks
            // so MText background masks never cover their own text decorations!
            if !cache.text_rules.is_empty() {
                draw_static_text_rules(
                    self,
                    context,
                    &cache.text_rules,
                    frame,
                    vp,
                    visible_world,
                    has_highlights,
                );
            }

            // 1f. Retained Paper-Space / XCLIP Viewport Groups (each clip pushed ONCE per group!)
            for (g_idx, group) in cache.clip_groups.iter().enumerate() {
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

                draw_static_images(self, context, &group.images, visible_world, &mut visible_items_est);

                for ar in &group.analytic_rects {
                    if !bounds_intersects(ar.world_bounds, visible_world) {
                        continue;
                    }
                    let brush = self.brush(ar.argb);
                    context.fill_rectangle(&brush, ar.local_rect, 0.0);
                    fill_batches_drawn += 1;
                }
                for or in &group.oriented_rects {
                    if !bounds_intersects(or.world_bounds, visible_world) {
                        continue;
                    }
                    let brush = self.brush(or.argb);
                    let pushed = context.push_transform(or.local_transform);
                    context.fill_rectangle(&brush, or.local_rect, 0.0);
                    context.pop(pushed);
                    fill_batches_drawn += 1;
                }
                for gf in &group.gradient_fills {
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
                            Some(g_idx),
                        ));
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
                                oversized_fills.push((rref, None, Some(g_idx)));
                            }
                        }
                    }
                }
                for batch in &group.stroke_batches {
                    if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                        continue;
                    }
                    let pen = self.cad_world_pen(
                        batch.argb,
                        batch.screen_width,
                        batch.screen_width / vp.zoom,
                    );
                    let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
                for batch in &group.dashed_batches {
                    if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                        continue;
                    }
                    let pen = self.cad_world_pen(
                        batch.argb,
                        batch.screen_width,
                        batch.screen_width / vp.zoom,
                    );
                    let geom = if batch.min_period_world * vp.zoom >= 2.5 {
                        &batch.dashed_geometry
                    } else {
                        &batch.solid_geometry
                    };
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    context.draw_geometry(None, Some(&pen), base);
                    stroke_batches_drawn += 1;
                }
                for mr in &group.mask_rects {
                    if !bounds_intersects(mr.world_bounds, visible_world) {
                        continue;
                    }
                    let brush = self.brush(mr.argb);
                    context.fill_rectangle(&brush, mr.local_rect, 0.0);
                    fill_batches_drawn += 1;
                }
                for mor in &group.mask_oriented_rects {
                    if !bounds_intersects(mor.world_bounds, visible_world) {
                        continue;
                    }
                    let brush = self.brush(mor.argb);
                    let pushed = context.push_transform(mor.local_transform);
                    context.fill_rectangle(&brush, mor.local_rect, 0.0);
                    context.pop(pushed);
                    fill_batches_drawn += 1;
                }
                for tile in &group.mask_tiles {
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
                                oversized_fills.push((rref, None, Some(g_idx)));
                            }
                        }
                    }
                }
                if !group.text_rules.is_empty() {
                    draw_static_text_rules(
                        self,
                        context,
                        &group.text_rules,
                        frame,
                        vp,
                        visible_world,
                        false,
                    );
                }
                visible_items_est += group.item_count;

                for tok in pushed_clips.into_iter().rev() {
                    context.pop(tok);
                }
            }

            context.pop(pushed_world);

            // 1g. Oversized fills (> 3600px on screen) clipped cleanly in screen space (zero alloc!),
            //     preserving any enclosing paper-space / XCLIP clip chain!
            let world_matrix_inv = world_local_to_screen_matrix_inv(world_matrix);
            for (rref, grad_brush, clip_group_idx) in oversized_fills {
                let mut clip_tokens = Vec::new();
                if let Some(g_idx) = clip_group_idx
                    && let Some(group) = cache.clip_groups.get(g_idx)
                {
                    clip_tokens.push(context.push_transform(world_matrix));
                    for clip in &group.clips {
                        match clip {
                            CachedClip::Rect { local_rect, .. } => {
                                clip_tokens.push(context.push_clip(*local_rect));
                            }
                            CachedClip::Polygon { geometry, .. } => {
                                let base: &Ref<Geometry> = geometry.upcast_ref();
                                clip_tokens.push(context.push_geometry_clip(base));
                            }
                        }
                    }
                    clip_tokens.push(context.push_transform(world_matrix_inv));
                }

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

                for tok in clip_tokens.into_iter().rev() {
                    context.pop(tok);
                }
            }

            // 2. Clipped-group screen dots & pre-shaped GlyphRun text under exact world clip chain
            //    (supports rectangular, polygonal, AND inverted EvenOdd clips!)
            for group in &cache.clip_groups {
                if !bounds_intersects(group.world_bounds, visible_world) {
                    continue;
                }
                if group.dots.is_empty()
                    && group.upright_texts.is_empty()
                    && group.affine_texts.is_empty()
                {
                    continue;
                }
                let mut pushed_tokens = Vec::with_capacity(group.clips.len() + 2);
                pushed_tokens.push(context.push_transform(world_matrix));
                for clip in &group.clips {
                    match clip {
                        CachedClip::Rect { local_rect, .. } => {
                            pushed_tokens.push(context.push_clip(*local_rect));
                        }
                        CachedClip::Polygon { geometry, .. } => {
                            let base: &Ref<Geometry> = geometry.upcast_ref();
                            pushed_tokens.push(context.push_geometry_clip(base));
                        }
                    }
                }
                pushed_tokens.push(context.push_transform(world_matrix_inv));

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
                text_runs_drawn += draw_preshaped_text_group(
                    self,
                    context,
                    &group.upright_texts,
                    &group.merged_upright_batches,
                    &group.affine_texts,
                    cache.origin,
                    cache.text_unit_scale,
                    frame,
                    vp,
                    visible_world,
                    false,
                );
                for tok in pushed_tokens.into_iter().rev() {
                    context.pop(tok);
                }
            }
        }

        // 3. Selection / Hover / Diff Highlight Overlay Pass (keeps StaticSceneCache 100% warm,
        //    uses HashSet + reused scratch_overlay_geom -> zero StreamGeometry::new() churn!)
        let mut screen_dots: Vec<(f64, f64, f64, u32)> = Vec::new();
        if has_highlights {
            let mut hi_buckets: StrokeBucketMap = BTreeMap::new();
            let mut visited: HashSet<usize> = HashSet::new();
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
                        visited.insert(idx);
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
                if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
                    for rule in &layout.rules {
                        let p0 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
                        let p1 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
                        if (p1.x - p0.x).hypot(p1.y - p0.y) >= 1.5 {
                            hi_buckets
                                .entry((argb, 15))
                                .or_default()
                                .push((vec![Point::new(p0.x, p0.y), Point::new(p1.x, p1.y)], false));
                        }
                    }
                }
            }
            for ((argb, w_key), figures) in hi_buckets {
                if write_figures_into_geom(&self.scratch_overlay_geom, &figures) {
                    let pen = self.pen(argb, f64::from(w_key) * 0.1);
                    let base: &Ref<Geometry> = self.scratch_overlay_geom.upcast_ref();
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

        // 5. Unclipped Pre-Shaped World-Space CAD Text Pass:
        //    - Coalesced upright text batches drawn under ONE `world_text_matrix` -> ~4 draw calls
        //      instead of ~100, 0 HarfBuzz shaping on pan/zoom, and 100% Skia SKTextBlob cache hits!
        //    - Affine text drawn from pre-shaped canonical `Rc<GlyphRun>` -> 0 shaping on pan/zoom!
        let unclipped_runs = draw_preshaped_text_group(
            self,
            context,
            &cache.upright_texts,
            &cache.merged_upright_batches,
            &cache.affine_texts,
            cache.origin,
            cache.text_unit_scale,
            frame,
            vp,
            visible_world,
            has_highlights,
        );
        text_runs_drawn += unclipped_runs;
        visible_items_est += unclipped_runs;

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

fn compute_scene_text_unit_scale(scene: &RenderScene) -> f64 {
    let mut heights: Vec<f64> = Vec::new();
    for item in &scene.items {
        if let Some(ref ct) = item.cad_text {
            let h = ct.height * ct.y_axis.length().max(1e-6);
            if h.is_finite() && h > 1e-6 {
                heights.push(h);
            }
        } else if item.text.is_some() && !item.bounds.is_empty() && item.bounds.height() > 1e-6 {
            heights.push(item.bounds.height());
        }
    }
    if heights.is_empty() {
        return 1.0;
    }
    heights.sort_by(f64::total_cmp);
    let median = heights[heights.len() / 2].max(1e-6);
    (16.0 / median).clamp(1e-5, 1e5)
}

fn resolve_cad_glyph_typeface(
    font_family: &str,
    bold: bool,
    italic: bool,
    ui_glyph_typefaces: &[Option<Rc<GlyphTypeface>>; 4],
    font_cache: &mut HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
) -> Option<(Rc<GlyphTypeface>, String, u8)> {
    let style_idx = (((bold as usize) << 1) | (italic as usize)).min(3);
    let style_u8 = style_idx as u8;
    let trimmed = font_family.trim();
    if !trimmed.is_empty() {
        let lower = trimmed.to_ascii_lowercase();
        let key = (lower.clone(), style_u8);
        if let Some(cached) = font_cache.get(&key) {
            if let Some(gt) = cached {
                return Some((Rc::clone(gt), lower, style_u8));
            }
        } else {
            let weight = if bold { FontWeight::Bold } else { FontWeight::Normal };
            let style = if italic { FontStyle::Italic } else { FontStyle::Normal };
            let tf = Typeface::with_style(
                FontFamily::new(trimmed),
                style,
                weight,
                FontStretch::Normal,
            );
            let resolved = FontManager::current().try_get_glyph_typeface(&tf);
            font_cache.insert(key, resolved.clone());
            if let Some(gt) = resolved {
                return Some((gt, lower, style_u8));
            }
        }
    }
    ui_glyph_typefaces[style_idx]
        .as_ref()
        .map(|gt| (Rc::clone(gt), String::new(), style_u8))
}

fn build_static_scene_cache(
    key: StaticSceneKey,
    scene: &RenderScene,
    show_lwt: bool,
    ui_glyph_typefaces: &[Option<Rc<GlyphTypeface>>; 4],
    font_cache: &mut HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
) -> StaticSceneCache {
    let origin = if scene.bounds.is_empty() {
        Vec3::ZERO
    } else {
        scene.bounds.center()
    };
    let grid = SpatialGrid::from_scene(scene);
    let text_unit_scale = compute_scene_text_unit_scale(scene);
    let scene_diag = if scene.bounds.is_empty() {
        0.0
    } else {
        scene.bounds.width().hypot(scene.bounds.height())
    };
    let overview_decimate_eps = if grid.enabled && scene_diag.is_finite() && scene_diag > 1e-6 {
        scene_diag / 2400.0
    } else {
        0.0
    };

    let mut unclipped = LayerBucketAccumulator::default();
    let mut clip_group_map: HashMap<u64, (Vec<RenderClip>, LayerBucketAccumulator)> = HashMap::new();
    let mut entity_index: HashMap<ObjectId, Vec<usize>> =
        HashMap::with_capacity(scene.items.len());

    for (idx, item) in scene.items.iter().enumerate() {
        entity_index.entry(item.entity.clone()).or_default().push(idx);

        let clips = collect_item_clips(item);
        if !clips.is_empty() {
            let clip_hash = hash_clip_chain(&clips);
            let (_, acc) = clip_group_map
                .entry(clip_hash)
                .or_insert_with(|| (clips, LayerBucketAccumulator::default()));
            ingest_item_into_accumulator(
                idx,
                item,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &grid,
                show_lwt,
                acc,
            );
        } else {
            ingest_item_into_accumulator(
                idx,
                item,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &grid,
                show_lwt,
                &mut unclipped,
            );
        }
    }

    let fin = unclipped.finalize(grid.enabled, overview_decimate_eps);
    let outer_pad = scene_diag.max(1000.0) * 8.0;

    let mut clip_groups = Vec::with_capacity(clip_group_map.len());
    for (_, (raw_clips, acc)) in clip_group_map {
        let mut group_bounds = Bounds2::EMPTY;
        let mut cached_clips = Vec::with_capacity(raw_clips.len());
        let mut has_inverted = false;
        for c in raw_clips {
            if c.bounds.is_empty() {
                continue;
            }
            if c.inverted {
                has_inverted = true;
            }
            group_bounds = if group_bounds.is_empty() {
                c.bounds
            } else {
                group_bounds.union(c.bounds)
            };
            if !c.inverted && is_rectangular_clip(&c) {
                cached_clips.push(CachedClip::Rect {
                    local_rect: Rect::new(
                        c.bounds.min_x - origin.x,
                        c.bounds.min_y - origin.y,
                        c.bounds.width(),
                        c.bounds.height(),
                    ),
                });
            } else {
                let geom = StreamGeometry::new();
                {
                    let mut gctx = geom.open();
                    gctx.set_fill_rule(FillRule::EvenOdd);
                    if c.inverted {
                        let ox0 = (scene.bounds.min_x.min(c.bounds.min_x) - origin.x) - outer_pad;
                        let oy0 = (scene.bounds.min_y.min(c.bounds.min_y) - origin.y) - outer_pad;
                        let ox1 = (scene.bounds.max_x.max(c.bounds.max_x) - origin.x) + outer_pad;
                        let oy1 = (scene.bounds.max_y.max(c.bounds.max_y) - origin.y) + outer_pad;
                        gctx.begin_figure(Point::new(ox0, oy0), true);
                        gctx.lines_to(
                            &[
                                Point::new(ox1, oy0),
                                Point::new(ox1, oy1),
                                Point::new(ox0, oy1),
                            ],
                            true,
                        );
                        gctx.end_figure(true);
                    }
                    if c.polygon.len() >= 3 {
                        let pts: Vec<Point> = c
                            .polygon
                            .iter()
                            .map(|&pt| Point::new(pt.x - origin.x, pt.y - origin.y))
                            .collect();
                        gctx.begin_figure(pts[0], true);
                        gctx.lines_to(&pts[1..], true);
                        gctx.end_figure(true);
                    } else {
                        let x0 = c.bounds.min_x - origin.x;
                        let y0 = c.bounds.min_y - origin.y;
                        let x1 = c.bounds.max_x - origin.x;
                        let y1 = c.bounds.max_y - origin.y;
                        gctx.begin_figure(Point::new(x0, y0), true);
                        gctx.lines_to(
                            &[Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)],
                            true,
                        );
                        gctx.end_figure(true);
                    }
                }
                cached_clips.push(CachedClip::Polygon { geometry: geom });
            }
        }
        let g = acc.finalize(false, 0.0);
        if has_inverted && !scene.bounds.is_empty() {
            group_bounds = scene.bounds;
        }
        if !cached_clips.is_empty() {
            clip_groups.push(StaticClipGroup {
                clips: cached_clips,
                world_bounds: group_bounds,
                images: g.images,
                analytic_rects: g.analytic_rects,
                oriented_rects: g.oriented_rects,
                gradient_fills: g.gradient_fills,
                fill_tiles: g.fill_tiles,
                stroke_batches: g.stroke_batches,
                dashed_batches: g.dashed_batches,
                mask_rects: g.mask_rects,
                mask_oriented_rects: g.mask_oriented_rects,
                mask_tiles: g.mask_tiles,
                dots: g.dots,
                text_rules: g.text_rules,
                upright_texts: g.upright_texts,
                merged_upright_batches: g.merged_upright_batches,
                affine_texts: g.affine_texts,
                item_count: g.item_count,
            });
        }
    }

    StaticSceneCache {
        key,
        origin,
        scene_bounds: scene.bounds,
        grid_enabled: grid.enabled,
        text_unit_scale,
        images: fin.images,
        analytic_rects: fin.analytic_rects,
        oriented_rects: fin.oriented_rects,
        gradient_fills: fin.gradient_fills,
        fill_tiles: fin.fill_tiles,
        whole_fill_batches: fin.whole_fill_batches,
        stroke_batches: fin.stroke_batches,
        whole_stroke_batches: fin.whole_stroke_batches,
        dashed_batches: fin.dashed_batches,
        whole_dashed_batches: fin.whole_dashed_batches,
        mask_rects: fin.mask_rects,
        mask_oriented_rects: fin.mask_oriented_rects,
        mask_tiles: fin.mask_tiles,
        dots: fin.dots,
        text_rules: fin.text_rules,
        upright_texts: fin.upright_texts,
        merged_upright_batches: fin.merged_upright_batches,
        affine_texts: fin.affine_texts,
        clip_groups,
        entity_index,
    }
}

#[allow(clippy::too_many_arguments)]
fn ingest_item_into_accumulator(
    idx: usize,
    item: &RenderItem,
    origin: Vec3,
    text_unit_scale: f64,
    ui_glyph_typefaces: &[Option<Rc<GlyphTypeface>>; 4],
    font_cache: &mut HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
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

    // 0. Raster images (`IMAGE` / `OLE2FRAME` previews)
    if let Some(ref ci) = item.cad_image
        && ci.visible
        && !ci.file_name.is_empty()
        && ci.corners.len() >= 4
    {
        // DXF corners are [bl, br, tr, tl]
        let bl = ci.corners[0];
        let tr = ci.corners[2];
        let tl = ci.corners[3];
        let u = tr - tl; // image +X axis (left -> right)
        let v = bl - tl; // image +Y axis (top -> bottom)
        let det = u.x * v.y - u.y * v.x;
        if det.is_finite() && det.abs() > 1e-12 {
            let mut img_bounds = Bounds2::EMPTY;
            for &c in &ci.corners {
                img_bounds = img_bounds.include(c);
            }
            let clip_geometry = if ci.clip_polygon.len() >= 3 {
                let geom = StreamGeometry::new();
                {
                    let mut gctx = geom.open();
                    gctx.set_fill_rule(FillRule::EvenOdd);
                    if ci.clip_outside {
                        let pad = img_bounds.width().hypot(img_bounds.height()).max(10.0) * 4.0;
                        let ox0 = img_bounds.min_x - origin.x - pad;
                        let oy0 = img_bounds.min_y - origin.y - pad;
                        let ox1 = img_bounds.max_x - origin.x + pad;
                        let oy1 = img_bounds.max_y - origin.y + pad;
                        gctx.begin_figure(Point::new(ox0, oy0), true);
                        gctx.lines_to(
                            &[
                                Point::new(ox1, oy0),
                                Point::new(ox1, oy1),
                                Point::new(ox0, oy1),
                            ],
                            true,
                        );
                        gctx.end_figure(true);
                    }
                    let pts: Vec<Point> = ci
                        .clip_polygon
                        .iter()
                        .map(|&p| Point::new(p.x - origin.x, p.y - origin.y))
                        .collect();
                    gctx.begin_figure(pts[0], true);
                    gctx.lines_to(&pts[1..], true);
                    gctx.end_figure(true);
                }
                Some(geom)
            } else {
                None
            };
            let fade_opacity = (f64::from(100 - ci.fade.clamp(0, 100)) / 100.0).clamp(0.0, 1.0);
            let alpha_opacity = f64::from(inherited_alpha) / 255.0;
            acc.images.push(StaticImageItem {
                file_name: ci.file_name.clone(),
                unit_to_local: Matrix::new(u.x, u.y, v.x, v.y, tl.x - origin.x, tl.y - origin.y),
                clip_geometry,
                world_bounds: img_bounds,
                opacity: (fade_opacity * alpha_opacity).clamp(0.0, 1.0),
            });
        }
    }

    // 1. Filled regions (analytic rects, oriented rects, gradients, tiled fills, or background masks)
    for (r_idx, region) in item.regions.iter().enumerate() {
        if region.contours.is_empty() {
            continue;
        }
        let r_bounds = contours_bounds(&region.contours);
        if r_bounds.is_empty() {
            continue;
        }
        if !region.is_background_mask
            && let Some(ref gradient) = region.gradient
        {
            if let Some(gf) = build_gradient_fill(idx, r_idx, region, gradient, inherited_alpha, origin, r_bounds) {
                acc.gradient_fills.push(gf);
            }
            continue;
        }
        let fill_argb = resolve_argb(region.argb, base_argb);
        if let Some(local_rect) = try_axis_aligned_rect(&region.contours, origin) {
            let rect_entry = StaticAnalyticRect {
                local_rect,
                world_bounds: r_bounds,
                argb: fill_argb,
            };
            if region.is_background_mask {
                acc.mask_rects.push(rect_entry);
            } else {
                acc.analytic_rects.push(rect_entry);
            }
            continue;
        }
        if let Some((local_rect, local_transform)) = try_oriented_rect(&region.contours, origin) {
            let rect_entry = StaticOrientedRect {
                local_rect,
                local_transform,
                world_bounds: r_bounds,
                argb: fill_argb,
            };
            if region.is_background_mask {
                acc.mask_oriented_rects.push(rect_entry);
            } else {
                acc.oriented_rects.push(rect_entry);
            }
            continue;
        }
        let r_tile = grid.tile_for_bounds(r_bounds);
        let rule_tag = match region.fill_rule {
            CadFillRule::NonZero => 1u8,
            CadFillRule::EvenOdd => 0u8,
        };
        let target_map = if region.is_background_mask {
            &mut acc.mask_tile_builders
        } else {
            &mut acc.fill_tile_builders
        };
        let entry = target_map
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
            } else if let Some((local_rect, local_transform)) =
                try_oriented_rect(&item.contours, origin)
            {
                acc.oriented_rects.push(StaticOrientedRect {
                    local_rect,
                    local_transform,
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

    // 5. Pre-shape CAD text runs into retained world-space `Rc<GlyphRun>`s (and coalesced upright
    //    `GlyphRun` batches) + record post-mask `StaticTextRule`s with true rule thickness!
    if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
        let x_len = ct.x_axis.length().max(1e-6);
        let y_len = ct.y_axis.length().max(1e-6);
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
        let shaper = TextShaper::current();

        for run in &layout.runs {
            if run.text.is_empty() {
                continue;
            }
            let world_h = run.style.height * y_len;
            if !world_h.is_finite() || world_h <= 1e-9 {
                continue;
            }
            let Some((gt, font_key, style_u8)) = resolve_cad_glyph_typeface(
                &run.style.font_family,
                run.style.bold,
                run.style.italic,
                ui_glyph_typefaces,
                font_cache,
            ) else {
                continue;
            };
            let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
            let run_argb = resolve_argb(run.style.argb, base_argb);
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
            let run_bounds = if !item.bounds.is_empty() {
                item.bounds
            } else {
                Bounds2::EMPTY.include(world_base)
            };
            if needs_affine {
                let shaped = shaper.shape_str(
                    &run.text,
                    &TextShaperOptions::with_all(
                        gt.clone(),
                        CANONICAL_AFFINE_EM,
                        0,
                        None,
                        0.0,
                        0.0,
                        None,
                    ),
                );
                let glyph_run = GlyphRun::new(
                    gt,
                    CANONICAL_AFFINE_EM,
                    shaped.text().clone(),
                    GlyphInfoList::ShapedBuffer(shaped),
                    Some(Point::new(0.0, 0.0)),
                    0,
                );
                let shear = -ob_rad.tan();
                let sx = wf * x_to_y;
                let h_scale = world_h / CANONICAL_AFFINE_EM;
                acc.affine_texts.push(StaticAffineTextRun {
                    glyph_run,
                    world_base,
                    m11: sx * ux_x * h_scale,
                    m12: sx * ux_y * h_scale,
                    m21: (shear * ux_x + uy_x) * h_scale,
                    m22: (shear * ux_y + uy_y) * h_scale,
                    argb: run_argb,
                    world_bounds: run_bounds,
                    world_height: world_h,
                    entity: item.entity.clone(),
                });
            } else {
                let raw_em = (world_h * text_unit_scale).clamp(0.25, 1024.0);
                // Quantize into 5% geometric buckets so runs of nearly-equal height coalesce into
                // a single `GlyphRun` while remaining visually indistinguishable (<2.5% diff).
                let em_bucket = (raw_em.ln() / 1.05_f64.ln()).round() as i32;
                let em_local = 1.05_f64.powi(em_bucket).clamp(0.25, 1024.0);
                let baseline_local = Point::new(
                    (world_base.x - origin.x) * text_unit_scale,
                    -(world_base.y - origin.y) * text_unit_scale,
                );
                let shaped = shaper.shape_str(
                    &run.text,
                    &TextShaperOptions::with_all(gt.clone(), em_local, 0, None, 0.0, 0.0, None),
                );
                // Accumulate glyphs into coalesced upright batch (baseline_origin = (0, 0))
                let total_advance = {
                    let infos = shaped.glyph_infos();
                    let batch = acc
                        .merged_upright_builders
                        .entry((run_argb, font_key, style_u8, em_bucket))
                        .or_insert_with(|| MergedUprightBuilder {
                            glyph_typeface: gt.clone(),
                            em_local,
                            world_height: world_h,
                            world_bounds: Bounds2::EMPTY,
                            glyphs: Vec::new(),
                        });
                    batch.world_height = batch.world_height.max(world_h);
                    batch.world_bounds = if batch.world_bounds.is_empty() {
                        run_bounds
                    } else {
                        batch.world_bounds.union(run_bounds)
                    };
                    let mut pen_x = 0.0f64;
                    for info in infos.iter() {
                        batch.glyphs.push(GlyphInfo::with_offset(
                            info.glyph_index,
                            0,
                            0.0,
                            Vector::new(
                                baseline_local.x + pen_x + info.glyph_offset.x,
                                baseline_local.y + info.glyph_offset.y,
                            ),
                        ));
                        pen_x += info.glyph_advance;
                    }
                    pen_x
                };
                let greek_w = total_advance.max(em_local * 0.6);
                let text_local_rect = Rect::new(
                    baseline_local.x,
                    baseline_local.y - em_local * 0.78,
                    greek_w,
                    em_local * 0.72,
                );
                let glyph_run = GlyphRun::new(
                    gt,
                    em_local,
                    shaped.text().clone(),
                    GlyphInfoList::ShapedBuffer(shaped),
                    Some(baseline_local),
                    0,
                );
                acc.upright_texts.push(StaticUprightTextRun {
                    glyph_run,
                    text_local_rect,
                    argb: run_argb,
                    world_bounds: run_bounds,
                    world_height: world_h,
                    entity: item.entity.clone(),
                });
            }
        }
        for rule in &layout.rules {
            let p0 = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
            let p1 = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
            let r_argb = resolve_argb(rule.color, base_argb);
            let rule_bounds = Bounds2::EMPTY.include(p0).include(p1);
            let thickness_world = if rule.thickness.is_finite() && rule.thickness > 1e-9 {
                rule.thickness * y_len
            } else {
                0.0
            };
            acc.text_rules.push(StaticTextRule {
                local_p0: Point::new(p0.x - origin.x, p0.y - origin.y),
                local_p1: Point::new(p1.x - origin.x, p1.y - origin.y),
                argb: r_argb,
                thickness_world,
                world_bounds: rule_bounds,
                entity: item.entity.clone(),
            });
        }
    } else if let Some(ref text) = item.text
        && !text.trim().is_empty()
        && let Some(ref gt) = ui_glyph_typefaces[0]
    {
        let world_base = if !item.bounds.is_empty() {
            Vec3::xy(item.bounds.min_x, item.bounds.min_y)
        } else {
            item.source_to_world.point(Vec3::ZERO)
        };
        let world_h = if !item.bounds.is_empty() && item.bounds.height() > 0.05 {
            item.bounds.height()
        } else {
            2.5
        };
        let raw_em = (world_h * text_unit_scale).clamp(0.25, 1024.0);
        let em_bucket = (raw_em.ln() / 1.05_f64.ln()).round() as i32;
        let em_local = 1.05_f64.powi(em_bucket).clamp(0.25, 1024.0);
        let baseline_local = Point::new(
            (world_base.x - origin.x) * text_unit_scale,
            -(world_base.y - origin.y) * text_unit_scale,
        );
        let shaped = TextShaper::current().shape_str(
            text,
            &TextShaperOptions::with_all(gt.clone(), em_local, 0, None, 0.0, 0.0, None),
        );
        let total_advance = {
            let infos = shaped.glyph_infos();
            let batch = acc
                .merged_upright_builders
                .entry((base_argb, String::new(), 0, em_bucket))
                .or_insert_with(|| MergedUprightBuilder {
                    glyph_typeface: gt.clone(),
                    em_local,
                    world_height: world_h,
                    world_bounds: Bounds2::EMPTY,
                    glyphs: Vec::new(),
                });
            batch.world_height = batch.world_height.max(world_h);
            batch.world_bounds = if batch.world_bounds.is_empty() {
                item.bounds
            } else {
                batch.world_bounds.union(item.bounds)
            };
            let mut pen_x = 0.0f64;
            for info in infos.iter() {
                batch.glyphs.push(GlyphInfo::with_offset(
                    info.glyph_index,
                    0,
                    0.0,
                    Vector::new(
                        baseline_local.x + pen_x + info.glyph_offset.x,
                        baseline_local.y + info.glyph_offset.y,
                    ),
                ));
                pen_x += info.glyph_advance;
            }
            pen_x
        };
        let greek_w = total_advance.max(em_local * 0.6);
        let text_local_rect = Rect::new(
            baseline_local.x,
            baseline_local.y - em_local * 0.78,
            greek_w,
            em_local * 0.72,
        );
        let glyph_run = GlyphRun::new(
            gt.clone(),
            em_local,
            shaped.text().clone(),
            GlyphInfoList::ShapedBuffer(shaped),
            Some(baseline_local),
            0,
        );
        acc.upright_texts.push(StaticUprightTextRun {
            glyph_run,
            text_local_rect,
            argb: base_argb,
            world_bounds: item.bounds,
            world_height: world_h,
            entity: item.entity.clone(),
        });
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

/// Detects a 4-vertex rotated orthogonal solid rectangle and returns `(local_rect, local_transform)`
/// so it draws via `push_transform + fill_rectangle` instead of rasterizing through ProGPU's
/// 8×8 compute path atlas.
fn try_oriented_rect(contours: &[RenderContour], origin: Vec3) -> Option<(Rect, Matrix)> {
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
    let p0 = unique[0];
    let p1 = unique[1];
    let p2 = unique[2];
    let p3 = unique[3];
    let e0x = p1.x - p0.x;
    let e0y = p1.y - p0.y;
    let e1x = p3.x - p0.x;
    let e1y = p3.y - p0.y;
    let w = e0x.hypot(e0y);
    let h = e1x.hypot(e1y);
    if !(w.is_finite() && h.is_finite()) || w <= 1e-9 || h <= 1e-9 {
        return None;
    }
    let eps = w.max(h) * 1e-4 + 1e-6;
    // Parallelogram check: p2 == p0 + e0 + e1
    if (p2.x - (p0.x + e0x + e1x)).abs() > eps || (p2.y - (p0.y + e0y + e1y)).abs() > eps {
        return None;
    }
    // Orthogonality check: |dot(e0, e1)| <= eps * min(w, h)
    let dot = (e0x * e1x + e0y * e1y).abs();
    if dot > (w * h) * 1e-4 + 1e-7 {
        return None;
    }
    let ux = e0x / w;
    let uy = e0y / w;
    let vx = e1x / h;
    let vy = e1y / h;
    let local_rect = Rect::new(0.0, 0.0, w, h);
    let local_transform = Matrix::new(ux, uy, vx, vy, p0.x - origin.x, p0.y - origin.y);
    Some((local_rect, local_transform))
}

/// Decimates overview stroke polylines by dropping interior vertices whose chord length from the
/// last kept vertex is below `eps` AND whose perpendicular deviation from the local chord is
/// below `eps * 0.5`. Always preserves 2-point lines and polyline endpoints so full-viewport
/// overview strokes remain visually identical while cutting vertex count & CPU stroke widening.
fn decimate_overview_figures_into(
    figures: &[StrokeFigure],
    eps: f64,
    out: &mut Vec<StrokeFigure>,
) {
    let eps_sq = eps * eps;
    let perp_tol = eps * 0.5;
    out.reserve(figures.len());
    for (pts, closed) in figures {
        let n = pts.len();
        if n <= 3 {
            out.push((pts.clone(), *closed));
            continue;
        }
        let mut kept = Vec::with_capacity(n);
        kept.push(pts[0]);
        let mut anchor = pts[0];
        let mut i = 1usize;
        while i + 1 < n {
            let cur = pts[i];
            let dx = cur.x - anchor.x;
            let dy = cur.y - anchor.y;
            let d2 = dx * dx + dy * dy;
            if d2 >= eps_sq {
                kept.push(cur);
                anchor = cur;
            } else {
                // Check perpendicular deviation against chord anchor -> next
                let next = pts[i + 1];
                let cx = next.x - anchor.x;
                let cy = next.y - anchor.y;
                let clen = cx.hypot(cy);
                let perp = if clen > 1e-12 {
                    ((cur.x - anchor.x) * cy - (cur.y - anchor.y) * cx).abs() / clen
                } else {
                    d2.sqrt()
                };
                if perp > perp_tol {
                    kept.push(cur);
                    anchor = cur;
                }
            }
            i += 1;
        }
        kept.push(pts[n - 1]);
        out.push((kept, *closed));
    }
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
        c.inverted.hash(&mut h);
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
    if clip.inverted {
        return false;
    }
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
            gctx.lines_to(&pts[1..], true);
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
            gctx.lines_to(&pts[1..], true);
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

fn write_figures_into_geom(geom: &Ref<StreamGeometry>, figures: &[(Vec<Point>, bool)]) -> bool {
    if figures.is_empty() {
        return false;
    }
    let mut has_any = false;
    {
        let mut gctx = geom.reopen();
        for (pts, closed) in figures {
            if pts.len() < 2 {
                continue;
            }
            gctx.begin_figure(pts[0], false);
            gctx.lines_to(&pts[1..], true);
            gctx.end_figure(*closed);
            has_any = true;
        }
    }
    has_any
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
    let mut has_fig = false;
    {
        let mut gctx = state.scratch_overlay_geom.reopen();
        gctx.set_fill_rule(match fill_rule {
            CadFillRule::NonZero => FillRule::NonZero,
            CadFillRule::EvenOdd => FillRule::EvenOdd,
        });
        for poly in &projected {
            let final_slice: &[(f64, f64)] = if needs_clip {
                if !clip_polygon_to_rect_into(
                    poly,
                    cx0,
                    cy0,
                    cx1,
                    cy1,
                    &mut state.scratch_clip_buf_a,
                    &mut state.scratch_clip_buf_b,
                ) {
                    continue;
                }
                &state.scratch_clip_buf_a
            } else {
                poly.as_slice()
            };
            if final_slice.len() < 3 {
                continue;
            }
            gctx.begin_figure(Point::new(final_slice[0].0, final_slice[0].1), true);
            for &(x, y) in &final_slice[1..] {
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

#[inline]
fn entity_highlight_argb(entity: &ObjectId, frame: &ViewportFrameData) -> Option<u32> {
    if frame.hover_highlight_id.as_ref() == Some(entity) {
        Some(0xFF22_D3EE)
    } else if frame.diff_added.contains(entity) {
        Some(0xFF4A_DE80)
    } else if frame.diff_changed.contains(entity) {
        Some(0xFFF5_9E0B)
    } else if frame.diff_removed.contains(entity) {
        Some(0xFFEF_4444)
    } else if frame.selection.contains(entity) {
        Some(0xFF38_BDF8)
    } else {
        None
    }
}

fn draw_static_images(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    images: &[StaticImageItem],
    visible_world: Bounds2,
    visible_items_est: &mut usize,
) {
    if images.is_empty() {
        return;
    }
    for img in images {
        if !bounds_intersects(img.world_bounds, visible_world) || img.opacity <= 1e-4 {
            continue;
        }
        let Some(bmp) = state.resolve_image_bitmap(&img.file_name) else {
            continue;
        };
        let pushed_clip = img.clip_geometry.as_ref().map(|g| {
            let base: &Ref<Geometry> = g.upcast_ref();
            context.push_geometry_clip(base)
        });
        let pushed_opacity = if img.opacity < 0.999 {
            Some(context.push_opacity(img.opacity))
        } else {
            None
        };
        let pushed_xform = context.push_transform(img.unit_to_local);
        context.draw_image(bmp.as_ref(), Rect::new(0.0, 0.0, 1.0, 1.0));
        context.pop(pushed_xform);
        if let Some(tok) = pushed_opacity {
            context.pop(tok);
        }
        if let Some(tok) = pushed_clip {
            context.pop(tok);
        }
        *visible_items_est += 1;
    }
}

fn draw_static_text_rules(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    rules: &[StaticTextRule],
    frame: &ViewportFrameData,
    vp: Viewport,
    visible_world: Bounds2,
    check_highlights: bool,
) {
    if rules.is_empty() || !vp.zoom.is_finite() || vp.zoom <= 1e-9 {
        return;
    }
    for rule in rules {
        if !bounds_intersects(rule.world_bounds, visible_world) {
            continue;
        }
        let screen_len = (rule.local_p1.x - rule.local_p0.x)
            .hypot(rule.local_p1.y - rule.local_p0.y)
            * vp.zoom;
        if screen_len < 1.2 {
            continue;
        }
        let argb = if check_highlights {
            entity_highlight_argb(&rule.entity, frame).unwrap_or(rule.argb)
        } else {
            rule.argb
        };
        let screen_w = if rule.thickness_world > 0.0 {
            (rule.thickness_world * vp.zoom).clamp(0.75, 8.0)
        } else {
            1.0
        };
        let pen = state.cad_world_pen(argb, screen_w, screen_w / vp.zoom);
        context.draw_line(&pen, rule.local_p0, rule.local_p1);
    }
}

/// Draws pre-shaped world-space CAD text runs with ZERO HarfBuzz shaping on pan & zoom!
/// - Normal frames draw `merged_upright_batches` (~4 `draw_glyph_run` calls total instead of ~100!)
///   under ONE snapped `world_text_matrix` with analytic greeking bars for tiny 1.2–2.5px labels.
/// - Highlighted frames fall back to individual `upright_runs` when any upright text is highlighted.
/// - Affine text draws from pre-shaped canonical `Rc<GlyphRun>`s.
#[allow(clippy::too_many_arguments)]
fn draw_preshaped_text_group(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    upright_runs: &[StaticUprightTextRun],
    merged_upright_batches: &[StaticMergedUprightTextBatch],
    affine_runs: &[StaticAffineTextRun],
    origin: Vec3,
    text_unit_scale: f64,
    frame: &ViewportFrameData,
    vp: Viewport,
    visible_world: Bounds2,
    check_highlights: bool,
) -> usize {
    if !vp.zoom.is_finite() || vp.zoom <= 1e-9 {
        return 0;
    }
    let mut runs_drawn = 0usize;

    if !upright_runs.is_empty() && text_unit_scale > 1e-12 {
        let s = vp.zoom / text_unit_scale;
        let tx = (((origin.x - vp.center.x) * vp.zoom + vp.width * 0.5) * 2.0).round() * 0.5;
        let ty = ((vp.height * 0.5 - (origin.y - vp.center.y) * vp.zoom) * 2.0).round() * 0.5;
        let world_text_matrix = Matrix::new(s, 0.0, 0.0, s, tx, ty);
        let pushed = context.push_transform(world_text_matrix);

        let any_upright_highlighted = check_highlights
            && upright_runs
                .iter()
                .any(|r| entity_highlight_argb(&r.entity, frame).is_some());

        let mut last_argb: Option<u32> = None;
        let mut last_brush: Option<Rc<dyn IBrush>> = None;

        if !any_upright_highlighted && !merged_upright_batches.is_empty() {
            let mut has_greekable_batch = false;
            for batch in merged_upright_batches {
                let px_h = batch.world_height * vp.zoom;
                if px_h < TEXT_SKIP_PX {
                    continue;
                }
                if !bounds_intersects(batch.world_bounds, visible_world) {
                    continue;
                }
                if px_h < TEXT_GREEK_PX {
                    has_greekable_batch = true;
                    continue;
                }
                if last_argb != Some(batch.argb) {
                    last_brush = Some(state.brush(batch.argb));
                    last_argb = Some(batch.argb);
                }
                if let Some(ref brush) = last_brush {
                    context.draw_glyph_run(Some(brush), &batch.glyph_run);
                    runs_drawn += 1;
                }
            }
            // Analytic greeking bars for tiny 1.2..2.5px upright labels (1 ProGPU quad batch)
            if has_greekable_batch {
                for run in upright_runs {
                    let px_h = run.world_height * vp.zoom;
                    if !(TEXT_SKIP_PX..TEXT_GREEK_PX).contains(&px_h) {
                        continue;
                    }
                    if !bounds_intersects(run.world_bounds, visible_world) {
                        continue;
                    }
                    let greek_argb = (run.argb & 0x00FF_FFFF) | 0x8800_0000;
                    if last_argb != Some(greek_argb) {
                        last_brush = Some(state.brush(greek_argb));
                        last_argb = Some(greek_argb);
                    }
                    if let Some(ref brush) = last_brush {
                        context.fill_rectangle(brush, run.text_local_rect, 0.0);
                        runs_drawn += 1;
                    }
                }
            }
        } else {
            for run in upright_runs {
                let px_h = run.world_height * vp.zoom;
                if px_h < TEXT_SKIP_PX {
                    continue;
                }
                if !bounds_intersects(run.world_bounds, visible_world) {
                    continue;
                }
                let argb = if check_highlights {
                    entity_highlight_argb(&run.entity, frame).unwrap_or(run.argb)
                } else {
                    run.argb
                };
                if px_h < TEXT_GREEK_PX {
                    let greek_argb = (argb & 0x00FF_FFFF) | 0x8800_0000;
                    if last_argb != Some(greek_argb) {
                        last_brush = Some(state.brush(greek_argb));
                        last_argb = Some(greek_argb);
                    }
                    if let Some(ref brush) = last_brush {
                        context.fill_rectangle(brush, run.text_local_rect, 0.0);
                        runs_drawn += 1;
                    }
                    continue;
                }
                if last_argb != Some(argb) {
                    last_brush = Some(state.brush(argb));
                    last_argb = Some(argb);
                }
                if let Some(ref brush) = last_brush {
                    context.draw_glyph_run(Some(brush), &run.glyph_run);
                    runs_drawn += 1;
                }
            }
        }
        context.pop(pushed);
    }

    if !affine_runs.is_empty() {
        let z = vp.zoom;
        for run in affine_runs {
            if run.world_height * z < TEXT_SKIP_PX {
                continue;
            }
            if !bounds_intersects(run.world_bounds, visible_world) {
                continue;
            }
            let s = vp.world_to_screen(run.world_base);
            let argb = if check_highlights {
                entity_highlight_argb(&run.entity, frame).unwrap_or(run.argb)
            } else {
                run.argb
            };
            let brush = state.brush(argb);
            let mat = Matrix::new(
                run.m11 * z,
                run.m12 * z,
                run.m21 * z,
                run.m22 * z,
                s.x,
                s.y,
            );
            let pushed = context.push_transform(mat);
            context.draw_glyph_run(Some(&brush), &run.glyph_run);
            context.pop(pushed);
            runs_drawn += 1;
        }
    }

    runs_drawn
}

fn load_cad_bitmap(file_name: &str) -> Option<Bitmap> {
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("data:") {
        let (header, payload) = rest.split_once(',')?;
        if !header.contains(";base64") {
            return None;
        }
        let bytes = decode_base64(payload)?;
        let mut cursor = Cursor::new(bytes);
        return Bitmap::from_stream(&mut cursor).ok();
    }
    Bitmap::from_file(trimmed).ok()
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in input.as_bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

#[inline]
fn scene_visibility_ratio(scene_bounds: Bounds2, visible_world: Bounds2) -> f64 {
    if scene_bounds.is_empty() || visible_world.is_empty() {
        return 1.0;
    }
    let scene_area = scene_bounds.width().max(1e-9) * scene_bounds.height().max(1e-9);
    let ix0 = scene_bounds.min_x.max(visible_world.min_x);
    let iy0 = scene_bounds.min_y.max(visible_world.min_y);
    let ix1 = scene_bounds.max_x.min(visible_world.max_x);
    let iy1 = scene_bounds.max_y.min(visible_world.max_y);
    if ix1 <= ix0 || iy1 <= iy0 {
        return 0.0;
    }
    ((ix1 - ix0) * (iy1 - iy0) / scene_area).clamp(0.0, 1.0)
}

#[inline]
fn world_local_to_screen_matrix(vp: Viewport, origin: Vec3) -> Matrix {
    let z = vp.zoom;
    // Snap translation to 0.5 logical px (= exact integer physical pixel on 2x Retina) so
    // ProGPU's `path_atlas_cache` always lands on `(subpixel_x=0, subpixel_y=0)` during pan!
    let tx = (((origin.x - vp.center.x) * z + vp.width * 0.5) * 2.0).round() * 0.5;
    let ty = ((vp.height * 0.5 - (origin.y - vp.center.y) * z) * 2.0).round() * 0.5;
    Matrix::new(z, 0.0, 0.0, -z, tx, ty)
}

#[inline]
fn world_local_to_screen_matrix_inv(m: Matrix) -> Matrix {
    let inv_z = 1.0 / m.m11;
    Matrix::new(inv_z, 0.0, 0.0, -inv_z, -m.m31 * inv_z, m.m32 * inv_z)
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
