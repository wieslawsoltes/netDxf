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

use ferroui_base::media::imaging::{Bitmap, IBitmap, RenderTargetBitmap, WriteableBitmap};
use ferroui_base::media::immutable::{
    ImmutableDashStyle, ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutablePen,
    ImmutableRadialGradientBrush, ImmutableSolidColorBrush, ImmutableTransform,
};
use ferroui_base::media::text_formatting::{GlyphInfo, TextShaper, TextShaperOptions};
use ferroui_base::media::{
    Color, DrawingContext, EdgeMode, FillRule, FontFamily, FontManager, FontStretch, FontStyle,
    FontWeight, Geometry, GlyphInfoList, GlyphRun, GlyphTypeface, GradientSpreadMethod, IBrush,
    IImmutableBrush, IPen, PenLineCap, PenLineJoin, PushedState, RenderOptions, StreamGeometry,
    Typeface,
};
use ferroui_base::platform::{AlphaFormat, IGeometryContext, PixelFormat};
use ferroui_base::utilities::ReadOnlyMemory;
use ferroui_base::{
    Matrix, PixelSize, Point, Rect, Ref, RelativePoint, RelativeScalar, RelativeUnit, Vector,
};
use ferroui_cad_controls::theme;
use netdxf_shadow::{Bounds2, ObjectId, Vec3};
use netdxf_shadow_geometry::{CadFillRule, CadGradient, BACKGROUND_MASK_ARGB};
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
type DashedBucketVal = (
    Vec<StrokeFigure>,
    Vec<StrokeFigure>,
    Vec<StaticDot>,
    Vec<StaticDot>,
    f64,
    Bounds2,
    usize,
);
type DashedBucketMap = HashMap<DashedBucketKey, DashedBucketVal>;
type FillTileKey = (i32, i32, u32, u8);
type ImageCacheKey = (String, i16, i16, i16, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
struct StaticSceneKey {
    document_id: String,
    revision: i64,
    layout: String,
    scene_generation: u64,
    show_lwt: bool,
    item_count: usize,
    background_argb: u32,
}

impl StaticSceneKey {
    #[inline]
    fn matches(&self, scene: &RenderScene, show_lwt: bool, background_argb: u32) -> bool {
        scene.scene_generation != 0
            && self.scene_generation == scene.scene_generation
            && self.revision == scene.revision
            && self.show_lwt == show_lwt
            && self.background_argb == background_argb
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
    dashed_geometry: Option<Ref<StreamGeometry>>,
    solid_geometry: Option<Ref<StreamGeometry>>,
    dashed_dots: Vec<StaticDot>,
    solid_dots: Vec<StaticDot>,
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

/// Per-`(argb, fill_rule)` fill bucket pairing an optional merged overview `whole` geometry
/// (built only when the bucket's spatial tiles are dense) with its tight spatial `tiles`.
struct StaticFillColorBucket {
    argb: u32,
    world_bounds: Bounds2,
    whole: Option<StaticFillTile>,
    tiles: Vec<StaticFillTile>,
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
/// in origin-centered local world space, optional clip chain, brightness/contrast/fade, and
/// fallback boundary outline when unresolved.
struct StaticImageItem {
    file_name: String,
    /// Maps unit image space `[0..1] × [0..1]` (top-left origin) to local world coordinates.
    unit_to_local: Matrix,
    clips: Vec<CachedClip>,
    fallback_outline: Vec<Point>,
    outline_argb: u32,
    outline_width: f64,
    world_bounds: Bounds2,
    brightness: i16,
    contrast: i16,
    fade: i16,
    alpha_opacity: f64,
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

/// Coalesced world-space `StreamGeometry` batch of CAD text rules sharing `(argb, thickness_bucket)`.
struct StaticTextRuleBatch {
    argb: u32,
    thickness_world: f64,
    geometry: Ref<StreamGeometry>,
    world_bounds: Bounds2,
}

struct StaticGradientFill {
    item_index: usize,
    region_index: usize,
    world_bounds: Bounds2,
    geometry: Ref<StreamGeometry>,
    brush: Rc<dyn IBrush>,
}

#[derive(Clone, Copy)]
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
    local_greek_rect: Rect,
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

/// Coalesced batch of rotated/oblique/stretched CAD text runs sharing
/// `(argb, font_family, style_u8, height_bucket, quantized_linear_2x2)`.
struct StaticMergedAffineTextBatch {
    glyph_run: Rc<GlyphRun>,
    group_world_origin: Vec3,
    m11: f64,
    m12: f64,
    m21: f64,
    m22: f64,
    argb: u32,
    world_bounds: Bounds2,
    world_height: f64,
    greek_rects: Vec<Rect>,
}

type MergedAffineKey = (u32, String, u8, i32, (i32, i32, i32, i32));
struct MergedAffineBuilder {
    glyph_typeface: Rc<GlyphTypeface>,
    group_world_origin: Vec3,
    m11: f64,
    m12: f64,
    m21: f64,
    m22: f64,
    det: f64,
    world_height: f64,
    world_bounds: Bounds2,
    glyphs: Vec<GlyphInfo>,
    greek_rects: Vec<Rect>,
}

enum CachedClip {
    Rect {
        local_rect: Rect,
    },
    Polygon {
        geometry: Ref<StreamGeometry>,
        rings_local: Vec<Vec<(f64, f64)>>,
        world_bounds: Bounds2,
    },
    InvertedPolygon {
        holes_local: Vec<Vec<(f64, f64)>>,
        hole_world_bounds: Bounds2,
    },
}

struct StaticClipGroup {
    clips: Vec<CachedClip>,
    after_unclipped_masks: bool,
    world_bounds: Bounds2,
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_buckets: Vec<StaticFillColorBucket>,
    stroke_batches: Vec<StaticStrokeBatch>,
    whole_stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    whole_dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    text_rule_batches: Vec<StaticTextRuleBatch>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    merged_affine_batches: Vec<StaticMergedAffineTextBatch>,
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
    fill_buckets: Vec<StaticFillColorBucket>,
    stroke_batches: Vec<StaticStrokeBatch>,
    whole_stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    whole_dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    text_rule_batches: Vec<StaticTextRuleBatch>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    merged_affine_batches: Vec<StaticMergedAffineTextBatch>,
    clip_groups: Vec<StaticClipGroup>,
    item_clip_group: Vec<Option<usize>>,
    entity_index: HashMap<ObjectId, Vec<usize>>,
}

type FillTileBuildEntry = (Vec<(Vec<Point>, bool)>, Bounds2, Vec<StaticFillRegionRef>);
struct FinalizedLayerBuckets {
    images: Vec<StaticImageItem>,
    analytic_rects: Vec<StaticAnalyticRect>,
    oriented_rects: Vec<StaticOrientedRect>,
    gradient_fills: Vec<StaticGradientFill>,
    fill_buckets: Vec<StaticFillColorBucket>,
    stroke_batches: Vec<StaticStrokeBatch>,
    whole_stroke_batches: Vec<StaticStrokeBatch>,
    dashed_batches: Vec<StaticDashedBatch>,
    whole_dashed_batches: Vec<StaticDashedBatch>,
    mask_rects: Vec<StaticAnalyticRect>,
    mask_oriented_rects: Vec<StaticOrientedRect>,
    mask_tiles: Vec<StaticFillTile>,
    dots: Vec<StaticDot>,
    text_rules: Vec<StaticTextRule>,
    text_rule_batches: Vec<StaticTextRuleBatch>,
    upright_texts: Vec<StaticUprightTextRun>,
    merged_upright_batches: Vec<StaticMergedUprightTextBatch>,
    affine_texts: Vec<StaticAffineTextRun>,
    merged_affine_batches: Vec<StaticMergedAffineTextBatch>,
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
    merged_affine_builders: HashMap<MergedAffineKey, MergedAffineBuilder>,
    extra_merged_affine_batches: Vec<StaticMergedAffineTextBatch>,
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

        // Count total segments across strokes & dashed builders so overview LOD enables sub-pixel
        // isolated 2-pt segment culling on dense drawings (> 2,000 segments).
        let mut total_stroke_segments = 0usize;
        if build_whole_lod && overview_decimate_eps > 0.0 {
            for (figures, _, _) in self.stroke_builders.values() {
                for (pts, _) in figures {
                    total_stroke_segments += pts.len().saturating_sub(1);
                }
            }
            for (dashed_figs, _, _, _, _, _, _) in self.dashed_builders.values() {
                for (pts, _) in dashed_figs {
                    total_stroke_segments += pts.len().saturating_sub(1);
                }
            }
        }
        let cull_subpixel_segments = total_stroke_segments > 2_000;

        // Group spatial fill tiles by `(argb, rule_tag)` and evaluate density per bucket BEFORE
        // building any merged overview geometry (zero cloning of tile figures!).
        let mut grouped_fills: HashMap<(u32, u8), Vec<FillTileBuildEntry>> = HashMap::new();
        for ((_, _, argb, rule_tag), entry) in self.fill_tile_builders {
            grouped_fills.entry((argb, rule_tag)).or_default().push(entry);
        }
        let mut fill_buckets = Vec::with_capacity(grouped_fills.len());
        for ((argb, rule_tag), tile_entries) in grouped_fills {
            let fill_rule = if rule_tag == 1 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            };
            let mut union_bounds = Bounds2::EMPTY;
            let mut tile_area_sum = 0.0_f64;
            for (_, wb, _) in &tile_entries {
                union_bounds = if union_bounds.is_empty() {
                    *wb
                } else {
                    union_bounds.union(*wb)
                };
                tile_area_sum += wb.width().max(0.0) * wb.height().max(0.0);
            }
            let bucket_is_dense = build_whole_lod && tile_entries.len() > 1 && {
                let union_area = union_bounds.width().max(0.0) * union_bounds.height().max(0.0);
                union_area <= tile_area_sum.max(1e-9) * MAX_WHOLE_FILL_SPARSITY_RATIO
            };
            let whole = if bucket_is_dense {
                let geom = StreamGeometry::new();
                let mut has_any = false;
                {
                    let mut gctx = geom.open();
                    gctx.set_fill_rule(fill_rule);
                    for (figures, _, _) in &tile_entries {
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
                }
                if has_any {
                    let total_regions: usize = tile_entries.iter().map(|(_, _, r)| r.len()).sum();
                    let mut whole_regions = Vec::with_capacity(total_regions);
                    for (_, _, r) in &tile_entries {
                        whole_regions.extend_from_slice(r);
                    }
                    Some(StaticFillTile {
                        argb,
                        world_bounds: union_bounds,
                        geometry: geom,
                        regions: whole_regions,
                    })
                } else {
                    None
                }
            } else {
                None
            };
            let mut tiles = Vec::with_capacity(tile_entries.len());
            for (figures, world_bounds, regions) in tile_entries {
                if let Some(geometry) = build_fill_geometry(&figures, fill_rule) {
                    tiles.push(StaticFillTile {
                        argb,
                        world_bounds,
                        geometry,
                        regions,
                    });
                }
            }
            if !tiles.is_empty() {
                fill_buckets.push(StaticFillColorBucket {
                    argb,
                    world_bounds: union_bounds,
                    whole,
                    tiles,
                });
            }
        }
        fill_buckets.sort_by_key(|b| b.argb);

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
        mask_tiles.sort_by_key(|t| t.argb);

        let mut whole_stroke_builders: HashMap<(u32, u32), (Vec<StrokeFigure>, Bounds2, usize)> =
            HashMap::new();
        let mut stroke_batches = Vec::with_capacity(self.stroke_builders.len());
        for ((_, _, argb, w_key), (figures, bounds, item_count)) in self.stroke_builders {
            if build_whole_lod {
                let ws = whole_stroke_builders
                    .entry((argb, w_key))
                    .or_insert_with(|| (Vec::new(), Bounds2::EMPTY, 0));
                if overview_decimate_eps > 0.0 {
                    decimate_overview_figures_into(
                        &figures,
                        overview_decimate_eps,
                        cull_subpixel_segments,
                        &mut ws.0,
                    );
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
            (dashed_figs, solid_figs, dashed_dots, solid_dots, min_period_world, bounds, item_count),
        ) in self.dashed_builders
        {
            if build_whole_lod {
                let wd = whole_dashed_builders
                    .entry((argb, w_key, p_bucket))
                    .or_insert_with(|| {
                        (
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            f64::INFINITY,
                            Bounds2::EMPTY,
                            0,
                        )
                    });
                if overview_decimate_eps > 0.0 {
                    decimate_overview_figures_into(
                        &dashed_figs,
                        overview_decimate_eps,
                        cull_subpixel_segments,
                        &mut wd.0,
                    );
                    decimate_overview_figures_into(
                        &solid_figs,
                        overview_decimate_eps,
                        cull_subpixel_segments,
                        &mut wd.1,
                    );
                } else {
                    wd.0.extend(dashed_figs.iter().cloned());
                    wd.1.extend(solid_figs.iter().cloned());
                }
                wd.2.extend_from_slice(&dashed_dots);
                wd.3.extend_from_slice(&solid_dots);
                wd.4 = wd.4.min(min_period_world);
                wd.5 = if wd.5.is_empty() {
                    bounds
                } else {
                    wd.5.union(bounds)
                };
                wd.6 += item_count;
            }
            let dashed_geometry = build_stroke_geometry(&dashed_figs);
            let solid_geometry = build_stroke_geometry(&solid_figs);
            if dashed_geometry.is_some()
                || solid_geometry.is_some()
                || !dashed_dots.is_empty()
                || !solid_dots.is_empty()
            {
                dashed_batches.push(StaticDashedBatch {
                    argb,
                    screen_width: f64::from(w_key) * 0.1,
                    min_period_world,
                    dashed_geometry,
                    solid_geometry,
                    dashed_dots,
                    solid_dots,
                    bounds,
                    item_count,
                });
            }
        }

        let mut whole_dashed_batches = Vec::with_capacity(whole_dashed_builders.len());
        for (
            (argb, w_key, _),
            (dashed_figs, solid_figs, dashed_dots, solid_dots, min_period_world, bounds, item_count),
        ) in whole_dashed_builders
        {
            let dashed_geometry = build_stroke_geometry(&dashed_figs);
            let solid_geometry = build_stroke_geometry(&solid_figs);
            if dashed_geometry.is_some()
                || solid_geometry.is_some()
                || !dashed_dots.is_empty()
                || !solid_dots.is_empty()
            {
                whole_dashed_batches.push(StaticDashedBatch {
                    argb,
                    screen_width: f64::from(w_key) * 0.1,
                    min_period_world,
                    dashed_geometry,
                    solid_geometry,
                    dashed_dots,
                    solid_dots,
                    bounds,
                    item_count,
                });
            }
        }
        dashed_batches.sort_by_key(|b| (b.argb, (b.screen_width * 10.0) as u32));
        whole_dashed_batches.sort_by_key(|b| (b.argb, (b.screen_width * 10.0) as u32));

        // Batch static text rules into retained world-space `StreamGeometry` per `(argb, thickness_bucket)`
        type RuleBatchAcc = (Vec<StrokeFigure>, f64, Bounds2);
        let mut rule_builders: HashMap<(u32, i32), RuleBatchAcc> = HashMap::new();
        for rule in &self.text_rules {
            let t_bucket = if rule.thickness_world > 1e-9 {
                (rule.thickness_world.ln() / 1.05_f64.ln()).round() as i32
            } else {
                i32::MIN
            };
            let entry = rule_builders.entry((rule.argb, t_bucket)).or_insert_with(|| {
                let tw = if t_bucket == i32::MIN {
                    0.0
                } else {
                    1.05_f64.powi(t_bucket)
                };
                (Vec::new(), tw, Bounds2::EMPTY)
            });
            entry.0.push((vec![rule.local_p0, rule.local_p1], false));
            entry.2 = if entry.2.is_empty() {
                rule.world_bounds
            } else {
                entry.2.union(rule.world_bounds)
            };
        }
        let mut text_rule_batches = Vec::with_capacity(rule_builders.len());
        for ((argb, _), (figs, thickness_world, world_bounds)) in rule_builders {
            if let Some(geometry) = build_stroke_geometry(&figs) {
                text_rule_batches.push(StaticTextRuleBatch {
                    argb,
                    thickness_world,
                    geometry,
                    world_bounds,
                });
            }
        }
        text_rule_batches.sort_by_key(|b| b.argb);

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

        let mut merged_affine_batches = Vec::with_capacity(self.merged_affine_builders.len());
        for ((argb, _, _, _, _), b) in self.merged_affine_builders {
            if b.glyphs.is_empty() {
                continue;
            }
            let glyph_run = GlyphRun::new(
                b.glyph_typeface,
                CANONICAL_AFFINE_EM,
                ReadOnlyMemory::empty(),
                GlyphInfoList::from(b.glyphs),
                Some(Point::new(0.0, 0.0)),
                0,
            );
            merged_affine_batches.push(StaticMergedAffineTextBatch {
                glyph_run,
                group_world_origin: b.group_world_origin,
                m11: b.m11,
                m12: b.m12,
                m21: b.m21,
                m22: b.m22,
                argb,
                world_bounds: b.world_bounds,
                world_height: b.world_height,
                greek_rects: b.greek_rects,
            });
        }
        merged_affine_batches.extend(self.extra_merged_affine_batches);
        merged_affine_batches.sort_by_key(|b| b.argb);

        FinalizedLayerBuckets {
            images: self.images,
            analytic_rects: self.analytic_rects,
            oriented_rects: self.oriented_rects,
            gradient_fills: self.gradient_fills,
            fill_buckets,
            stroke_batches,
            whole_stroke_batches,
            dashed_batches,
            whole_dashed_batches,
            mask_rects: self.mask_rects,
            mask_oriented_rects: self.mask_oriented_rects,
            mask_tiles,
            dots: self.dots,
            text_rules: self.text_rules,
            text_rule_batches,
            upright_texts: self.upright_texts,
            merged_upright_batches,
            affine_texts: self.affine_texts,
            merged_affine_batches,
            item_count: self.item_count,
        }
    }
}

/// Overscanned static CAD surface cache used strictly on the Skia backend (NEVER on ProGPU,
/// where `RenderTargetBitmap` forces a GPU->CPU readback) so pure-pan frames blit in `<0.5 ms`
/// at exact physical Retina resolution.
struct SkiaPanCache {
    bitmap: RenderTargetBitmap,
    pixel_w: i32,
    pixel_h: i32,
    dpi_scale: f64,
    cache_w: f64,
    cache_h: f64,
    center: Vec3,
    zoom: f64,
    rotation: f64,
    document_id: String,
    revision: i64,
    layout: String,
    scene_generation: u64,
    show_lwt: bool,
    background_argb: u32,
    item_count: usize,
    valid: bool,
}

impl Drop for SkiaPanCache {
    fn drop(&mut self) {
        self.bitmap.dispose();
    }
}

type HighlightGroupEntry = (StrokeBucketMap, Vec<(f64, f64, f64, u32)>);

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
    raw_image_cache: HashMap<String, Option<Rc<Bitmap>>>,
    image_cache: HashMap<ImageCacheKey, Option<(Rc<Bitmap>, bool)>>,
    static_cache: Option<StaticSceneCache>,
    skia_pan_cache: Option<SkiaPanCache>,
    last_frame_zoom: Option<f64>,
    last_frame_rotation: Option<f64>,
    last_frame_center: Option<Vec3>,
    stable_zoom_frames: u8,
    // Reusable scratch StreamGeometries & buffers for zero per-frame allocations
    scratch_overlay_geom: Ref<StreamGeometry>,
    scratch_overlay_geom2: Ref<StreamGeometry>,
    scratch_clip_buf_a: Vec<(f64, f64)>,
    scratch_clip_buf_b: Vec<(f64, f64)>,
    scratch_local_poly: Vec<(f64, f64)>,
    scratch_dashed_dots: Vec<StaticDot>,
    scratch_group_dashed_dots: Vec<StaticDot>,
    scratch_pushed_clips: Vec<PushedState>,
    scratch_hi_visited: HashSet<usize>,
    scratch_hi_grouped: BTreeMap<Option<usize>, HighlightGroupEntry>,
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
            raw_image_cache: HashMap::new(),
            image_cache: HashMap::new(),
            static_cache: None,
            skia_pan_cache: None,
            last_frame_zoom: None,
            last_frame_rotation: None,
            last_frame_center: None,
            stable_zoom_frames: 0,
            scratch_overlay_geom: StreamGeometry::new(),
            scratch_overlay_geom2: StreamGeometry::new(),
            scratch_clip_buf_a: Vec::new(),
            scratch_clip_buf_b: Vec::new(),
            scratch_local_poly: Vec::new(),
            scratch_dashed_dots: Vec::new(),
            scratch_group_dashed_dots: Vec::new(),
            scratch_pushed_clips: Vec::new(),
            scratch_hi_visited: HashSet::new(),
            scratch_hi_grouped: BTreeMap::new(),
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

    fn resolve_raw_image_bitmap(&mut self, file_name: &str) -> Option<Rc<Bitmap>> {
        if let Some(cached) = self.raw_image_cache.get(file_name) {
            return cached.clone();
        }
        if self.raw_image_cache.len() >= MAX_IMAGE_CACHE {
            self.raw_image_cache.clear();
        }
        let loaded = load_cad_bitmap(file_name).map(Rc::new);
        self.raw_image_cache
            .insert(file_name.to_string(), loaded.clone());
        loaded
    }

    /// Resolves a CAD raster image and bakes `(brightness, contrast, fade, bg_argb)` directly into
    /// a cached RGBA `Bitmap` matching `.NET` `SkiaRenderBackend.Appearance.cs` and
    /// `ProGpuRenderBackend`. Returns `(bitmap, adjustments_baked)`.
    fn resolve_image_bitmap_adjusted(
        &mut self,
        file_name: &str,
        brightness: i16,
        contrast: i16,
        fade: i16,
        bg_argb: u32,
    ) -> Option<(Rc<Bitmap>, bool)> {
        let bq = brightness.clamp(0, 100);
        let cq = contrast.clamp(0, 100);
        let fq = fade.clamp(0, 100);
        let key: ImageCacheKey = (file_name.to_string(), bq, cq, fq, bg_argb);
        if let Some(cached) = self.image_cache.get(&key) {
            return cached.clone();
        }
        if self.image_cache.len() >= MAX_IMAGE_CACHE {
            self.image_cache.clear();
        }
        let raw = self.resolve_raw_image_bitmap(file_name);
        let Some(raw_bmp) = raw else {
            self.image_cache.insert(key, None);
            return None;
        };
        if bq == 50 && cq == 50 && fq == 0 {
            let res = Some((raw_bmp, true));
            self.image_cache.insert(key, res.clone());
            return res;
        }
        let ps = raw_bmp.pixel_size();
        let is_readable = ps.width > 0
            && ps.height > 0
            && raw_bmp.format().is_some()
            && raw_bmp.alpha_format().is_some();
        if !is_readable {
            let res = Some((raw_bmp, false));
            self.image_cache.insert(key, res.clone());
            return res;
        }
        let wb = WriteableBitmap::new(
            ps,
            raw_bmp.dpi(),
            Some(PixelFormat::RGBA8888),
            Some(AlphaFormat::Unpremul),
        );
        {
            let fb = wb.lock();
            raw_bmp.copy_pixels_to_framebuffer(&*fb);
            let stride = fb.row_bytes().max(0) as usize;
            let row_len = (ps.width as usize) * 4;
            let height = ps.height as usize;
            let contrast_f = (f64::from(cq) / 50.0).clamp(0.0, 2.0);
            let bright_f = (f64::from(bq) - 50.0) * 2.55;
            let fade_f = f64::from(fq) / 100.0;
            let inv_fade = 1.0 - fade_f;
            let bg_r = f64::from((bg_argb >> 16) & 0xFF);
            let bg_g = f64::from((bg_argb >> 8) & 0xFF);
            let bg_b = f64::from(bg_argb & 0xFF);
            fb.with_data(&mut |bytes| {
                for y in 0..height {
                    let start = y * stride;
                    if start + row_len > bytes.len() {
                        break;
                    }
                    for px in bytes[start..start + row_len].chunks_exact_mut(4) {
                        let adj = |c: u8, bg_c: f64| -> u8 {
                            let v = ((f64::from(c) - 127.5) * contrast_f + 127.5 + bright_f)
                                .clamp(0.0, 255.0);
                            (v * inv_fade + bg_c * fade_f).round().clamp(0.0, 255.0) as u8
                        };
                        px[0] = adj(px[0], bg_r);
                        px[1] = adj(px[1], bg_g);
                        px[2] = adj(px[2], bg_b);
                    }
                }
            });
            fb.dispose();
        }
        let baked = Rc::new(Bitmap::from_ref(IBitmap::platform_impl(&wb)));
        wb.dispose();
        let res = Some((baked, true));
        self.image_cache.insert(key, res.clone());
        res
    }

    pub fn stats(&self) -> ViewportRenderStats {
        self.stats
    }

    pub fn clear_caches(&mut self) {
        self.static_cache = None;
        self.skia_pan_cache = None;
        self.last_frame_zoom = None;
        self.last_frame_rotation = None;
        self.last_frame_center = None;
        self.stable_zoom_frames = 0;
        self.glyph_cache.clear();
        self.glyph_cache_entries = 0;
        self.font_glyph_typefaces.clear();
        self.raw_image_cache.clear();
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
        // Geometric (~1%) quantization prevents continuous zoom from thrashing `MAX_PEN_CACHE`.
        let log_step = 1.01_f64.ln();
        let bucket = (clamped.ln() / log_step).round().clamp(-2000.0, 2000.0) as i32;
        let key_bits = (bucket as i64 - i64::from(i32::MIN)) as u64;
        if let Some(p) = self.pens.get(&(argb, key_bits, dash_id, hairline)) {
            return Rc::clone(p);
        }
        if self.pens.len() >= MAX_PEN_CACHE {
            self.pens.clear();
        }
        let quantized = 1.01_f64.powi(bucket);
        let brush = self.imm_brush(argb);
        let dash = self.dash_style(dash_id);
        let (cap, join) = if hairline {
            (PenLineCap::Flat, PenLineJoin::Bevel)
        } else {
            (PenLineCap::Round, PenLineJoin::Round)
        };
        let p: Rc<dyn IPen> = Rc::new(ImmutablePen::new(Some(brush), quantized, dash, cap, join, 10.0));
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
        self.draw_vector_scene_fast_with_options(
            context,
            frame,
            w,
            h,
            frame.background_argb,
            1.0,
            false,
        );
    }

    /// Backend-aware fast CAD scene renderer.
    ///
    /// On Skia (`is_skia_backend == true`), uses an overscanned Retina-DPI `RenderTargetBitmap`
    /// cache for pure-pan frames (`<0.5 ms` single-blit fast path, strictly disabled on ProGPU
    /// to avoid GPU->CPU readback) while keeping dynamic highlights and overlays live on top.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_vector_scene_fast_with_options(
        &mut self,
        context: &mut DrawingContext,
        frame: &ViewportFrameData,
        w: f64,
        h: f64,
        bg_argb: u32,
        dpi_scale: f64,
        is_skia_backend: bool,
    ) {
        let start = Instant::now();
        let vp = frame.viewport;
        let show_lwt = frame.aids.lineweight_display;
        let scene: &RenderScene = &frame.scene;
        let eff_bg = bg_argb;

        let cache_hit = self
            .static_cache
            .as_ref()
            .is_some_and(|c| c.key.matches(scene, show_lwt, eff_bg));
        if cache_hit {
            self.stats.cache_hits = self.stats.cache_hits.saturating_add(1);
        } else {
            self.ensure_glyph_typefaces();
            let key = StaticSceneKey {
                document_id: scene.document_id.clone(),
                revision: scene.revision,
                layout: scene.layout.clone(),
                scene_generation: scene.scene_generation,
                show_lwt,
                item_count: scene.items.len(),
                background_argb: eff_bg,
            };
            self.static_cache = Some(build_static_scene_cache(
                key,
                scene,
                show_lwt,
                eff_bg,
                &self.ui_glyph_typefaces,
                &mut self.font_glyph_typefaces,
            ));
            self.stats.cache_rebuilds = self.stats.cache_rebuilds.saturating_add(1);
            if let Some(ref mut pc) = self.skia_pan_cache {
                pc.valid = false;
            }
        }

        let cache = self
            .static_cache
            .take()
            .expect("static_cache initialized immediately above");

        let has_highlights = !frame.selection.is_empty()
            || frame.hover_highlight_id.is_some()
            || !frame.diff_added.is_empty()
            || !frame.diff_changed.is_empty()
            || !frame.diff_removed.is_empty();

        let zoom_same = self
            .last_frame_zoom
            .is_some_and(|z| (z - vp.zoom).abs() <= vp.zoom.abs() * 1e-9);
        let rot_same = self
            .last_frame_rotation
            .is_some_and(|r| (r - vp.rotation).abs() <= 1e-6);
        let center_moved = self.last_frame_center.is_some_and(|c| {
            (c.x - vp.center.x).abs() > 1e-9 || (c.y - vp.center.y).abs() > 1e-9
        });
        if zoom_same && rot_same {
            self.stable_zoom_frames = self.stable_zoom_frames.saturating_add(1);
        } else {
            self.stable_zoom_frames = 1;
        }
        self.last_frame_zoom = Some(vp.zoom);
        self.last_frame_rotation = Some(vp.rotation);
        self.last_frame_center = Some(vp.center);

        let mut counters = PassCounters::default();
        let scale = if dpi_scale.is_finite() && dpi_scale >= 1.0 {
            dpi_scale
        } else {
            1.0
        };
        let max_logical_w = (4096.0 / scale).floor();
        let max_logical_h = (4096.0 / scale).floor();
        let can_use_skia_pan_cache = is_skia_backend
            && vp.zoom.is_finite()
            && vp.zoom > 1e-9
            && w >= 1.0
            && h >= 1.0
            && w <= max_logical_w
            && h <= max_logical_h;

        let pan_hit = can_use_skia_pan_cache
            && scene.scene_generation != 0
            && self.skia_pan_cache.as_ref().is_some_and(|pc| {
                if !pc.valid
                    || pc.scene_generation != scene.scene_generation
                    || pc.revision != scene.revision
                    || pc.show_lwt != show_lwt
                    || pc.background_argb != eff_bg
                    || pc.item_count != scene.items.len()
                    || (pc.zoom - vp.zoom).abs() > vp.zoom.abs() * 1e-9
                    || (pc.rotation - vp.rotation).abs() > 1e-6
                    || (pc.dpi_scale - scale).abs() > 1e-4
                    || pc.document_id != scene.document_id
                    || pc.layout != scene.layout
                {
                    return false;
                }
                let sx = (vp.center.x - pc.center.x) * vp.zoom + (pc.cache_w - w) * 0.5;
                let sy = (pc.center.y - vp.center.y) * vp.zoom + (pc.cache_h - h) * 0.5;
                sx >= 0.0 && sy >= 0.0 && sx + w <= pc.cache_w + 1e-6 && sy + h <= pc.cache_h + 1e-6
            });
        // Only populate/rebuild the overscanned SkiaPanCache during active pan or once zoom &
        // rotation have stabilized across >= 2 consecutive frames so continuous wheel zoom draws
        // directly at 1× screen resolution instead of rasterizing 2× overscanned bitmaps per tick!
        let should_populate_pan_cache =
            (zoom_same && rot_same && center_moved) || self.stable_zoom_frames >= 2;

        if can_use_skia_pan_cache && (pan_hit || should_populate_pan_cache) {
            if !pan_hit {
                let margin_x = (w * 0.20)
                    .clamp(48.0, 320.0)
                    .min(((max_logical_w - w) * 0.5).max(0.0));
                let margin_y = (h * 0.20)
                    .clamp(48.0, 320.0)
                    .min(((max_logical_h - h) * 0.5).max(0.0));
                let pw = ((w + 2.0 * margin_x) * scale).ceil().clamp(1.0, 4096.0) as i32;
                let ph = ((h + 2.0 * margin_y) * scale).ceil().clamp(1.0, 4096.0) as i32;
                let cache_w = f64::from(pw) / scale;
                let cache_h = f64::from(ph) / scale;

                let mut pan_cache = match self.skia_pan_cache.take() {
                    Some(pc)
                        if pc.pixel_w == pw
                            && pc.pixel_h == ph
                            && (pc.dpi_scale - scale).abs() <= 1e-4 =>
                    {
                        pc
                    }
                    _ => SkiaPanCache {
                        bitmap: RenderTargetBitmap::with_dpi(
                            PixelSize::new(pw, ph),
                            Vector::new(96.0 * scale, 96.0 * scale),
                        ),
                        pixel_w: pw,
                        pixel_h: ph,
                        dpi_scale: scale,
                        cache_w,
                        cache_h,
                        center: vp.center,
                        zoom: vp.zoom,
                        rotation: vp.rotation,
                        document_id: String::new(),
                        revision: 0,
                        layout: String::new(),
                        scene_generation: 0,
                        show_lwt,
                        background_argb: eff_bg,
                        item_count: 0,
                        valid: false,
                    },
                };

                let cache_vp = Viewport {
                    width: cache_w,
                    height: cache_h,
                    center: vp.center,
                    zoom: vp.zoom,
                    rotation: vp.rotation,
                };
                {
                    let mut off_ctx = pan_cache.bitmap.create_drawing_context_with_clear(true);
                    draw_static_scene_passes(
                        self,
                        &mut off_ctx,
                        &cache,
                        frame,
                        cache_vp,
                        cache_w,
                        cache_h,
                        eff_bg,
                        scale,
                        false,
                        &mut counters,
                    );
                    off_ctx.dispose();
                }
                pan_cache.cache_w = cache_w;
                pan_cache.cache_h = cache_h;
                pan_cache.center = vp.center;
                pan_cache.zoom = vp.zoom;
                pan_cache.rotation = vp.rotation;
                pan_cache.document_id = scene.document_id.clone();
                pan_cache.revision = scene.revision;
                pan_cache.layout = scene.layout.clone();
                pan_cache.scene_generation = scene.scene_generation;
                pan_cache.show_lwt = show_lwt;
                pan_cache.background_argb = eff_bg;
                pan_cache.item_count = scene.items.len();
                pan_cache.valid = true;
                self.skia_pan_cache = Some(pan_cache);
            }

            if let Some(ref pc) = self.skia_pan_cache {
                let src_x_logical =
                    (vp.center.x - pc.center.x) * vp.zoom + (pc.cache_w - w) * 0.5;
                let src_y_logical =
                    (pc.center.y - vp.center.y) * vp.zoom + (pc.cache_h - h) * 0.5;
                let max_src_x = (f64::from(pc.pixel_w) - 1.0).max(0.0);
                let max_src_y = (f64::from(pc.pixel_h) - 1.0).max(0.0);
                let src_px_x = (src_x_logical * scale).round().clamp(0.0, max_src_x);
                let src_px_y = (src_y_logical * scale).round().clamp(0.0, max_src_y);
                let src_px_w = (w * scale).min(f64::from(pc.pixel_w) - src_px_x).max(1.0);
                let src_px_h = (h * scale).min(f64::from(pc.pixel_h) - src_px_y).max(1.0);
                context.draw_bitmap(
                    IBitmap::platform_impl(&pc.bitmap),
                    1.0,
                    Rect::new(src_px_x, src_px_y, src_px_w, src_px_h),
                    Rect::new(0.0, 0.0, src_px_w / scale, src_px_h / scale),
                );
                if pan_hit {
                    counters.fill_batches += 1;
                    counters.visible_items_est = scene.items.len();
                }
            }

            if has_highlights {
                draw_highlight_overlays(
                    self,
                    context,
                    &cache,
                    frame,
                    vp,
                    w,
                    h,
                    scale,
                    show_lwt,
                    true,
                    &mut counters,
                );
            }
        } else {
            draw_static_scene_passes(
                self,
                context,
                &cache,
                frame,
                vp,
                w,
                h,
                eff_bg,
                scale,
                has_highlights,
                &mut counters,
            );
            if has_highlights {
                draw_highlight_overlays(
                    self,
                    context,
                    &cache,
                    frame,
                    vp,
                    w,
                    h,
                    scale,
                    show_lwt,
                    false,
                    &mut counters,
                );
            }
        }

        self.static_cache = Some(cache);

        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let total = scene.items.len();
        let visible = counters.visible_items_est.min(total);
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
        self.stats.stroke_batches = counters.stroke_batches;
        self.stats.fill_batches = counters.fill_batches;
        self.stats.dot_instances = counters.dot_instances;
        self.stats.text_runs = counters.text_runs;
        self.stats.oversized_fills_clipped = counters.oversized_fills_clipped;
    }
}

#[derive(Default)]
struct PassCounters {
    stroke_batches: usize,
    fill_batches: usize,
    dot_instances: usize,
    text_runs: usize,
    oversized_fills_clipped: usize,
    visible_items_est: usize,
}

#[inline]
fn max_logical_path_extent(dpi_scale: f64) -> f64 {
    let s = if dpi_scale.is_finite() && dpi_scale >= 1.0 {
        dpi_scale
    } else {
        1.0
    };
    (PROGPU_MAX_PATH_RASTER_EXTENT / s).max(64.0)
}

fn sub_tile_local_bounds(
    bounds: (f64, f64, f64, f64),
    zoom: f64,
    dpi_scale: f64,
    world_matrix: &Matrix,
) -> Vec<(f64, f64, f64, f64)> {
    let (x0, y0, x1, y1) = bounds;
    let scale = if dpi_scale.is_finite() && dpi_scale >= 1.0 {
        dpi_scale
    } else {
        1.0
    };
    let max_logical = max_logical_path_extent(scale);
    let span_x = (x1 - x0) * zoom;
    let span_y = (y1 - y0) * zoom;
    if !span_x.is_finite() || !span_y.is_finite() || (span_x <= max_logical && span_y <= max_logical)
    {
        return vec![bounds];
    }
    let step = (max_logical * 0.95) / zoom.max(1e-9);
    let cols = ((x1 - x0) / step).ceil().clamp(1.0, 16.0) as usize;
    let rows = ((y1 - y0) / step).ceil().clamp(1.0, 16.0) as usize;
    let dx = (x1 - x0) / (cols as f64);
    let dy = (y1 - y0) / (rows as f64);
    let can_snap = world_matrix.m12.abs() < 1e-12
        && world_matrix.m21.abs() < 1e-12
        && world_matrix.m11.is_finite()
        && world_matrix.m22.is_finite()
        && world_matrix.m31.is_finite()
        && world_matrix.m32.is_finite()
        && world_matrix.m11.abs() > 1e-12
        && world_matrix.m22.abs() > 1e-12;

    let mut xs = Vec::with_capacity(cols + 1);
    xs.push(x0);
    for cx in 1..cols {
        let mut lx = x0 + (cx as f64) * dx;
        if can_snap {
            lx = (((lx * world_matrix.m11 + world_matrix.m31) * scale).round() / scale
                - world_matrix.m31)
                / world_matrix.m11;
            let prev = *xs.last().unwrap_or(&x0);
            lx = lx.clamp(prev, x1);
        }
        xs.push(lx);
    }
    xs.push(x1);

    let mut ys = Vec::with_capacity(rows + 1);
    ys.push(y0);
    for ry in 1..rows {
        let mut ly = y0 + (ry as f64) * dy;
        if can_snap {
            ly = (((ly * world_matrix.m22 + world_matrix.m32) * scale).round() / scale
                - world_matrix.m32)
                / world_matrix.m22;
            let prev = *ys.last().unwrap_or(&y0);
            ly = ly.clamp(prev, y1);
        }
        ys.push(ly);
    }
    ys.push(y1);

    let mut out = Vec::with_capacity(cols * rows);
    for ry in 0..rows {
        let ty0 = ys[ry];
        let ty1 = ys[ry + 1];
        if ty1 <= ty0 {
            continue;
        }
        for cx in 0..cols {
            let tx0 = xs[cx];
            let tx1 = xs[cx + 1];
            if tx1 <= tx0 {
                continue;
            }
            out.push((tx0, ty0, tx1, ty1));
        }
    }
    out
}

fn clip_chain_needs_viewport_tiling(
    clips: &[CachedClip],
    vp: Viewport,
    local_bounds: (f64, f64, f64, f64),
    dpi_scale: f64,
) -> bool {
    let max_logical = max_logical_path_extent(dpi_scale);
    let (vx0, vy0, vx1, vy1) = local_bounds;
    if (vx1 - vx0) * vp.zoom <= max_logical && (vy1 - vy0) * vp.zoom <= max_logical {
        return false;
    }
    clips.iter().any(|c| match c {
        CachedClip::Rect { .. } => false,
        CachedClip::InvertedPolygon { .. } => true,
        CachedClip::Polygon { world_bounds, .. } => {
            world_bounds.width() * vp.zoom > max_logical
                || world_bounds.height() * vp.zoom > max_logical
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn draw_fill_buckets(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    scene: &RenderScene,
    fill_buckets: &[StaticFillColorBucket],
    use_whole_lod: bool,
    vp: Viewport,
    visible_world: Bounds2,
    origin: Vec3,
    local_clip_rect: (f64, f64, f64, f64),
    dpi_scale: f64,
    count_visible_items: bool,
    counters: &mut PassCounters,
) {
    let scale = dpi_scale.max(1.0);
    let max_logical = max_logical_path_extent(scale);
    let max_whole_area = MAX_WHOLE_FILL_SCREEN_AREA / (scale * scale);
    let mut last_fill_argb: Option<u32> = None;
    let mut last_fill_brush: Option<Rc<dyn IBrush>> = None;
    for bucket in fill_buckets {
        if !bounds_intersects(bucket.world_bounds, visible_world) {
            continue;
        }
        if use_whole_lod
            && let Some(ref whole) = bucket.whole
        {
            let sw = whole.world_bounds.width() * vp.zoom;
            let sh = whole.world_bounds.height() * vp.zoom;
            if sw <= max_logical && sh <= max_logical && (sw * sh) <= max_whole_area {
                if last_fill_argb != Some(whole.argb) {
                    last_fill_brush = Some(state.brush(whole.argb));
                    last_fill_argb = Some(whole.argb);
                }
                if let Some(ref brush) = last_fill_brush {
                    let base: &Ref<Geometry> = whole.geometry.upcast_ref();
                    context.draw_geometry(Some(brush), None, base);
                    counters.fill_batches += 1;
                    if count_visible_items {
                        counters.visible_items_est += whole.regions.len();
                    }
                }
                continue;
            }
        }
        for tile in &bucket.tiles {
            if !bounds_intersects(tile.world_bounds, visible_world) {
                continue;
            }
            let sw = tile.world_bounds.width() * vp.zoom;
            let sh = tile.world_bounds.height() * vp.zoom;
            if sw <= max_logical && sh <= max_logical {
                if last_fill_argb != Some(tile.argb) {
                    last_fill_brush = Some(state.brush(tile.argb));
                    last_fill_argb = Some(tile.argb);
                }
                if let Some(ref brush) = last_fill_brush {
                    let base: &Ref<Geometry> = tile.geometry.upcast_ref();
                    context.draw_geometry(Some(brush), None, base);
                    counters.fill_batches += 1;
                    if count_visible_items {
                        counters.visible_items_est += tile.regions.len();
                    }
                }
            } else {
                draw_oversized_tile_regions_local(
                    state,
                    context,
                    scene,
                    &tile.regions,
                    vp,
                    visible_world,
                    origin,
                    local_clip_rect,
                    scale,
                    counters,
                );
            }
        }
    }
}

fn push_cached_clip_chain(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    clips: &[CachedClip],
    vp: Viewport,
    visible_world: Bounds2,
    local_inv_clip_bounds: (f64, f64, f64, f64),
    dpi_scale: f64,
) -> usize {
    let mark = state.scratch_pushed_clips.len();
    let max_logical = max_logical_path_extent(dpi_scale);
    let (vx0, vy0, vx1, vy1) = local_inv_clip_bounds;
    for clip in clips {
        match clip {
            CachedClip::Rect { local_rect } => {
                state.scratch_pushed_clips.push(context.push_clip(*local_rect));
            }
            CachedClip::Polygon {
                geometry,
                rings_local,
                world_bounds,
            } => {
                let sw = world_bounds.width() * vp.zoom;
                let sh = world_bounds.height() * vp.zoom;
                if sw <= max_logical && sh <= max_logical {
                    let base: &Ref<Geometry> = geometry.upcast_ref();
                    state.scratch_pushed_clips.push(context.push_geometry_clip(base));
                } else {
                    let geom = StreamGeometry::new();
                    let mut any_ring = false;
                    {
                        let mut gctx = geom.open();
                        gctx.set_fill_rule(FillRule::EvenOdd);
                        for ring in rings_local {
                            if !clip_polygon_to_rect_into(
                                ring,
                                vx0,
                                vy0,
                                vx1,
                                vy1,
                                &mut state.scratch_clip_buf_a,
                                &mut state.scratch_clip_buf_b,
                            ) {
                                continue;
                            }
                            let clipped = &state.scratch_clip_buf_a;
                            if clipped.len() < 3 {
                                continue;
                            }
                            gctx.begin_figure(Point::new(clipped[0].0, clipped[0].1), true);
                            for &(px, py) in &clipped[1..] {
                                gctx.line_to(Point::new(px, py), true);
                            }
                            gctx.end_figure(true);
                            any_ring = true;
                        }
                    }
                    if any_ring {
                        let base: &Ref<Geometry> = geom.upcast_ref();
                        state.scratch_pushed_clips.push(context.push_geometry_clip(base));
                    } else {
                        state
                            .scratch_pushed_clips
                            .push(context.push_clip(Rect::new(vx0, vy0, 0.0, 0.0)));
                    }
                }
            }
            CachedClip::InvertedPolygon {
                holes_local,
                hole_world_bounds,
            } => {
                if !bounds_intersects(*hole_world_bounds, visible_world) {
                    continue;
                }
                let geom = StreamGeometry::new();
                let mut any_hole = false;
                {
                    let mut gctx = geom.open();
                    gctx.set_fill_rule(FillRule::EvenOdd);
                    for hole_local in holes_local {
                        if !clip_polygon_to_rect_into(
                            hole_local,
                            vx0,
                            vy0,
                            vx1,
                            vy1,
                            &mut state.scratch_clip_buf_a,
                            &mut state.scratch_clip_buf_b,
                        ) {
                            continue;
                        }
                        let hole = &state.scratch_clip_buf_a;
                        if hole.len() < 3 {
                            continue;
                        }
                        if !any_hole {
                            // Build EvenOdd inverted mask bounded tightly to the active local rect
                            // (<= max_logical / zoom) so it never exceeds ProGPU's 4092px atlas limit.
                            gctx.begin_figure(Point::new(vx0, vy0), true);
                            gctx.lines_to(
                                &[
                                    Point::new(vx1, vy0),
                                    Point::new(vx1, vy1),
                                    Point::new(vx0, vy1),
                                ],
                                true,
                            );
                            gctx.end_figure(true);
                            any_hole = true;
                        }
                        gctx.begin_figure(Point::new(hole[0].0, hole[0].1), true);
                        for &(hx, hy) in &hole[1..] {
                            gctx.line_to(Point::new(hx, hy), true);
                        }
                        gctx.end_figure(true);
                    }
                }
                if any_hole {
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    state.scratch_pushed_clips.push(context.push_geometry_clip(base));
                }
            }
        }
    }
    mark
}

#[inline]
fn pop_cached_clips(state: &mut ViewportRendererState, context: &mut DrawingContext, mark: usize) {
    while state.scratch_pushed_clips.len() > mark {
        if let Some(tok) = state.scratch_pushed_clips.pop() {
            context.pop(tok);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_static_clip_group_inner(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    cache: &StaticSceneCache,
    group: &StaticClipGroup,
    frame: &ViewportFrameData,
    vp: Viewport,
    w: f64,
    h: f64,
    bg_argb: u32,
    dpi_scale: f64,
    visible_world: Bounds2,
    local_clip_rect: (f64, f64, f64, f64),
    local_inv_clip: (f64, f64, f64, f64),
    world_matrix: Matrix,
    world_matrix_inv: Matrix,
    check_highlights: bool,
    group_active_dots: &mut Vec<StaticDot>,
    counters: &mut PassCounters,
) {
    let scene: &RenderScene = &frame.scene;
    let max_logical = max_logical_path_extent(dpi_scale);
    let clip_mark = push_cached_clip_chain(
        state,
        context,
        &group.clips,
        vp,
        visible_world,
        local_inv_clip,
        dpi_scale,
    );
    let group_use_whole_lod = !cache.grid_enabled
        || scene_visibility_ratio(group.world_bounds, visible_world)
            >= WHOLE_SCENE_VISIBILITY_THRESHOLD;

    draw_static_images(
        state,
        context,
        &group.images,
        vp,
        visible_world,
        local_inv_clip,
        world_matrix,
        bg_argb,
        dpi_scale,
        &mut counters.visible_items_est,
    );

    let mut grp_rect_argb: Option<u32> = None;
    let mut grp_rect_brush: Option<Rc<dyn IBrush>> = None;
    for ar in &group.analytic_rects {
        if !bounds_intersects(ar.world_bounds, visible_world) {
            continue;
        }
        if grp_rect_argb != Some(ar.argb) {
            grp_rect_brush = Some(state.brush(ar.argb));
            grp_rect_argb = Some(ar.argb);
        }
        if let Some(ref brush) = grp_rect_brush {
            context.fill_rectangle(brush, ar.local_rect, 0.0);
            counters.fill_batches += 1;
        }
    }
    for or in &group.oriented_rects {
        if !bounds_intersects(or.world_bounds, visible_world) {
            continue;
        }
        if grp_rect_argb != Some(or.argb) {
            grp_rect_brush = Some(state.brush(or.argb));
            grp_rect_argb = Some(or.argb);
        }
        if let Some(ref brush) = grp_rect_brush {
            let pushed = context.push_transform(or.local_transform);
            context.fill_rectangle(brush, or.local_rect, 0.0);
            context.pop(pushed);
            counters.fill_batches += 1;
        }
    }
    for gf in &group.gradient_fills {
        if !bounds_intersects(gf.world_bounds, visible_world) {
            continue;
        }
        let sw = gf.world_bounds.width() * vp.zoom;
        let sh = gf.world_bounds.height() * vp.zoom;
        if sw > max_logical || sh > max_logical {
            if let Some(item) = scene.items.get(gf.item_index)
                && let Some(region) = item.regions.get(gf.region_index)
                && draw_clipped_local_region(
                    state,
                    context,
                    &region.contours,
                    region.fill_rule,
                    0,
                    Some(Rc::clone(&gf.brush)),
                    cache.origin,
                    vp,
                    local_clip_rect,
                    dpi_scale,
                )
            {
                counters.fill_batches += 1;
                counters.oversized_fills_clipped += 1;
            }
            continue;
        }
        let base: &Ref<Geometry> = gf.geometry.upcast_ref();
        context.draw_geometry(Some(&gf.brush), None, base);
        counters.fill_batches += 1;
    }
    draw_fill_buckets(
        state,
        context,
        scene,
        &group.fill_buckets,
        group_use_whole_lod,
        vp,
        visible_world,
        cache.origin,
        local_clip_rect,
        dpi_scale,
        false,
        counters,
    );
    let group_strokes = if group_use_whole_lod && !group.whole_stroke_batches.is_empty() {
        &group.whole_stroke_batches
    } else {
        &group.stroke_batches
    };
    let mut grp_stroke_key: Option<(u32, u64)> = None;
    let mut grp_stroke_pen: Option<Rc<dyn IPen>> = None;
    for batch in group_strokes {
        if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
            continue;
        }
        let pkey = (batch.argb, batch.screen_width.to_bits());
        if grp_stroke_key != Some(pkey) {
            grp_stroke_pen = Some(state.cad_world_pen(
                batch.argb,
                batch.screen_width,
                batch.screen_width / vp.zoom,
            ));
            grp_stroke_key = Some(pkey);
        }
        if let Some(ref pen) = grp_stroke_pen {
            let base: &Ref<Geometry> = batch.geometry.upcast_ref();
            context.draw_geometry(None, Some(pen), base);
            counters.stroke_batches += 1;
        }
    }
    group_active_dots.clear();
    let group_dashed = if group_use_whole_lod && !group.whole_dashed_batches.is_empty() {
        &group.whole_dashed_batches
    } else {
        &group.dashed_batches
    };
    for batch in group_dashed {
        if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
            continue;
        }
        let pkey = (batch.argb, batch.screen_width.to_bits());
        if grp_stroke_key != Some(pkey) {
            grp_stroke_pen = Some(state.cad_world_pen(
                batch.argb,
                batch.screen_width,
                batch.screen_width / vp.zoom,
            ));
            grp_stroke_key = Some(pkey);
        }
        let use_dashed = batch.min_period_world * vp.zoom >= 2.5;
        let geom_opt = if use_dashed {
            if !batch.dashed_dots.is_empty() {
                group_active_dots.extend_from_slice(&batch.dashed_dots);
            }
            batch.dashed_geometry.as_ref()
        } else {
            if !batch.solid_dots.is_empty() {
                group_active_dots.extend_from_slice(&batch.solid_dots);
            }
            batch.solid_geometry.as_ref()
        };
        if let (Some(pen), Some(geom)) = (grp_stroke_pen.as_ref(), geom_opt) {
            let base: &Ref<Geometry> = geom.upcast_ref();
            context.draw_geometry(None, Some(pen), base);
            counters.stroke_batches += 1;
        }
    }

    // Group dots render BEFORE group background masks so Wipeouts/MText masks cleanly occlude dots!
    if !group.dots.is_empty() || !group_active_dots.is_empty() {
        let pushed_inv = context.push_transform(world_matrix_inv);
        draw_static_dot_slice(state, context, &group.dots, vp, w, h, &mut counters.dot_instances);
        draw_static_dot_slice(
            state,
            context,
            group_active_dots,
            vp,
            w,
            h,
            &mut counters.dot_instances,
        );
        context.pop(pushed_inv);
    }

    let mut grp_mask_argb: Option<u32> = None;
    let mut grp_mask_brush: Option<Rc<dyn IBrush>> = None;
    for mr in &group.mask_rects {
        if !bounds_intersects(mr.world_bounds, visible_world) {
            continue;
        }
        if grp_mask_argb != Some(mr.argb) {
            grp_mask_brush = Some(state.brush(mr.argb));
            grp_mask_argb = Some(mr.argb);
        }
        if let Some(ref brush) = grp_mask_brush {
            context.fill_rectangle(brush, mr.local_rect, 0.0);
            counters.fill_batches += 1;
        }
    }
    for mor in &group.mask_oriented_rects {
        if !bounds_intersects(mor.world_bounds, visible_world) {
            continue;
        }
        if grp_mask_argb != Some(mor.argb) {
            grp_mask_brush = Some(state.brush(mor.argb));
            grp_mask_argb = Some(mor.argb);
        }
        if let Some(ref brush) = grp_mask_brush {
            let pushed = context.push_transform(mor.local_transform);
            context.fill_rectangle(brush, mor.local_rect, 0.0);
            context.pop(pushed);
            counters.fill_batches += 1;
        }
    }
    for tile in &group.mask_tiles {
        if !bounds_intersects(tile.world_bounds, visible_world) {
            continue;
        }
        let sw = tile.world_bounds.width() * vp.zoom;
        let sh = tile.world_bounds.height() * vp.zoom;
        if sw <= max_logical && sh <= max_logical {
            if grp_mask_argb != Some(tile.argb) {
                grp_mask_brush = Some(state.brush(tile.argb));
                grp_mask_argb = Some(tile.argb);
            }
            if let Some(ref brush) = grp_mask_brush {
                let base: &Ref<Geometry> = tile.geometry.upcast_ref();
                context.draw_geometry(Some(brush), None, base);
                counters.fill_batches += 1;
            }
        } else {
            draw_oversized_tile_regions_local(
                state,
                context,
                scene,
                &tile.regions,
                vp,
                visible_world,
                cache.origin,
                local_clip_rect,
                dpi_scale,
                counters,
            );
        }
    }
    if !group.text_rules.is_empty() {
        draw_static_text_rules(
            state,
            context,
            &group.text_rules,
            &group.text_rule_batches,
            frame,
            vp,
            visible_world,
            check_highlights,
        );
    }

    // Screen-space pre-shaped text inside the SAME clip scope via `world_matrix_inv`
    if !group.upright_texts.is_empty() || !group.affine_texts.is_empty() {
        let pushed_inv = context.push_transform(world_matrix_inv);
        counters.text_runs += draw_preshaped_text_group(
            state,
            context,
            &group.upright_texts,
            &group.merged_upright_batches,
            &group.affine_texts,
            &group.merged_affine_batches,
            cache.origin,
            cache.text_unit_scale,
            frame,
            vp,
            visible_world,
            check_highlights,
        );
        context.pop(pushed_inv);
    }

    pop_cached_clips(state, context, clip_mark);
}

#[allow(clippy::too_many_arguments)]
fn draw_static_clip_group(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    cache: &StaticSceneCache,
    group: &StaticClipGroup,
    frame: &ViewportFrameData,
    vp: Viewport,
    w: f64,
    h: f64,
    bg_argb: u32,
    dpi_scale: f64,
    visible_world: Bounds2,
    local_clip_rect: (f64, f64, f64, f64),
    local_inv_clip: (f64, f64, f64, f64),
    world_matrix: Matrix,
    world_matrix_inv: Matrix,
    check_highlights: bool,
    group_active_dots: &mut Vec<StaticDot>,
    counters: &mut PassCounters,
) {
    if !bounds_intersects(group.world_bounds, visible_world) {
        return;
    }
    if clip_chain_needs_viewport_tiling(&group.clips, vp, local_inv_clip, dpi_scale) {
        let pad = 16.0 / vp.zoom.max(1e-9);
        let mut drew_any_tile = false;
        for tile_bounds in sub_tile_local_bounds(local_inv_clip, vp.zoom, dpi_scale, &world_matrix)
        {
            let (tx0, ty0, tx1, ty1) = tile_bounds;
            let tile_visible_world = Bounds2::new(
                tx0 + cache.origin.x - pad,
                ty0 + cache.origin.y - pad,
                tx1 + cache.origin.x + pad,
                ty1 + cache.origin.y + pad,
            );
            if !bounds_intersects(group.world_bounds, tile_visible_world) {
                continue;
            }
            drew_any_tile = true;
            let tok = context.push_clip(Rect::new(tx0, ty0, tx1 - tx0, ty1 - ty0));
            draw_static_clip_group_inner(
                state,
                context,
                cache,
                group,
                frame,
                vp,
                w,
                h,
                bg_argb,
                dpi_scale,
                tile_visible_world,
                tile_bounds,
                tile_bounds,
                world_matrix,
                world_matrix_inv,
                check_highlights,
                group_active_dots,
                counters,
            );
            context.pop(tok);
        }
        if drew_any_tile {
            counters.visible_items_est += group.item_count;
        }
    } else {
        draw_static_clip_group_inner(
            state,
            context,
            cache,
            group,
            frame,
            vp,
            w,
            h,
            bg_argb,
            dpi_scale,
            visible_world,
            local_clip_rect,
            local_inv_clip,
            world_matrix,
            world_matrix_inv,
            check_highlights,
            group_active_dots,
            counters,
        );
        counters.visible_items_est += group.item_count;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_static_scene_passes(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    cache: &StaticSceneCache,
    frame: &ViewportFrameData,
    vp: Viewport,
    w: f64,
    h: f64,
    bg_argb: u32,
    dpi_scale: f64,
    check_highlights: bool,
    counters: &mut PassCounters,
) {
    let scene: &RenderScene = &frame.scene;
    let scale = dpi_scale.max(1.0);
    let max_logical = max_logical_path_extent(scale);
    let visible_world = visible_world_bounds(vp, w, h);
    let local_clip_rect = local_viewport_clip_rect(vp, cache.origin, w, h);
    let local_inv_clip = local_inverted_clip_bounds(vp, cache.origin, w, h);
    let use_whole_lod = !cache.grid_enabled
        || scene_visibility_ratio(cache.scene_bounds, visible_world)
            >= WHOLE_SCENE_VISIBILITY_THRESHOLD;
    let mut active_dashed_dots = std::mem::take(&mut state.scratch_dashed_dots);
    active_dashed_dots.clear();
    let mut group_active_dots = std::mem::take(&mut state.scratch_group_dashed_dots);
    group_active_dots.clear();

    // 1. Retained World-Space Pass (single Matrix transform — ZERO vertex projection!)
    if vp.zoom.is_finite() && vp.zoom > 1e-9 {
        let world_matrix = world_local_to_screen_matrix(vp, cache.origin);
        let world_matrix_inv = world_local_to_screen_matrix_inv(world_matrix);
        let pushed_world = context.push_transform(world_matrix);

        // 1a0. Raster images (`IMAGE` / `OLE2FRAME` previews) drawn behind vectors
        draw_static_images(
            state,
            context,
            &cache.images,
            vp,
            visible_world,
            local_inv_clip,
            world_matrix,
            bg_argb,
            scale,
            &mut counters.visible_items_est,
        );

        // 1a. Analytic solid rectangle fills (ProGPU coalesces 4,096 quads/draw call, no 4092px cap!)
        let mut last_rect_argb: Option<u32> = None;
        let mut last_rect_brush: Option<Rc<dyn IBrush>> = None;
        for ar in &cache.analytic_rects {
            if !bounds_intersects(ar.world_bounds, visible_world) {
                continue;
            }
            if last_rect_argb != Some(ar.argb) {
                last_rect_brush = Some(state.brush(ar.argb));
                last_rect_argb = Some(ar.argb);
            }
            if let Some(ref brush) = last_rect_brush {
                context.fill_rectangle(brush, ar.local_rect, 0.0);
                counters.fill_batches += 1;
                counters.visible_items_est += 1;
            }
        }
        for or in &cache.oriented_rects {
            if !bounds_intersects(or.world_bounds, visible_world) {
                continue;
            }
            if last_rect_argb != Some(or.argb) {
                last_rect_brush = Some(state.brush(or.argb));
                last_rect_argb = Some(or.argb);
            }
            if let Some(ref brush) = last_rect_brush {
                let pushed = context.push_transform(or.local_transform);
                context.fill_rectangle(brush, or.local_rect, 0.0);
                context.pop(pushed);
                counters.fill_batches += 1;
                counters.visible_items_est += 1;
            }
        }

        // 1b. Gradient fills (oversized > max_logical clipped in LOCAL world space so gradient transform stays exact!)
        for gf in &cache.gradient_fills {
            if !bounds_intersects(gf.world_bounds, visible_world) {
                continue;
            }
            let sw = gf.world_bounds.width() * vp.zoom;
            let sh = gf.world_bounds.height() * vp.zoom;
            if sw > max_logical || sh > max_logical {
                if let Some(item) = scene.items.get(gf.item_index)
                    && let Some(region) = item.regions.get(gf.region_index)
                    && draw_clipped_local_region(
                        state,
                        context,
                        &region.contours,
                        region.fill_rule,
                        0,
                        Some(Rc::clone(&gf.brush)),
                        cache.origin,
                        vp,
                        local_clip_rect,
                        scale,
                    )
                {
                    counters.fill_batches += 1;
                    counters.oversized_fills_clipped += 1;
                    counters.visible_items_est += 1;
                }
                continue;
            }
            let base: &Ref<Geometry> = gf.geometry.upcast_ref();
            context.draw_geometry(Some(&gf.brush), None, base);
            counters.fill_batches += 1;
            counters.visible_items_est += 1;
        }

        // 1c. Per-bucket Dual-LOD filled regions
        draw_fill_buckets(
            state,
            context,
            scene,
            &cache.fill_buckets,
            use_whole_lod,
            vp,
            visible_world,
            cache.origin,
            local_clip_rect,
            scale,
            true,
            counters,
        );

        // 1d. Dual-LOD static stroke batches (hoisted pen lookup on sorted batches)
        let active_strokes = if use_whole_lod && !cache.whole_stroke_batches.is_empty() {
            &cache.whole_stroke_batches
        } else {
            &cache.stroke_batches
        };
        let mut last_stroke_key: Option<(u32, u64)> = None;
        let mut last_stroke_pen: Option<Rc<dyn IPen>> = None;
        for batch in active_strokes {
            if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                continue;
            }
            let pkey = (batch.argb, batch.screen_width.to_bits());
            if last_stroke_key != Some(pkey) {
                let world_thickness = batch.screen_width / vp.zoom;
                last_stroke_pen = Some(state.cad_world_pen(batch.argb, batch.screen_width, world_thickness));
                last_stroke_key = Some(pkey);
            }
            if let Some(ref pen) = last_stroke_pen {
                let base: &Ref<Geometry> = batch.geometry.upcast_ref();
                context.draw_geometry(None, Some(pen), base);
                counters.stroke_batches += 1;
                counters.visible_items_est += batch.item_count;
            }
        }

        // 1e. Dual-LOD pre-compiled world-space dashed stroke batches (with separate dashed/solid dots)
        let active_dashed = if use_whole_lod && !cache.whole_dashed_batches.is_empty() {
            &cache.whole_dashed_batches
        } else {
            &cache.dashed_batches
        };
        for batch in active_dashed {
            if !batch.bounds.is_empty() && !bounds_intersects(batch.bounds, visible_world) {
                continue;
            }
            let pkey = (batch.argb, batch.screen_width.to_bits());
            if last_stroke_key != Some(pkey) {
                let world_thickness = batch.screen_width / vp.zoom;
                last_stroke_pen = Some(state.cad_world_pen(batch.argb, batch.screen_width, world_thickness));
                last_stroke_key = Some(pkey);
            }
            let use_dashed = batch.min_period_world * vp.zoom >= 2.5;
            let geom_opt = if use_dashed {
                if !batch.dashed_dots.is_empty() {
                    active_dashed_dots.extend_from_slice(&batch.dashed_dots);
                }
                batch.dashed_geometry.as_ref()
            } else {
                if !batch.solid_dots.is_empty() {
                    active_dashed_dots.extend_from_slice(&batch.solid_dots);
                }
                batch.solid_geometry.as_ref()
            };
            if let (Some(pen), Some(geom)) = (last_stroke_pen.as_ref(), geom_opt) {
                let base: &Ref<Geometry> = geom.upcast_ref();
                context.draw_geometry(None, Some(pen), base);
                counters.stroke_batches += 1;
                counters.visible_items_est += batch.item_count;
            }
        }

        // 1f. Retained Paper-Space / XCLIP Groups (drawn BEFORE unclipped Wipeouts/MText masks
        //     so paper-space Wipeouts/MText masks cleanly occlude paper-space viewports).
        for group in &cache.clip_groups {
            if group.after_unclipped_masks {
                continue;
            }
            draw_static_clip_group(
                state,
                context,
                cache,
                group,
                frame,
                vp,
                w,
                h,
                bg_argb,
                scale,
                visible_world,
                local_clip_rect,
                local_inv_clip,
                world_matrix,
                world_matrix_inv,
                check_highlights,
                &mut group_active_dots,
                counters,
            );
        }

        // 1f2. Unclipped analytic dots & pure-DOT/dashed dots render BEFORE unclipped background
        //      masks (`1g`) so Wipeouts and MText masks properly occlude them!
        if !cache.dots.is_empty() || !active_dashed_dots.is_empty() {
            let pushed_inv = context.push_transform(world_matrix_inv);
            draw_static_dot_slice(state, context, &cache.dots, vp, w, h, &mut counters.dot_instances);
            draw_static_dot_slice(
                state,
                context,
                &active_dashed_dots,
                vp,
                w,
                h,
                &mut counters.dot_instances,
            );
            context.pop(pushed_inv);
        }

        // 1g. Unclipped background masks (Wipeout / MText masks) render AFTER `clip_groups` & dots
        //     and BEFORE unclipped text rules, `text_clip`-only groups, and unclipped text!
        let mut last_mask_argb: Option<u32> = None;
        let mut last_mask_brush: Option<Rc<dyn IBrush>> = None;
        for mr in &cache.mask_rects {
            if !bounds_intersects(mr.world_bounds, visible_world) {
                continue;
            }
            if last_mask_argb != Some(mr.argb) {
                last_mask_brush = Some(state.brush(mr.argb));
                last_mask_argb = Some(mr.argb);
            }
            if let Some(ref brush) = last_mask_brush {
                context.fill_rectangle(brush, mr.local_rect, 0.0);
                counters.fill_batches += 1;
            }
        }
        for mor in &cache.mask_oriented_rects {
            if !bounds_intersects(mor.world_bounds, visible_world) {
                continue;
            }
            if last_mask_argb != Some(mor.argb) {
                last_mask_brush = Some(state.brush(mor.argb));
                last_mask_argb = Some(mor.argb);
            }
            if let Some(ref brush) = last_mask_brush {
                let pushed = context.push_transform(mor.local_transform);
                context.fill_rectangle(brush, mor.local_rect, 0.0);
                context.pop(pushed);
                counters.fill_batches += 1;
            }
        }
        for tile in &cache.mask_tiles {
            if !bounds_intersects(tile.world_bounds, visible_world) {
                continue;
            }
            let sw = tile.world_bounds.width() * vp.zoom;
            let sh = tile.world_bounds.height() * vp.zoom;
            if sw <= max_logical && sh <= max_logical {
                if last_mask_argb != Some(tile.argb) {
                    last_mask_brush = Some(state.brush(tile.argb));
                    last_mask_argb = Some(tile.argb);
                }
                if let Some(ref brush) = last_mask_brush {
                    let base: &Ref<Geometry> = tile.geometry.upcast_ref();
                    context.draw_geometry(Some(brush), None, base);
                    counters.fill_batches += 1;
                }
            } else {
                draw_oversized_tile_regions_local(
                    state,
                    context,
                    scene,
                    &tile.regions,
                    vp,
                    visible_world,
                    cache.origin,
                    local_clip_rect,
                    scale,
                    counters,
                );
            }
        }

        // 1h. Unclipped CAD text rules AND unclipped items' `text_clip` text/rule groups
        //     (drawn AFTER `1g` so MText background masks never erase their own clipped text!)
        if !cache.text_rules.is_empty() {
            draw_static_text_rules(
                state,
                context,
                &cache.text_rules,
                &cache.text_rule_batches,
                frame,
                vp,
                visible_world,
                check_highlights,
            );
        }
        for group in &cache.clip_groups {
            if !group.after_unclipped_masks {
                continue;
            }
            draw_static_clip_group(
                state,
                context,
                cache,
                group,
                frame,
                vp,
                w,
                h,
                bg_argb,
                scale,
                visible_world,
                local_clip_rect,
                local_inv_clip,
                world_matrix,
                world_matrix_inv,
                check_highlights,
                &mut group_active_dots,
                counters,
            );
        }

        context.pop(pushed_world);
    }

    // 5. Unclipped Pre-Shaped World-Space CAD Text Pass (coalesced upright + coalesced affine batches!)
    let unclipped_runs = draw_preshaped_text_group(
        state,
        context,
        &cache.upright_texts,
        &cache.merged_upright_batches,
        &cache.affine_texts,
        &cache.merged_affine_batches,
        cache.origin,
        cache.text_unit_scale,
        frame,
        vp,
        visible_world,
        check_highlights,
    );
    counters.text_runs += unclipped_runs;
    counters.visible_items_est += unclipped_runs;

    active_dashed_dots.clear();
    state.scratch_dashed_dots = active_dashed_dots;
    group_active_dots.clear();
    state.scratch_group_dashed_dots = group_active_dots;
}

#[allow(clippy::too_many_arguments)]
fn draw_highlight_overlays(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    cache: &StaticSceneCache,
    frame: &ViewportFrameData,
    vp: Viewport,
    w: f64,
    h: f64,
    dpi_scale: f64,
    show_lwt: bool,
    include_highlighted_text: bool,
    counters: &mut PassCounters,
) {
    let scene: &RenderScene = &frame.scene;
    let scale = dpi_scale.max(1.0);
    let visible_world = visible_world_bounds(vp, w, h);
    let local_inv_clip = local_inverted_clip_bounds(vp, cache.origin, w, h);
    let mut visited = std::mem::take(&mut state.scratch_hi_visited);
    visited.clear();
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

    // Group highlighted strokes & dots by each item's enclosing clip group so selection/hover
    // overlays never spill outside paper-space viewports or XCLIP boundaries!
    let mut grouped_hi = std::mem::take(&mut state.scratch_hi_grouped);
    grouped_hi.clear();
    for &idx in &visited {
        let Some(item) = scene.items.get(idx) else {
            continue;
        };
        if !bounds_intersects(item.bounds, visible_world) {
            continue;
        }
        let clip_grp = cache.item_clip_group.get(idx).copied().flatten();
        let (hi_buckets, hi_dots) = grouped_hi.entry(clip_grp).or_default();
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
            append_screen_contour(c, vp, argb, w_key, dot_r, hi_buckets, hi_dots);
        }
    }

    let world_matrix = world_local_to_screen_matrix(vp, cache.origin);
    let world_matrix_inv = world_local_to_screen_matrix_inv(world_matrix);
    let tile_pad = 16.0 / vp.zoom.max(1e-9);

    for (clip_grp, (hi_buckets, hi_dots)) in &grouped_hi {
        let group_opt = clip_grp.and_then(|g_idx| cache.clip_groups.get(g_idx));
        let tiles: Vec<Option<(f64, f64, f64, f64)>> = if let Some(group) = group_opt
            && clip_chain_needs_viewport_tiling(&group.clips, vp, local_inv_clip, scale)
        {
            sub_tile_local_bounds(local_inv_clip, vp.zoom, scale, &world_matrix)
                .into_iter()
                .map(Some)
                .collect()
        } else {
            vec![None]
        };
        let multi_tile = tiles.len() > 1;
        let prebuilt_geoms: Vec<(Rc<dyn IPen>, Ref<StreamGeometry>)> = if multi_tile {
            let mut geoms = Vec::with_capacity(hi_buckets.len());
            for (&(argb, w_key), figures) in hi_buckets {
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
                if has_any {
                    geoms.push((state.pen(argb, f64::from(w_key) * 0.1), geom));
                }
            }
            geoms
        } else {
            Vec::new()
        };

        for tile_opt in tiles {
            let pushed_clip_scope = if let Some(group) = group_opt {
                let (tile_visible, tile_inv_clip, tile_rect) = if let Some(tb) = tile_opt {
                    let (tx0, ty0, tx1, ty1) = tb;
                    let tile_world = Bounds2::new(
                        tx0 + cache.origin.x - tile_pad,
                        ty0 + cache.origin.y - tile_pad,
                        tx1 + cache.origin.x + tile_pad,
                        ty1 + cache.origin.y + tile_pad,
                    );
                    if !bounds_intersects(group.world_bounds, tile_world) {
                        continue;
                    }
                    (tile_world, tb, Some(Rect::new(tx0, ty0, tx1 - tx0, ty1 - ty0)))
                } else {
                    (visible_world, local_inv_clip, None)
                };
                let tok_world = context.push_transform(world_matrix);
                let tok_tile = tile_rect.map(|r| context.push_clip(r));
                let clip_mark = push_cached_clip_chain(
                    state,
                    context,
                    &group.clips,
                    vp,
                    tile_visible,
                    tile_inv_clip,
                    scale,
                );
                let tok_inv = context.push_transform(world_matrix_inv);
                Some((tok_world, tok_tile, clip_mark, tok_inv))
            } else {
                None
            };
            if multi_tile {
                for (pen, geom) in &prebuilt_geoms {
                    let base: &Ref<Geometry> = geom.upcast_ref();
                    context.draw_geometry(None, Some(pen), base);
                    counters.stroke_batches += 1;
                }
            } else {
                for (&(argb, w_key), figures) in hi_buckets {
                    if write_figures_into_geom(&state.scratch_overlay_geom, figures) {
                        let pen = state.pen(argb, f64::from(w_key) * 0.1);
                        let base: &Ref<Geometry> = state.scratch_overlay_geom.upcast_ref();
                        context.draw_geometry(None, Some(&pen), base);
                        counters.stroke_batches += 1;
                    }
                }
            }
            let mut last_dot_argb: Option<u32> = None;
            let mut last_dot_brush: Option<Rc<dyn IBrush>> = None;
            for &(dx, dy, dr, d_argb) in hi_dots {
                if last_dot_argb != Some(d_argb) {
                    last_dot_brush = Some(state.brush(d_argb));
                    last_dot_argb = Some(d_argb);
                }
                if let Some(ref brush) = last_dot_brush {
                    context.draw_ellipse(
                        Some(brush),
                        None,
                        Rect::new(dx - dr, dy - dr, dr * 2.0, dr * 2.0),
                    );
                    counters.dot_instances += 1;
                }
            }
            if let Some((tok_world, tok_tile, clip_mark, tok_inv)) = pushed_clip_scope {
                context.pop(tok_inv);
                pop_cached_clips(state, context, clip_mark);
                if let Some(tok) = tok_tile {
                    context.pop(tok);
                }
                context.pop(tok_world);
            }
        }
    }

    visited.clear();
    state.scratch_hi_visited = visited;
    grouped_hi.clear();
    state.scratch_hi_grouped = grouped_hi;

    // When the static CAD scene was blitted from the Skia pan cache (`include_highlighted_text`),
    // draw only highlighted text rules and text runs live on top so hover/selection stays instant!
    if include_highlighted_text && vp.zoom.is_finite() && vp.zoom > 1e-9 {
        let has_hi_unclipped_rules = cache
            .text_rules
            .iter()
            .any(|r| entity_highlight_argb(&r.entity, frame).is_some());
        if has_hi_unclipped_rules {
            let pushed_world = context.push_transform(world_matrix);
            draw_highlighted_text_rules_only(state, context, &cache.text_rules, frame, vp, visible_world);
            context.pop(pushed_world);
        }
        counters.text_runs += draw_highlighted_text_only(
            state,
            context,
            &cache.upright_texts,
            &cache.affine_texts,
            cache.origin,
            cache.text_unit_scale,
            frame,
            vp,
            visible_world,
        );
        for group in &cache.clip_groups {
            if !bounds_intersects(group.world_bounds, visible_world) {
                continue;
            }
            let has_hi_rules = group
                .text_rules
                .iter()
                .any(|r| entity_highlight_argb(&r.entity, frame).is_some());
            let has_hi_text = group
                .upright_texts
                .iter()
                .any(|r| entity_highlight_argb(&r.entity, frame).is_some())
                || group
                    .affine_texts
                    .iter()
                    .any(|r| entity_highlight_argb(&r.entity, frame).is_some());
            if !has_hi_rules && !has_hi_text {
                continue;
            }
            let tiles: Vec<Option<(f64, f64, f64, f64)>> = if clip_chain_needs_viewport_tiling(
                &group.clips,
                vp,
                local_inv_clip,
                scale,
            ) {
                sub_tile_local_bounds(local_inv_clip, vp.zoom, scale, &world_matrix)
                    .into_iter()
                    .map(Some)
                    .collect()
            } else {
                vec![None]
            };
            for tile_opt in tiles {
                let (tile_visible, tile_inv_clip, tile_rect) = if let Some(tb) = tile_opt {
                    let (tx0, ty0, tx1, ty1) = tb;
                    let tile_world = Bounds2::new(
                        tx0 + cache.origin.x - tile_pad,
                        ty0 + cache.origin.y - tile_pad,
                        tx1 + cache.origin.x + tile_pad,
                        ty1 + cache.origin.y + tile_pad,
                    );
                    if !bounds_intersects(group.world_bounds, tile_world) {
                        continue;
                    }
                    (tile_world, tb, Some(Rect::new(tx0, ty0, tx1 - tx0, ty1 - ty0)))
                } else {
                    (visible_world, local_inv_clip, None)
                };
                let tok_world = context.push_transform(world_matrix);
                let tok_tile = tile_rect.map(|r| context.push_clip(r));
                let clip_mark = push_cached_clip_chain(
                    state,
                    context,
                    &group.clips,
                    vp,
                    tile_visible,
                    tile_inv_clip,
                    scale,
                );
                if has_hi_rules {
                    draw_highlighted_text_rules_only(
                        state,
                        context,
                        &group.text_rules,
                        frame,
                        vp,
                        tile_visible,
                    );
                }
                if has_hi_text {
                    let pushed_inv = context.push_transform(world_matrix_inv);
                    counters.text_runs += draw_highlighted_text_only(
                        state,
                        context,
                        &group.upright_texts,
                        &group.affine_texts,
                        cache.origin,
                        cache.text_unit_scale,
                        frame,
                        vp,
                        tile_visible,
                    );
                    context.pop(pushed_inv);
                }
                pop_cached_clips(state, context, clip_mark);
                if let Some(tok) = tok_tile {
                    context.pop(tok);
                }
                context.pop(tok_world);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_oversized_tile_regions_local(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    scene: &RenderScene,
    regions: &[StaticFillRegionRef],
    vp: Viewport,
    visible_world: Bounds2,
    origin: Vec3,
    local_clip_rect: (f64, f64, f64, f64),
    dpi_scale: f64,
    counters: &mut PassCounters,
) {
    for &rref in regions {
        if !bounds_intersects(rref.world_bounds, visible_world) {
            continue;
        }
        let Some(item) = scene.items.get(rref.item_index) else {
            continue;
        };
        let drawn = if let Some(r_idx) = rref.region_index {
            item.regions.get(r_idx).is_some_and(|region| {
                draw_clipped_local_region(
                    state,
                    context,
                    &region.contours,
                    region.fill_rule,
                    rref.argb,
                    None,
                    origin,
                    vp,
                    local_clip_rect,
                    dpi_scale,
                )
            })
        } else {
            draw_clipped_local_region(
                state,
                context,
                &item.contours,
                CadFillRule::EvenOdd,
                rref.argb,
                None,
                origin,
                vp,
                local_clip_rect,
                dpi_scale,
            )
        };
        if drawn {
            counters.fill_batches += 1;
            counters.oversized_fills_clipped += 1;
            counters.visible_items_est += 1;
        }
    }
}

fn draw_static_dot_slice(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    dots: &[StaticDot],
    vp: Viewport,
    w: f64,
    h: f64,
    dot_instances_drawn: &mut usize,
) {
    if dots.is_empty() {
        return;
    }
    let mut last_dot_argb: Option<u32> = None;
    let mut last_dot_brush: Option<Rc<dyn IBrush>> = None;
    for dot in dots {
        let s = vp.world_to_screen(dot.world_pos);
        if s.x < -8.0 || s.x > w + 8.0 || s.y < -8.0 || s.y > h + 8.0 {
            continue;
        }
        if last_dot_argb != Some(dot.argb) {
            last_dot_brush = Some(state.brush(dot.argb));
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
            *dot_instances_drawn += 1;
        }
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

#[inline]
fn clip_is_active(c: &RenderClip) -> bool {
    c.has_polygon_geometry() || !c.bounds.is_empty()
}

fn clip_effective_bounds(c: &RenderClip) -> Bounds2 {
    if !c.bounds.is_empty() {
        return c.bounds;
    }
    let mut b = Bounds2::EMPTY;
    for contour in c.contours() {
        for &pt in &contour.points {
            b = b.include(pt);
        }
    }
    b
}

#[derive(PartialEq, Eq, Hash)]
struct CanonicalClipKey {
    inverted: bool,
    bounds_bits: [u64; 4],
    contours_bits: Vec<Vec<(u64, u64)>>,
}

fn canonicalize_clip_chain(
    clips: &[RenderClip],
    after_unclipped_masks: bool,
) -> (bool, Vec<CanonicalClipKey>) {
    let chain = clips
        .iter()
        .map(|c| {
            let contours_bits = c
                .contours()
                .into_iter()
                .map(|ctr| {
                    ctr.points
                        .into_iter()
                        .map(|p| (p.x.to_bits(), p.y.to_bits()))
                        .collect()
                })
                .collect();
            CanonicalClipKey {
                inverted: c.inverted,
                bounds_bits: [
                    c.bounds.min_x.to_bits(),
                    c.bounds.min_y.to_bits(),
                    c.bounds.max_x.to_bits(),
                    c.bounds.max_y.to_bits(),
                ],
                contours_bits,
            }
        })
        .collect();
    (after_unclipped_masks, chain)
}

fn build_cached_clip(c: &RenderClip, origin: Vec3) -> CachedClip {
    let cb = clip_effective_bounds(c);
    if !c.inverted && is_rectangular_clip(c) {
        return CachedClip::Rect {
            local_rect: Rect::new(
                cb.min_x - origin.x,
                cb.min_y - origin.y,
                cb.width(),
                cb.height(),
            ),
        };
    }
    let mut rings_local: Vec<Vec<(f64, f64)>> = c
        .contours()
        .into_iter()
        .filter(|ctr| ctr.points.len() >= 3)
        .map(|ctr| {
            ctr.points
                .iter()
                .map(|&pt| (pt.x - origin.x, pt.y - origin.y))
                .collect()
        })
        .collect();
    if rings_local.is_empty() && !cb.is_empty() {
        let x0 = cb.min_x - origin.x;
        let y0 = cb.min_y - origin.y;
        let x1 = cb.max_x - origin.x;
        let y1 = cb.max_y - origin.y;
        rings_local.push(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    }
    if c.inverted {
        return CachedClip::InvertedPolygon {
            holes_local: rings_local,
            hole_world_bounds: cb,
        };
    }
    let geom = StreamGeometry::new();
    {
        let mut gctx = geom.open();
        gctx.set_fill_rule(FillRule::EvenOdd);
        for ring in &rings_local {
            if ring.len() < 3 {
                continue;
            }
            gctx.begin_figure(Point::new(ring[0].0, ring[0].1), true);
            for &(px, py) in &ring[1..] {
                gctx.line_to(Point::new(px, py), true);
            }
            gctx.end_figure(true);
        }
    }
    CachedClip::Polygon {
        geometry: geom,
        rings_local,
        world_bounds: cb,
    }
}

fn build_static_scene_cache(
    key: StaticSceneKey,
    scene: &RenderScene,
    show_lwt: bool,
    background_argb: u32,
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
    let mut clip_group_slots: Vec<(bool, Vec<RenderClip>, LayerBucketAccumulator)> = Vec::new();
    let mut clip_group_index: HashMap<(bool, Vec<CanonicalClipKey>), usize> = HashMap::new();
    let mut item_clip_slot: Vec<Option<usize>> = Vec::with_capacity(scene.items.len());
    let mut entity_index: HashMap<ObjectId, Vec<usize>> =
        HashMap::with_capacity(scene.items.len());

    for (idx, item) in scene.items.iter().enumerate() {
        entity_index.entry(item.entity.clone()).or_default().push(idx);

        let clips = collect_item_clips(item);
        let item_slot = if !clips.is_empty() {
            let ck = canonicalize_clip_chain(&clips, false);
            let slot_idx = *clip_group_index.entry(ck).or_insert_with(|| {
                let next = clip_group_slots.len();
                clip_group_slots.push((false, clips.clone(), LayerBucketAccumulator::default()));
                next
            });
            ingest_item_geometry_into_accumulator(
                idx,
                item,
                origin,
                background_argb,
                &grid,
                show_lwt,
                &mut clip_group_slots[slot_idx].2,
            );
            Some(slot_idx)
        } else {
            ingest_item_geometry_into_accumulator(
                idx,
                item,
                origin,
                background_argb,
                &grid,
                show_lwt,
                &mut unclipped,
            );
            None
        };
        item_clip_slot.push(item_slot);

        // Route item text & text rules under `item.text_clip` (if present) combined with item clips.
        // When an unclipped item has `text_clip`, mark its clip group `after_unclipped_masks = true`
        // so its text & rules draw AFTER step `1g` (its own unclipped MText background mask!).
        if let Some(ref tc) = item.text_clip
            && clip_is_active(tc)
        {
            let after_masks = item_slot.is_none();
            let mut text_clips = clips;
            text_clips.push(tc.clone());
            let ck = canonicalize_clip_chain(&text_clips, after_masks);
            let slot_idx = *clip_group_index.entry(ck).or_insert_with(|| {
                let next = clip_group_slots.len();
                clip_group_slots.push((after_masks, text_clips, LayerBucketAccumulator::default()));
                next
            });
            ingest_item_text_into_accumulator(
                item,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &mut clip_group_slots[slot_idx].2,
            );
        } else if let Some(slot_idx) = item_slot {
            ingest_item_text_into_accumulator(
                item,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &mut clip_group_slots[slot_idx].2,
            );
        } else {
            ingest_item_text_into_accumulator(
                item,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &mut unclipped,
            );
        }
    }

    let fin = unclipped.finalize(grid.enabled, overview_decimate_eps);

    let mut clip_groups = Vec::with_capacity(clip_group_slots.len());
    let mut slot_to_group_idx: Vec<Option<usize>> = vec![None; clip_group_slots.len()];
    for (slot_idx, (after_unclipped_masks, raw_clips, acc)) in
        clip_group_slots.into_iter().enumerate()
    {
        let mut non_inv_bounds: Option<Bounds2> = None;
        let mut empty_intersection = false;
        let mut cached_clips = Vec::with_capacity(raw_clips.len());
        for c in &raw_clips {
            if !clip_is_active(c) {
                continue;
            }
            let cb = clip_effective_bounds(c);
            if !c.inverted && !cb.is_empty() {
                non_inv_bounds = Some(match non_inv_bounds {
                    None => cb,
                    Some(prev) => {
                        let ix0 = prev.min_x.max(cb.min_x);
                        let iy0 = prev.min_y.max(cb.min_y);
                        let ix1 = prev.max_x.min(cb.max_x);
                        let iy1 = prev.max_y.min(cb.max_y);
                        if ix0 > ix1 || iy0 > iy1 {
                            empty_intersection = true;
                            Bounds2::EMPTY
                        } else {
                            Bounds2::new(ix0, iy0, ix1, iy1)
                        }
                    }
                });
            }
            cached_clips.push(build_cached_clip(c, origin));
        }
        if empty_intersection || cached_clips.is_empty() {
            continue;
        }
        let group_bounds = non_inv_bounds.unwrap_or(scene.bounds);
        // Enable whole-group overview LOD for Paper-Space viewports & clip groups too!
        let g = acc.finalize(grid.enabled, overview_decimate_eps);
        let g_idx = clip_groups.len();
        slot_to_group_idx[slot_idx] = Some(g_idx);
        clip_groups.push(StaticClipGroup {
            clips: cached_clips,
            after_unclipped_masks,
            world_bounds: group_bounds,
            images: g.images,
            analytic_rects: g.analytic_rects,
            oriented_rects: g.oriented_rects,
            gradient_fills: g.gradient_fills,
            fill_buckets: g.fill_buckets,
            stroke_batches: g.stroke_batches,
            whole_stroke_batches: g.whole_stroke_batches,
            dashed_batches: g.dashed_batches,
            whole_dashed_batches: g.whole_dashed_batches,
            mask_rects: g.mask_rects,
            mask_oriented_rects: g.mask_oriented_rects,
            mask_tiles: g.mask_tiles,
            dots: g.dots,
            text_rules: g.text_rules,
            text_rule_batches: g.text_rule_batches,
            upright_texts: g.upright_texts,
            merged_upright_batches: g.merged_upright_batches,
            affine_texts: g.affine_texts,
            merged_affine_batches: g.merged_affine_batches,
            item_count: g.item_count,
        });
    }

    let item_clip_group: Vec<Option<usize>> = item_clip_slot
        .into_iter()
        .map(|os| os.and_then(|s| slot_to_group_idx.get(s).copied().flatten()))
        .collect();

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
        fill_buckets: fin.fill_buckets,
        stroke_batches: fin.stroke_batches,
        whole_stroke_batches: fin.whole_stroke_batches,
        dashed_batches: fin.dashed_batches,
        whole_dashed_batches: fin.whole_dashed_batches,
        mask_rects: fin.mask_rects,
        mask_oriented_rects: fin.mask_oriented_rects,
        mask_tiles: fin.mask_tiles,
        dots: fin.dots,
        text_rules: fin.text_rules,
        text_rule_batches: fin.text_rule_batches,
        upright_texts: fin.upright_texts,
        merged_upright_batches: fin.merged_upright_batches,
        affine_texts: fin.affine_texts,
        merged_affine_batches: fin.merged_affine_batches,
        clip_groups,
        item_clip_group,
        entity_index,
    }
}

#[allow(clippy::too_many_arguments)]
fn ingest_item_geometry_into_accumulator(
    idx: usize,
    item: &RenderItem,
    origin: Vec3,
    background_argb: u32,
    grid: &SpatialGrid,
    show_lwt: bool,
    acc: &mut LayerBucketAccumulator,
) {
    acc.item_count += 1;
    let base_argb = normalize_cad_argb(item.paint.argb);
    let inherited_alpha = ((base_argb >> 24) & 0xFF) as u8;
    let base_width = item_base_stroke_width(item, show_lwt);
    let width_key = (base_width * 10.0).round().max(10.0) as u32;
    let dot_r = (base_width * 0.75).max(1.0);
    let tile = grid.tile_for_bounds(item.bounds);

    // 0. Raster images (`IMAGE`, `OLE2FRAME` previews, or legacy `item.image` path)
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
            let mut img_clips = Vec::new();
            if let Some(ref ic) = item.image_clip
                && clip_is_active(ic)
            {
                img_clips.push(build_cached_clip(ic, origin));
            }
            if ci.clip_polygon.len() >= 3 {
                let mut poly_bounds = Bounds2::EMPTY;
                let ring_local: Vec<(f64, f64)> = ci
                    .clip_polygon
                    .iter()
                    .map(|&p| {
                        poly_bounds = poly_bounds.include(p);
                        (p.x - origin.x, p.y - origin.y)
                    })
                    .collect();
                if ci.clip_outside {
                    img_clips.push(CachedClip::InvertedPolygon {
                        holes_local: vec![ring_local],
                        hole_world_bounds: poly_bounds,
                    });
                } else {
                    let geom = StreamGeometry::new();
                    {
                        let mut gctx = geom.open();
                        gctx.set_fill_rule(FillRule::EvenOdd);
                        gctx.begin_figure(Point::new(ring_local[0].0, ring_local[0].1), true);
                        for &(px, py) in &ring_local[1..] {
                            gctx.line_to(Point::new(px, py), true);
                        }
                        gctx.end_figure(true);
                    }
                    img_clips.push(CachedClip::Polygon {
                        geometry: geom,
                        rings_local: vec![ring_local],
                        world_bounds: poly_bounds,
                    });
                }
            }
            let outline_src = if !ci.clip_outside && ci.clip_polygon.len() >= 3 {
                ci.clip_polygon.as_slice()
            } else {
                &ci.corners[..4]
            };
            let fallback_outline: Vec<Point> = outline_src
                .iter()
                .map(|&p| Point::new(p.x - origin.x, p.y - origin.y))
                .collect();
            let alpha_opacity = (f64::from(inherited_alpha) / 255.0).clamp(0.0, 1.0);
            acc.images.push(StaticImageItem {
                file_name: ci.file_name.clone(),
                unit_to_local: Matrix::new(u.x, u.y, v.x, v.y, tl.x - origin.x, tl.y - origin.y),
                clips: img_clips,
                fallback_outline,
                outline_argb: base_argb,
                outline_width: base_width,
                world_bounds: img_bounds,
                brightness: ci.brightness,
                contrast: ci.contrast,
                fade: ci.fade,
                alpha_opacity,
            });
        }
    } else if let Some(ref file_name) = item.image
        && !file_name.trim().is_empty()
        && !item.bounds.is_empty()
    {
        let b = item.bounds;
        if b.width().is_finite() && b.height().is_finite() && b.width() > 1e-9 && b.height() > 1e-9 {
            let mut img_clips = Vec::new();
            if let Some(ref ic) = item.image_clip
                && clip_is_active(ic)
            {
                img_clips.push(build_cached_clip(ic, origin));
            }
            let fallback_outline = vec![
                Point::new(b.min_x - origin.x, b.min_y - origin.y),
                Point::new(b.max_x - origin.x, b.min_y - origin.y),
                Point::new(b.max_x - origin.x, b.max_y - origin.y),
                Point::new(b.min_x - origin.x, b.max_y - origin.y),
            ];
            let alpha_opacity = (f64::from(inherited_alpha) / 255.0).clamp(0.0, 1.0);
            acc.images.push(StaticImageItem {
                file_name: file_name.clone(),
                unit_to_local: Matrix::new(
                    b.width(),
                    0.0,
                    0.0,
                    -b.height(),
                    b.min_x - origin.x,
                    b.max_y - origin.y,
                ),
                clips: img_clips,
                fallback_outline,
                outline_argb: base_argb,
                outline_width: base_width,
                world_bounds: b,
                brightness: 50,
                contrast: 50,
                fade: 0,
                alpha_opacity,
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
        let is_bg_mask = region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB);
        if !is_bg_mask
            && let Some(ref gradient) = region.gradient
        {
            let grad_alpha = ((resolve_argb(region.argb, base_argb) >> 24) & 0xFF) as u8;
            if let Some(gf) = build_gradient_fill(idx, r_idx, region, gradient, grad_alpha, origin, r_bounds) {
                acc.gradient_fills.push(gf);
            }
            continue;
        }
        let fill_argb = if is_bg_mask {
            if background_argb == 0 {
                0
            } else {
                (background_argb & 0x00FF_FFFF) | 0xFF00_0000
            }
        } else {
            resolve_argb(region.argb, base_argb)
        };
        if let Some(local_rect) = try_axis_aligned_rect(&region.contours, origin) {
            let rect_entry = StaticAnalyticRect {
                local_rect,
                world_bounds: r_bounds,
                argb: fill_argb,
            };
            if is_bg_mask {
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
            if is_bg_mask {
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
        let target_map = if is_bg_mask {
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

    // 3. Strokes (world-space solid OR pre-compiled world-space dashed batches with split dots;
    //    never dash `item.filled` solid/trace/arrowhead contours!)
    let dashed_pat = if item.filled {
        None
    } else {
        item.paint.pattern.as_ref().filter(|p| !p.dashes.is_empty())
    };
    if let Some(pat) = dashed_pat {
        let period_world: f64 = pat.dashes.iter().map(|d| d.abs()).sum();
        if period_world > 1e-9 && period_world.is_finite() {
            // Quantize period into octave buckets so zoom-threshold switching stays accurate
            let period_bucket = (period_world.log2().floor() as i32).clamp(-16, 32) as u32;
            let key = (tile.0, tile.1, base_argb, width_key, period_bucket);
            let entry = acc
                .dashed_builders
                .entry(key)
                .or_insert_with(|| {
                    (
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        f64::INFINITY,
                        Bounds2::EMPTY,
                        0,
                    )
                });
            entry.4 = entry.4.min(period_world);
            entry.6 += 1;
            for c in item.contours.iter().chain(item.strokes.iter()) {
                push_contour_world_figs(
                    c,
                    origin,
                    base_argb,
                    dot_r,
                    &mut entry.1,
                    &mut entry.5,
                    &mut entry.3,
                );
                for styled in pat.apply(c) {
                    push_contour_world_figs(
                        &styled,
                        origin,
                        base_argb,
                        dot_r,
                        &mut entry.0,
                        &mut entry.5,
                        &mut entry.2,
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
}

#[allow(clippy::too_many_arguments)]
fn ingest_single_cad_text_run(
    text: &str,
    font_family: &str,
    bold: bool,
    italic: bool,
    world_h: f64,
    world_base: Vec3,
    run_argb: u32,
    wf: f64,
    ob_rad: f64,
    ux_x: f64,
    ux_y: f64,
    uy_x: f64,
    uy_y: f64,
    x_to_y: f64,
    base_non_identity: bool,
    run_bounds: Bounds2,
    entity: &ObjectId,
    origin: Vec3,
    text_unit_scale: f64,
    ui_glyph_typefaces: &[Option<Rc<GlyphTypeface>>; 4],
    font_cache: &mut HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
    shaper: &TextShaper,
    acc: &mut LayerBucketAccumulator,
) {
    if text.is_empty() || !world_h.is_finite() || world_h <= 1e-9 {
        return;
    }
    let Some((gt, font_key, style_u8)) = resolve_cad_glyph_typeface(
        font_family,
        bold,
        italic,
        ui_glyph_typefaces,
        font_cache,
    ) else {
        return;
    };
    let needs_affine = base_non_identity || (wf - 1.0).abs() > 1e-3 || ob_rad.abs() > 1e-3;
    if needs_affine {
        let shaped = shaper.shape_str(
            text,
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
        let shear = -ob_rad.tan();
        let sx = wf * x_to_y;
        let b11 = sx * ux_x;
        let b12 = sx * ux_y;
        let b21 = shear * ux_x + uy_x;
        let b22 = shear * ux_y + uy_y;
        let h_scale = world_h / CANONICAL_AFFINE_EM;
        let m11 = b11 * h_scale;
        let m12 = b12 * h_scale;
        let m21 = b21 * h_scale;
        let m22 = b22 * h_scale;

        let infos = shaped.glyph_infos();
        let mut total_advance = 0.0f64;
        for info in infos.iter() {
            total_advance += info.glyph_advance;
        }
        let greek_w = total_advance.max(CANONICAL_AFFINE_EM * 0.6);
        let local_greek_rect = Rect::new(
            0.0,
            -CANONICAL_AFFINE_EM * 0.78,
            greek_w,
            CANONICAL_AFFINE_EM * 0.72,
        );

        // Coalesce runs sharing `(argb, font_family, style_u8, height_bucket, quantized_linear_2x2)`
        let h_bucket = (world_h.ln() / 1.05_f64.ln()).round() as i32;
        let q_h_scale = 1.05_f64.powi(h_bucket) / CANONICAL_AFFINE_EM;
        let q_basis = (
            (b11 * 1024.0).round() as i32,
            (b12 * 1024.0).round() as i32,
            (b21 * 1024.0).round() as i32,
            (b22 * 1024.0).round() as i32,
        );
        let bm11 = (f64::from(q_basis.0) / 1024.0) * q_h_scale;
        let bm12 = (f64::from(q_basis.1) / 1024.0) * q_h_scale;
        let bm21 = (f64::from(q_basis.2) / 1024.0) * q_h_scale;
        let bm22 = (f64::from(q_basis.3) / 1024.0) * q_h_scale;
        let b_det = bm11 * bm22 - bm21 * bm12;

        let mut merged_into_bucket = false;
        if b_det.is_finite() && b_det.abs() > 1e-12 {
            let key: MergedAffineKey = (run_argb, font_key, style_u8, h_bucket, q_basis);
            let batch = acc
                .merged_affine_builders
                .entry(key)
                .or_insert_with(|| MergedAffineBuilder {
                    glyph_typeface: gt.clone(),
                    group_world_origin: world_base,
                    m11: bm11,
                    m12: bm12,
                    m21: bm21,
                    m22: bm22,
                    det: b_det,
                    world_height: world_h,
                    world_bounds: Bounds2::EMPTY,
                    glyphs: Vec::new(),
                    greek_rects: Vec::new(),
                });
            let dx = world_base.x - batch.group_world_origin.x;
            let dy = -(world_base.y - batch.group_world_origin.y);
            let ox = (dx * batch.m22 - dy * batch.m21) / batch.det;
            let oy = (batch.m11 * dy - batch.m12 * dx) / batch.det;
            if ox.is_finite() && oy.is_finite() && ox.abs() <= 65_536.0 && oy.abs() <= 65_536.0 {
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
                            ox + pen_x + info.glyph_offset.x,
                            oy + info.glyph_offset.y,
                        ),
                    ));
                    pen_x += info.glyph_advance;
                }
                batch.greek_rects.push(Rect::new(
                    ox + local_greek_rect.x,
                    oy + local_greek_rect.y,
                    local_greek_rect.width,
                    local_greek_rect.height,
                ));
                merged_into_bucket = true;
            }
        }

        drop(infos);
        let glyph_run = GlyphRun::new(
            gt,
            CANONICAL_AFFINE_EM,
            shaped.text().clone(),
            GlyphInfoList::ShapedBuffer(shaped),
            Some(Point::new(0.0, 0.0)),
            0,
        );
        if !merged_into_bucket {
            acc.extra_merged_affine_batches
                .push(StaticMergedAffineTextBatch {
                    glyph_run: Rc::clone(&glyph_run),
                    group_world_origin: world_base,
                    m11,
                    m12,
                    m21,
                    m22,
                    argb: run_argb,
                    world_bounds: run_bounds,
                    world_height: world_h,
                    greek_rects: vec![local_greek_rect],
                });
        }
        acc.affine_texts.push(StaticAffineTextRun {
            glyph_run,
            local_greek_rect,
            world_base,
            m11,
            m12,
            m21,
            m22,
            argb: run_argb,
            world_bounds: run_bounds,
            world_height: world_h,
            entity: entity.clone(),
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
            text,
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
            entity: entity.clone(),
        });
    }
}

fn ingest_item_text_into_accumulator(
    item: &RenderItem,
    origin: Vec3,
    text_unit_scale: f64,
    ui_glyph_typefaces: &[Option<Rc<GlyphTypeface>>; 4],
    font_cache: &mut HashMap<(String, u8), Option<Rc<GlyphTypeface>>>,
    acc: &mut LayerBucketAccumulator,
) {
    let base_argb = normalize_cad_argb(item.paint.argb);
    // 5. Pre-shape CAD text runs into retained world-space `Rc<GlyphRun>`s (and coalesced upright
    //    & affine `GlyphRun` batches) + record post-mask `StaticTextRule`s with true rule thickness!
    if let Some(ref ct) = item.cad_text {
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

        if let Some(ref layout) = item.text_layout {
            for run in &layout.runs {
                if run.text.is_empty() {
                    continue;
                }
                let world_h = run.style.height * y_len;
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
                let run_bounds = if !item.bounds.is_empty() {
                    item.bounds
                } else {
                    Bounds2::EMPTY.include(world_base)
                };
                ingest_single_cad_text_run(
                    &run.text,
                    &run.style.font_family,
                    run.style.bold,
                    run.style.italic,
                    world_h,
                    world_base,
                    run_argb,
                    wf,
                    ob_rad,
                    ux_x,
                    ux_y,
                    uy_x,
                    uy_y,
                    x_to_y,
                    base_non_identity,
                    run_bounds,
                    &item.entity,
                    origin,
                    text_unit_scale,
                    ui_glyph_typefaces,
                    font_cache,
                    &shaper,
                    acc,
                );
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
        } else if !ct.content.is_empty() {
            // Render `cad_text` directly even when `text_layout` is `None`.
            let world_h = ct.height * y_len;
            let wf = if ct.width_factor.is_finite() && ct.width_factor > 0.05 {
                ct.width_factor
            } else {
                1.0
            };
            let ob_rad = if ct.oblique_angle.is_finite() {
                ct.oblique_angle.clamp(-85.0, 85.0).to_radians()
            } else {
                0.0
            };
            let fam = if !ct.font_family.trim().is_empty() {
                ct.font_family.as_str()
            } else {
                ct.font.as_str()
            };
            let run_bounds = if !item.bounds.is_empty() {
                item.bounds
            } else {
                Bounds2::EMPTY.include(ct.origin)
            };
            ingest_single_cad_text_run(
                &ct.content,
                fam,
                false,
                false,
                world_h,
                ct.origin,
                base_argb,
                wf,
                ob_rad,
                ux_x,
                ux_y,
                uy_x,
                uy_y,
                x_to_y,
                base_non_identity,
                run_bounds,
                &item.entity,
                origin,
                text_unit_scale,
                ui_glyph_typefaces,
                font_cache,
                &shaper,
                acc,
            );
        }
    } else if let Some(ref text) = item.text
        && !text.trim().is_empty()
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
        let shaper = TextShaper::current();
        ingest_single_cad_text_run(
            text,
            "",
            false,
            false,
            world_h,
            world_base,
            base_argb,
            1.0,
            0.0,
            1.0,
            0.0,
            0.0,
            1.0,
            1.0,
            false,
            item.bounds,
            &item.entity,
            origin,
            text_unit_scale,
            ui_glyph_typefaces,
            font_cache,
            &shaper,
            acc,
        );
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
        .map(|(&c, &pos)| ImmutableGradientStop::new(pos, argb_to_color(c)))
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
    // Every vertex must lie on a corner of the AABB, and consecutive edges must strictly
    // alternate between horizontal and vertical (rejecting degenerate L-shaped/bowtie quads).
    let mut prev_horiz: Option<bool> = None;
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
        if !(horiz || vert) || prev_horiz == Some(horiz) {
            return None;
        }
        prev_horiz = Some(horiz);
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
/// below `eps * 0.5`. When `cull_subpixel_segments` is true (dense scenes with > 2,000 segments),
/// drops isolated sub-pixel 2-point segments shorter than `eps * 0.35`.
fn decimate_overview_figures_into(
    figures: &[StrokeFigure],
    eps: f64,
    cull_subpixel_segments: bool,
    out: &mut Vec<StrokeFigure>,
) {
    let eps_sq = eps * eps;
    let subpixel_sq = (eps * 0.35) * (eps * 0.35);
    let perp_tol = eps * 0.5;
    out.reserve(figures.len());
    for (pts, closed) in figures {
        let n = pts.len();
        if n == 2 && !*closed {
            if cull_subpixel_segments {
                let dx = pts[1].x - pts[0].x;
                let dy = pts[1].y - pts[0].y;
                if dx * dx + dy * dy < subpixel_sq {
                    continue;
                }
            }
            out.push((pts.clone(), false));
            continue;
        }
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
            .filter(|c| clip_is_active(c))
            .cloned()
            .collect()
    } else if let Some(ref c) = item.clip
        && clip_is_active(c)
    {
        vec![c.clone()]
    } else {
        Vec::new()
    }
}

fn is_rectangular_clip(clip: &RenderClip) -> bool {
    if clip.inverted {
        return false;
    }
    let contours = clip.contours();
    if contours.is_empty() {
        return !clip.bounds.is_empty();
    }
    if contours.len() != 1 {
        return false;
    }
    let pts = &contours[0].points;
    if pts.len() < 3 {
        return !clip.bounds.is_empty();
    }
    let unique = if pts.len() == 4
        || (pts.len() == 5 && Vec3::distance(pts[0], pts[4]) <= 1e-6)
    {
        &pts[..4]
    } else {
        return false;
    };
    let b = clip_effective_bounds(clip);
    let w = b.width();
    let h = b.height();
    if !(w.is_finite() && h.is_finite()) || w <= 1e-9 || h <= 1e-9 {
        return false;
    }
    let eps = w.max(h) * 1e-4 + 1e-6;
    let mut prev_horiz: Option<bool> = None;
    for i in 0..4 {
        let a = unique[i];
        let next = unique[(i + 1) % 4];
        let on_x = (a.x - b.min_x).abs() <= eps || (a.x - b.max_x).abs() <= eps;
        let on_y = (a.y - b.min_y).abs() <= eps || (a.y - b.max_y).abs() <= eps;
        if !(on_x && on_y) {
            return false;
        }
        let horiz = (a.y - next.y).abs() <= eps && (a.x - next.x).abs() > eps;
        let vert = (a.x - next.x).abs() <= eps && (a.y - next.y).abs() > eps;
        if !(horiz || vert) || prev_horiz == Some(horiz) {
            return false;
        }
        prev_horiz = Some(horiz);
    }
    true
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
        *bounds = bounds.include(c.points[0]);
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

/// Clips an oversized filled region against the viewport bounds in origin-centered LOCAL world
/// space so it renders under `world_matrix` with ZERO distortion to local-space gradient brushes
/// (`ImmutableLinearGradientBrush` / `ImmutableRadialGradientBrush`) and stays within ProGPU's
/// 4092px device-pixel path-atlas limit (automatically sub-tiling when the viewport itself
/// exceeds `PROGPU_MAX_PATH_RASTER_EXTENT / dpi_scale`, e.g. 5K Retina displays at 2×).
#[allow(clippy::too_many_arguments)]
fn draw_clipped_local_region(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    contours: &[RenderContour],
    fill_rule: CadFillRule,
    fill_argb: u32,
    override_brush: Option<Rc<dyn IBrush>>,
    origin: Vec3,
    vp: Viewport,
    local_clip_bounds: (f64, f64, f64, f64),
    dpi_scale: f64,
) -> bool {
    if contours.is_empty() {
        return false;
    }
    let world_matrix = world_local_to_screen_matrix(vp, origin);
    let tiles = sub_tile_local_bounds(local_clip_bounds, vp.zoom, dpi_scale, &world_matrix);
    let multi_tile = tiles.len() > 1;
    let brush = override_brush.unwrap_or_else(|| state.brush(fill_argb));
    let mut any_drawn = false;

    for (cx0, cy0, cx1, cy1) in tiles {
        let geom_owned: Option<Ref<StreamGeometry>> = if multi_tile {
            Some(StreamGeometry::new())
        } else {
            None
        };
        let mut has_fig = false;
        {
            let mut gctx = if let Some(ref g) = geom_owned {
                g.open()
            } else {
                state.scratch_overlay_geom.reopen()
            };
            gctx.set_fill_rule(match fill_rule {
                CadFillRule::NonZero => FillRule::NonZero,
                CadFillRule::EvenOdd => FillRule::EvenOdd,
            });
            for c in contours {
                if c.points.len() < 3 {
                    continue;
                }
                state.scratch_local_poly.clear();
                for &pt in &c.points {
                    let lx = pt.x - origin.x;
                    let ly = pt.y - origin.y;
                    if lx.is_finite() && ly.is_finite() {
                        state.scratch_local_poly.push((lx, ly));
                    }
                }
                if state.scratch_local_poly.len() < 3 {
                    continue;
                }
                if !clip_polygon_to_rect_into(
                    &state.scratch_local_poly,
                    cx0,
                    cy0,
                    cx1,
                    cy1,
                    &mut state.scratch_clip_buf_a,
                    &mut state.scratch_clip_buf_b,
                ) {
                    continue;
                }
                let final_slice = &state.scratch_clip_buf_a;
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
            let geom_ref = geom_owned.as_ref().unwrap_or(&state.scratch_overlay_geom);
            let base: &Ref<Geometry> = geom_ref.upcast_ref();
            context.draw_geometry(Some(&brush), None, base);
            any_drawn = true;
        }
    }
    any_drawn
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

#[allow(clippy::too_many_arguments)]
fn draw_static_images(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    images: &[StaticImageItem],
    vp: Viewport,
    visible_world: Bounds2,
    local_inv_clip_bounds: (f64, f64, f64, f64),
    world_matrix: Matrix,
    bg_argb: u32,
    dpi_scale: f64,
    visible_items_est: &mut usize,
) {
    if images.is_empty() {
        return;
    }
    for img in images {
        if !bounds_intersects(img.world_bounds, visible_world) {
            continue;
        }
        let tiles = if clip_chain_needs_viewport_tiling(
            &img.clips,
            vp,
            local_inv_clip_bounds,
            dpi_scale,
        ) {
            sub_tile_local_bounds(local_inv_clip_bounds, vp.zoom, dpi_scale, &world_matrix)
        } else {
            vec![local_inv_clip_bounds]
        };
        let multi_tile = tiles.len() > 1;
        let mut drew_img = false;
        for tile_bounds in tiles {
            let tile_tok = if multi_tile {
                let (tx0, ty0, tx1, ty1) = tile_bounds;
                Some(context.push_clip(Rect::new(tx0, ty0, tx1 - tx0, ty1 - ty0)))
            } else {
                None
            };
            let clip_mark = push_cached_clip_chain(
                state,
                context,
                &img.clips,
                vp,
                visible_world,
                tile_bounds,
                dpi_scale,
            );
            if let Some((bmp, adjustments_baked)) = state.resolve_image_bitmap_adjusted(
                &img.file_name,
                img.brightness,
                img.contrast,
                img.fade,
                bg_argb,
            ) {
                let eff_opacity = if adjustments_baked {
                    img.alpha_opacity
                } else {
                    let fade_op =
                        (f64::from(100 - img.fade.clamp(0, 100)) / 100.0).clamp(0.0, 1.0);
                    (img.alpha_opacity * fade_op).clamp(0.0, 1.0)
                };
                if eff_opacity > 1e-4 {
                    let pushed_opacity = if eff_opacity < 0.999 {
                        Some(context.push_opacity(eff_opacity))
                    } else {
                        None
                    };
                    let ps = bmp.pixel_size();
                    if ps.width > 0 && ps.height > 0 {
                        let pushed_xform = context.push_transform(img.unit_to_local);
                        context.draw_bitmap(
                            bmp.platform_impl(),
                            1.0,
                            Rect::new(0.0, 0.0, f64::from(ps.width), f64::from(ps.height)),
                            Rect::new(0.0, 0.0, 1.0, 1.0),
                        );
                        context.pop(pushed_xform);
                    }
                    if let Some(tok) = pushed_opacity {
                        context.pop(tok);
                    }
                    drew_img = true;
                }
            } else if img.fallback_outline.len() >= 3 && vp.zoom.is_finite() && vp.zoom > 1e-9 {
                // Draw fallback boundary outline frame when raster image fails to resolve (matching `.NET`).
                let owned_geom = if multi_tile {
                    Some(StreamGeometry::new())
                } else {
                    None
                };
                {
                    let mut gctx = if let Some(ref g) = owned_geom {
                        g.open()
                    } else {
                        state.scratch_overlay_geom.reopen()
                    };
                    gctx.begin_figure(img.fallback_outline[0], false);
                    gctx.lines_to(&img.fallback_outline[1..], true);
                    gctx.end_figure(true);
                }
                let pen = state.cad_world_pen(
                    img.outline_argb,
                    img.outline_width,
                    img.outline_width / vp.zoom,
                );
                let geom_ref = owned_geom.as_ref().unwrap_or(&state.scratch_overlay_geom);
                let base: &Ref<Geometry> = geom_ref.upcast_ref();
                context.draw_geometry(None, Some(&pen), base);
                drew_img = true;
            }
            pop_cached_clips(state, context, clip_mark);
            if let Some(tok) = tile_tok {
                context.pop(tok);
            }
        }
        if drew_img {
            *visible_items_est += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_static_text_rules(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    rules: &[StaticTextRule],
    batches: &[StaticTextRuleBatch],
    frame: &ViewportFrameData,
    vp: Viewport,
    visible_world: Bounds2,
    check_highlights: bool,
) {
    if rules.is_empty() || !vp.zoom.is_finite() || vp.zoom <= 1e-9 {
        return;
    }
    let any_rule_highlighted = check_highlights
        && rules
            .iter()
            .any(|r| entity_highlight_argb(&r.entity, frame).is_some());
    if !any_rule_highlighted && !batches.is_empty() {
        for batch in batches {
            if !bounds_intersects(batch.world_bounds, visible_world) {
                continue;
            }
            let screen_w = if batch.thickness_world > 0.0 {
                (batch.thickness_world * vp.zoom).clamp(0.75, 8.0)
            } else {
                1.0
            };
            let pen = state.cad_world_pen(batch.argb, screen_w, screen_w / vp.zoom);
            let base: &Ref<Geometry> = batch.geometry.upcast_ref();
            context.draw_geometry(None, Some(&pen), base);
        }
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

fn draw_highlighted_text_rules_only(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    rules: &[StaticTextRule],
    frame: &ViewportFrameData,
    vp: Viewport,
    visible_world: Bounds2,
) {
    if rules.is_empty() || !vp.zoom.is_finite() || vp.zoom <= 1e-9 {
        return;
    }
    for rule in rules {
        let Some(argb) = entity_highlight_argb(&rule.entity, frame) else {
            continue;
        };
        if !bounds_intersects(rule.world_bounds, visible_world) {
            continue;
        }
        let screen_len = (rule.local_p1.x - rule.local_p0.x)
            .hypot(rule.local_p1.y - rule.local_p0.y)
            * vp.zoom;
        if screen_len < 1.2 {
            continue;
        }
        let screen_w = if rule.thickness_world > 0.0 {
            (rule.thickness_world * vp.zoom).clamp(1.0, 8.0)
        } else {
            1.25
        };
        let pen = state.cad_world_pen(argb, screen_w, screen_w / vp.zoom);
        context.draw_line(&pen, rule.local_p0, rule.local_p1);
    }
}

/// Draws pre-shaped world-space CAD text runs with ZERO HarfBuzz shaping on pan & zoom!
/// - Normal frames draw `merged_upright_batches` and `merged_affine_batches` (~4–8 draw calls
///   total instead of ~200!) with snapped 0.5px origins and analytic greeking bars for tiny
///   `1.2..2.5 px` labels.
/// - Highlighted frames fall back to individual runs only for groups containing highlighted text.
#[allow(clippy::too_many_arguments)]
fn draw_preshaped_text_group(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    upright_runs: &[StaticUprightTextRun],
    merged_upright_batches: &[StaticMergedUprightTextBatch],
    affine_runs: &[StaticAffineTextRun],
    merged_affine_batches: &[StaticMergedAffineTextBatch],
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
        let any_affine_highlighted = check_highlights
            && affine_runs
                .iter()
                .any(|r| entity_highlight_argb(&r.entity, frame).is_some());

        let mut last_aff_argb: Option<u32> = None;
        let mut last_aff_brush: Option<Rc<dyn IBrush>> = None;
        if !any_affine_highlighted && !merged_affine_batches.is_empty() {
            for batch in merged_affine_batches {
                let px_h = batch.world_height * z;
                if px_h < TEXT_SKIP_PX {
                    continue;
                }
                if !bounds_intersects(batch.world_bounds, visible_world) {
                    continue;
                }
                let s = vp.world_to_screen(batch.group_world_origin);
                let sx = (s.x * 2.0).round() * 0.5;
                let sy = (s.y * 2.0).round() * 0.5;
                let mat = Matrix::new(
                    batch.m11 * z,
                    batch.m12 * z,
                    batch.m21 * z,
                    batch.m22 * z,
                    sx,
                    sy,
                );
                let pushed = context.push_transform(mat);
                if px_h < TEXT_GREEK_PX {
                    let greek_argb = (batch.argb & 0x00FF_FFFF) | 0x8800_0000;
                    if last_aff_argb != Some(greek_argb) {
                        last_aff_brush = Some(state.brush(greek_argb));
                        last_aff_argb = Some(greek_argb);
                    }
                    if let Some(ref brush) = last_aff_brush {
                        for &rect in &batch.greek_rects {
                            context.fill_rectangle(brush, rect, 0.0);
                        }
                    }
                    runs_drawn += batch.greek_rects.len().max(1);
                } else {
                    if last_aff_argb != Some(batch.argb) {
                        last_aff_brush = Some(state.brush(batch.argb));
                        last_aff_argb = Some(batch.argb);
                    }
                    if let Some(ref brush) = last_aff_brush {
                        context.draw_glyph_run(Some(brush), &batch.glyph_run);
                    }
                    runs_drawn += 1;
                }
                context.pop(pushed);
            }
        } else {
            for run in affine_runs {
                let px_h = run.world_height * z;
                if px_h < TEXT_SKIP_PX {
                    continue;
                }
                if !bounds_intersects(run.world_bounds, visible_world) {
                    continue;
                }
                let s = vp.world_to_screen(run.world_base);
                let sx = (s.x * 2.0).round() * 0.5;
                let sy = (s.y * 2.0).round() * 0.5;
                let argb = if check_highlights {
                    entity_highlight_argb(&run.entity, frame).unwrap_or(run.argb)
                } else {
                    run.argb
                };
                let mat = Matrix::new(
                    run.m11 * z,
                    run.m12 * z,
                    run.m21 * z,
                    run.m22 * z,
                    sx,
                    sy,
                );
                let pushed = context.push_transform(mat);
                if px_h < TEXT_GREEK_PX {
                    let greek_argb = (argb & 0x00FF_FFFF) | 0x8800_0000;
                    if last_aff_argb != Some(greek_argb) {
                        last_aff_brush = Some(state.brush(greek_argb));
                        last_aff_argb = Some(greek_argb);
                    }
                    if let Some(ref brush) = last_aff_brush {
                        context.fill_rectangle(brush, run.local_greek_rect, 0.0);
                    }
                } else {
                    if last_aff_argb != Some(argb) {
                        last_aff_brush = Some(state.brush(argb));
                        last_aff_argb = Some(argb);
                    }
                    if let Some(ref brush) = last_aff_brush {
                        context.draw_glyph_run(Some(brush), &run.glyph_run);
                    }
                }
                context.pop(pushed);
                runs_drawn += 1;
            }
        }
    }

    runs_drawn
}

#[allow(clippy::too_many_arguments)]
fn draw_highlighted_text_only(
    state: &mut ViewportRendererState,
    context: &mut DrawingContext,
    upright_runs: &[StaticUprightTextRun],
    affine_runs: &[StaticAffineTextRun],
    origin: Vec3,
    text_unit_scale: f64,
    frame: &ViewportFrameData,
    vp: Viewport,
    visible_world: Bounds2,
) -> usize {
    if !vp.zoom.is_finite() || vp.zoom <= 1e-9 {
        return 0;
    }
    let mut runs_drawn = 0usize;
    let has_hi_upright = upright_runs
        .iter()
        .any(|r| entity_highlight_argb(&r.entity, frame).is_some());
    let mut last_argb: Option<u32> = None;
    let mut last_brush: Option<Rc<dyn IBrush>> = None;
    if has_hi_upright && text_unit_scale > 1e-12 {
        let s = vp.zoom / text_unit_scale;
        let tx = (((origin.x - vp.center.x) * vp.zoom + vp.width * 0.5) * 2.0).round() * 0.5;
        let ty = ((vp.height * 0.5 - (origin.y - vp.center.y) * vp.zoom) * 2.0).round() * 0.5;
        let world_text_matrix = Matrix::new(s, 0.0, 0.0, s, tx, ty);
        let pushed = context.push_transform(world_text_matrix);
        for run in upright_runs {
            let Some(argb) = entity_highlight_argb(&run.entity, frame) else {
                continue;
            };
            let px_h = run.world_height * vp.zoom;
            if px_h < TEXT_SKIP_PX || !bounds_intersects(run.world_bounds, visible_world) {
                continue;
            }
            if px_h < TEXT_GREEK_PX {
                let greek_argb = (argb & 0x00FF_FFFF) | 0x8800_0000;
                if last_argb != Some(greek_argb) {
                    last_brush = Some(state.brush(greek_argb));
                    last_argb = Some(greek_argb);
                }
                if let Some(ref brush) = last_brush {
                    context.fill_rectangle(brush, run.text_local_rect, 0.0);
                }
            } else {
                if last_argb != Some(argb) {
                    last_brush = Some(state.brush(argb));
                    last_argb = Some(argb);
                }
                if let Some(ref brush) = last_brush {
                    context.draw_glyph_run(Some(brush), &run.glyph_run);
                }
            }
            runs_drawn += 1;
        }
        context.pop(pushed);
    }
    let z = vp.zoom;
    for run in affine_runs {
        let Some(argb) = entity_highlight_argb(&run.entity, frame) else {
            continue;
        };
        let px_h = run.world_height * z;
        if px_h < TEXT_SKIP_PX || !bounds_intersects(run.world_bounds, visible_world) {
            continue;
        }
        let s = vp.world_to_screen(run.world_base);
        let sx = (s.x * 2.0).round() * 0.5;
        let sy = (s.y * 2.0).round() * 0.5;
        let mat = Matrix::new(run.m11 * z, run.m12 * z, run.m21 * z, run.m22 * z, sx, sy);
        let pushed = context.push_transform(mat);
        if px_h < TEXT_GREEK_PX {
            let greek_argb = (argb & 0x00FF_FFFF) | 0x8800_0000;
            if last_argb != Some(greek_argb) {
                last_brush = Some(state.brush(greek_argb));
                last_argb = Some(greek_argb);
            }
            if let Some(ref brush) = last_brush {
                context.fill_rectangle(brush, run.local_greek_rect, 0.0);
            }
        } else {
            if last_argb != Some(argb) {
                last_brush = Some(state.brush(argb));
                last_argb = Some(argb);
            }
            if let Some(ref brush) = last_brush {
                context.draw_glyph_run(Some(brush), &run.glyph_run);
            }
        }
        context.pop(pushed);
        runs_drawn += 1;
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
fn local_viewport_clip_rect(vp: Viewport, origin: Vec3, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let tl = vp.screen_to_world(Vec3::xy(-4.0, -4.0));
    let br = vp.screen_to_world(Vec3::xy(w + 4.0, h + 4.0));
    (
        tl.x.min(br.x) - origin.x,
        tl.y.min(br.y) - origin.y,
        tl.x.max(br.x) - origin.x,
        tl.y.max(br.y) - origin.y,
    )
}

#[inline]
fn local_inverted_clip_bounds(vp: Viewport, origin: Vec3, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let tl = vp.screen_to_world(Vec3::xy(-2.0, -2.0));
    let br = vp.screen_to_world(Vec3::xy(w + 2.0, h + 2.0));
    (
        tl.x.min(br.x) - origin.x,
        tl.y.min(br.y) - origin.y,
        tl.x.max(br.x) - origin.x,
        tl.y.max(br.y) - origin.y,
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
        normalize_cad_argb(item.paint.argb)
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

/// Promotes legacy 24-bit CAD RGB colors (`0x00RRGGBB` with `rgb != 0`) to opaque ARGB while
/// preserving explicit transparent `0x0000_0000` and any existing non-zero alpha channel.
#[inline]
fn normalize_cad_argb(argb: u32) -> u32 {
    if (argb & 0xFF00_0000) == 0 && (argb & 0x00FF_FFFF) != 0 {
        argb | 0xFF00_0000
    } else {
        argb
    }
}

/// Multiplies a local override color's alpha by the inherited item alpha (matching C# `RenderPaint.Resolve`).
#[inline]
fn resolve_argb(local: Option<u32>, inherited: u32) -> u32 {
    let Some(c) = local else {
        return inherited;
    };
    let lc = normalize_cad_argb(c);
    let la = (lc >> 24) & 0xFF;
    let ia = (inherited >> 24) & 0xFF;
    let a = ((la * ia + 127) / 255).min(255);
    (lc & 0x00FF_FFFF) | (a << 24)
}

#[inline]
pub fn ensure_dark_bg_contrast(argb: u32) -> u32 {
    argb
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_scene_key_requires_matching_nonzero_scene_generation() {
        let mut scene = RenderScene {
            document_id: "doc".into(),
            revision: 3,
            layout: "Model".into(),
            scene_generation: 7,
            ..RenderScene::default()
        };
        let key = StaticSceneKey {
            document_id: "doc".into(),
            revision: 3,
            layout: "Model".into(),
            scene_generation: 7,
            show_lwt: true,
            item_count: 0,
            background_argb: 0xFF20_272F,
        };
        assert!(key.matches(&scene, true, 0xFF20_272F));
        scene.scene_generation = 8;
        assert!(!key.matches(&scene, true, 0xFF20_272F));
        scene.scene_generation = 0;
        let zero_key = StaticSceneKey {
            scene_generation: 0,
            ..key
        };
        assert!(!zero_key.matches(&scene, true, 0xFF20_272F));
    }

    #[test]
    fn try_axis_aligned_rect_and_is_rectangular_clip_reject_l_shaped_quad() {
        let l_pts = vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(10.0, 0.0),
            Vec3::xy(0.0, 0.0),
            Vec3::xy(0.0, 10.0),
        ];
        let l_contour = vec![RenderContour {
            points: l_pts.clone(),
            closed: true,
        }];
        assert!(try_axis_aligned_rect(&l_contour, Vec3::ZERO).is_none());

        let l_clip = RenderClip {
            bounds: Bounds2::new(0.0, 0.0, 10.0, 10.0),
            polygon: l_pts,
            contours: Vec::new(),
            inverted: false,
        };
        assert!(!is_rectangular_clip(&l_clip));

        let rect_pts = vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(10.0, 0.0),
            Vec3::xy(10.0, 5.0),
            Vec3::xy(0.0, 5.0),
        ];
        let rect_contour = vec![RenderContour {
            points: rect_pts.clone(),
            closed: true,
        }];
        assert!(try_axis_aligned_rect(&rect_contour, Vec3::ZERO).is_some());
        let rect_clip = RenderClip {
            bounds: Bounds2::EMPTY,
            polygon: rect_pts,
            contours: Vec::new(),
            inverted: false,
        };
        assert!(is_rectangular_clip(&rect_clip));
    }

    #[test]
    fn polygonal_empty_bounds_and_multi_contour_clips_are_preserved() {
        let multi = RenderClip {
            bounds: Bounds2::EMPTY,
            polygon: Vec::new(),
            contours: vec![
                RenderContour {
                    points: vec![
                        Vec3::xy(0.0, 0.0),
                        Vec3::xy(20.0, 0.0),
                        Vec3::xy(20.0, 20.0),
                        Vec3::xy(0.0, 20.0),
                    ],
                    closed: true,
                },
                RenderContour {
                    points: vec![
                        Vec3::xy(5.0, 5.0),
                        Vec3::xy(15.0, 5.0),
                        Vec3::xy(15.0, 15.0),
                        Vec3::xy(5.0, 15.0),
                    ],
                    closed: true,
                },
            ],
            inverted: false,
        };
        assert!(clip_is_active(&multi));
        assert!(!is_rectangular_clip(&multi));
        let eff = clip_effective_bounds(&multi);
        assert_eq!(eff, Bounds2::new(0.0, 0.0, 20.0, 20.0));

        let item = RenderItem {
            clip: Some(multi),
            ..RenderItem::default()
        };
        assert_eq!(collect_item_clips(&item).len(), 1);
    }

    #[test]
    fn color_helpers_preserve_zero_alpha_and_promote_24bit_rgb_only() {
        assert_eq!(ensure_dark_bg_contrast(0x0000_0000), 0x0000_0000);
        assert_eq!(ensure_dark_bg_contrast(0x00FF_0000), 0x00FF_0000);
        assert_eq!(normalize_cad_argb(0x0000_0000), 0x0000_0000);
        assert_eq!(normalize_cad_argb(0x00FF_0000), 0xFFFF_0000);
        assert_eq!(resolve_argb(Some(0x0000_0000), 0xFFFF_FFFF), 0x0000_0000);
        assert_eq!(resolve_argb(Some(0x0000_FF00), 0x80FF_FFFF), 0x8000_FF00);
    }

    #[test]
    fn sub_tile_local_bounds_splits_5k_retina_viewport_within_atlas_limit() {
        // 2560x1440 logical at 2x Retina -> max_logical = 1800 -> must tile along X
        let mat = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 1440.0);
        let tiles = sub_tile_local_bounds((0.0, 0.0, 2560.0, 1440.0), 1.0, 2.0, &mat);
        assert!(tiles.len() >= 2);
        let max_logical = max_logical_path_extent(2.0);
        for (x0, y0, x1, y1) in tiles {
            assert!((x1 - x0) <= max_logical + 1e-6);
            assert!((y1 - y0) <= max_logical + 1e-6);
        }
    }

    #[test]
    fn sub_tile_local_bounds_snaps_interior_cuts_to_integer_device_pixels() {
        let vp = Viewport {
            center: Vec3::xy(123.456, -78.901),
            zoom: 1.37,
            width: 3000.0,
            height: 2200.0,
            rotation: 0.0,
        };
        let origin = Vec3::xy(100.0, -50.0);
        let dpi_scale = 2.0;
        let world_matrix = world_local_to_screen_matrix(vp, origin);
        let bounds = local_inverted_clip_bounds(vp, origin, vp.width, vp.height);
        let (bx0, by0, bx1, by1) = bounds;

        let tiles = sub_tile_local_bounds(bounds, vp.zoom, dpi_scale, &world_matrix);
        assert!(tiles.len() >= 4, "expected 2D sub-tiling on 3000x2200@2x");

        let max_logical = max_logical_path_extent(dpi_scale);
        let mut saw_interior_x = false;
        let mut saw_interior_y = false;
        for &(tx0, ty0, tx1, ty1) in &tiles {
            assert!(tx1 > tx0 && ty1 > ty0, "must skip empty tiles");
            assert!((tx1 - tx0) * vp.zoom <= max_logical + 1.0);
            assert!((ty1 - ty0) * vp.zoom <= max_logical + 1.0);
            for lx in [tx0, tx1] {
                if (lx - bx0).abs() > 1e-9 && (lx - bx1).abs() > 1e-9 {
                    saw_interior_x = true;
                    let phys_x = (lx * world_matrix.m11 + world_matrix.m31) * dpi_scale;
                    assert!(
                        (phys_x - phys_x.round()).abs() < 1e-6,
                        "interior X cut {lx} mapped to non-integer physical pixel {phys_x}"
                    );
                }
            }
            for ly in [ty0, ty1] {
                if (ly - by0).abs() > 1e-9 && (ly - by1).abs() > 1e-9 {
                    saw_interior_y = true;
                    let phys_y = (ly * world_matrix.m22 + world_matrix.m32) * dpi_scale;
                    assert!(
                        (phys_y - phys_y.round()).abs() < 1e-6,
                        "interior Y cut {ly} mapped to non-integer physical pixel {phys_y}"
                    );
                }
            }
        }
        assert!(saw_interior_x && saw_interior_y);

        // Rotated transform falls back gracefully to unrounded cuts
        let rot = Matrix::new(0.8, 0.6, -0.6, 0.8, 12.3, 45.6);
        let rot_tiles = sub_tile_local_bounds((0.0, 0.0, 3000.0, 2200.0), 1.0, 2.0, &rot);
        assert!(rot_tiles.len() >= 4);
    }

    #[test]
    fn pure_dot_contour_updates_bounds_and_produces_dots() {
        let mut figs = Vec::new();
        let mut bounds = Bounds2::EMPTY;
        let mut dots = Vec::new();
        let dot_contour = RenderContour {
            points: vec![Vec3::xy(12.0, 34.0)],
            closed: false,
        };
        push_contour_world_figs(
            &dot_contour,
            Vec3::ZERO,
            0xFFFF_FFFF,
            1.5,
            &mut figs,
            &mut bounds,
            &mut dots,
        );
        assert!(figs.is_empty());
        assert_eq!(dots.len(), 1);
        assert!(!bounds.is_empty());
        assert_eq!(bounds.min_x, 12.0);
        assert_eq!(bounds.min_y, 34.0);
    }
}
