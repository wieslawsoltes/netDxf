use crate::progpu_text_layout_engine::ProGpuTextLayoutEngine;
use netdxf_shadow::Vec3;
use netdxf_shadow_geometry::{CadFillRule, CadGradient, BACKGROUND_MASK_ARGB};
use netdxf_shadow_rendering::{
    GradientPlan, IRasterRenderBackend, IRenderBackend, RenderClip, RenderContour, RenderFrame,
    RenderImage, RenderItem, RenderScene, Viewport,
};
use std::collections::{HashMap, HashSet};

/// Safe screen-space raster extent limit for ProGPU's GPU path coverage atlas.
///
/// `FerroUI.ProGPU` caps filled path coverage rasters at `4092.0` device pixels on each axis
/// (`MAX_PATH_RASTER = 4092.0`). Any filled polygon whose projected screen bounding box exceeds
/// this threshold is Sutherland-Hodgman clipped to the viewport bounds before submission so it
/// renders identically on ProGPU and Skia at arbitrary zoom factors.
pub const PROGPU_MAX_PATH_RASTER_EXTENT: f64 = 3600.0;

/// Resolves external raster images for [`ProGpuRenderBackend`].
pub trait IProGpuImageResolver: Send + Sync {
    fn resolve_rgba(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)>;

    fn resolve(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.resolve_rgba(file_name)
    }
}

/// Versioned image resolver allowing texture-cache invalidation across frames.
pub trait IVersionedProGpuImageResolver: IProGpuImageResolver {
    fn version(&self) -> u64;

    fn revision(&self) -> u64 {
        self.version()
    }
}

/// Optional screen-space clipping rectangle `(x0, y0, x1, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClipKey {
    pub x0_tenths: i32,
    pub y0_tenths: i32,
    pub x1_tenths: i32,
    pub y1_tenths: i32,
}

impl ClipKey {
    pub fn from_rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self {
            x0_tenths: (x0 * 10.0).round() as i32,
            y0_tenths: (y0 * 10.0).round() as i32,
            x1_tenths: (x1 * 10.0).round() as i32,
            y1_tenths: (y1 * 10.0).round() as i32,
        }
    }

    pub fn as_rect(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.x0_tenths) * 0.1,
            f64::from(self.y0_tenths) * 0.1,
            f64::from(self.x1_tenths) * 0.1,
            f64::from(self.y1_tenths) * 0.1,
        )
    }
}

/// Screen-space multi-contour polygonal clip `(rings, inverted)` evaluated with EvenOdd parity.
pub type ScreenClipPolygon = (Vec<Vec<(f64, f64)>>, bool);

/// Batched stroke group ready for single-call ProGPU `draw_strokes` submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuStrokeBatch {
    pub argb: u32,
    pub stroke_width: f64,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub clip_polygons: Vec<ScreenClipPolygon>,
    pub polylines: Vec<(Vec<(f64, f64)>, bool)>,
}

/// Batched filled polygon region ready for ProGPU `fill_path` submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuFillBatch {
    pub argb: u32,
    pub fill_rule: CadFillRule,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub clip_polygons: Vec<ScreenClipPolygon>,
    pub contours: Vec<Vec<(f64, f64)>>,
    pub was_viewport_clipped: bool,
    pub gradient: Option<CadGradient>,
}

/// Analytic dot instance coalesced into ProGPU's analytic ellipse batch.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuDotInstance {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub clip_polygons: Vec<ScreenClipPolygon>,
}

/// Batched text run ready for ProGPU glyph-run submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuTextRunBatch {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub font_px: f64,
    pub angle_rad: f64,
    /// Normalized screen-oriented X basis `(ux_x, ux_y)` (Y-flipped to screen space).
    pub x_axis: (f64, f64),
    /// Normalized screen-oriented Y basis `(uy_x, uy_y)` (Y-flipped to screen space).
    pub y_axis: (f64, f64),
    pub font_family: String,
    pub bold: bool,
    pub italic: bool,
    pub width_factor: f64,
    pub oblique_degrees: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub clip_polygons: Vec<ScreenClipPolygon>,
}

/// Batched underline/overline text rule segment.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuTextRuleBatch {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub thickness: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub clip_polygons: Vec<ScreenClipPolygon>,
}

/// Compile-time and per-frame batching telemetry for ProGPU CAD rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProGpuBatchStatistics {
    pub total_items: usize,
    pub visible_items: usize,
    pub culled_items: usize,
    pub stroke_batches: usize,
    pub stroke_polylines: usize,
    pub stroke_segments: usize,
    pub fill_batches: usize,
    pub oversized_fills_clipped: usize,
    pub dot_instances: usize,
    pub text_runs: usize,
    pub text_rules: usize,
}

/// GPU-ready batched representation of a [`RenderScene`] for a [`Viewport`].
#[derive(Debug, Clone, Default)]
pub struct ProGpuSceneBatch {
    pub fills: Vec<ProGpuFillBatch>,
    pub mask_fills: Vec<ProGpuFillBatch>,
    pub strokes: Vec<ProGpuStrokeBatch>,
    pub dots: Vec<ProGpuDotInstance>,
    pub text_runs: Vec<ProGpuTextRunBatch>,
    pub text_rules: Vec<ProGpuTextRuleBatch>,
    pub stats: ProGpuBatchStatistics,
}

/// ProGPU CAD rendering backend with GPU-batch compilation, deterministic RGBA8 rasterization,
/// and SVG vector export (full parity alongside `SkiaRenderBackend`).
#[derive(Default)]
pub struct ProGpuRenderBackend {
    pub text_engine: ProGpuTextLayoutEngine,
    image_resolver: Option<Box<dyn IProGpuImageResolver>>,
}

impl ProGpuRenderBackend {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn id(&self) -> &'static str {
        "progpu"
    }

    pub fn with_image_resolver(mut self, resolver: Box<dyn IProGpuImageResolver>) -> Self {
        self.image_resolver = Some(resolver);
        self
    }

    pub fn has_image_resolver(&self) -> bool {
        self.image_resolver.is_some()
    }

    pub fn resolve_image(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.image_resolver
            .as_ref()
            .and_then(|r| r.resolve_rgba(file_name))
    }

    pub fn draw(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
    }

    pub fn render_pixels(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
    }

    pub fn render_to_rgba(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
    }

    /// Renders `scene` into a scalable SVG document string with full parity to `SkiaRenderBackend`.
    pub fn render_svg(&self, scene: &RenderScene, frame: &RenderFrame) -> String {
        netdxf_shadow_rendering::SvgRenderBackend.render_svg_string(scene, frame)
    }

    pub fn dispose(&mut self) {
        self.image_resolver = None;
        self.text_engine.clear_cache();
    }

    /// Compiles `scene` for `frame` into coalesced ProGPU stroke, fill, analytic-dot, and text
    /// batches, frustum-culling offscreen items and clipping oversized filled regions so every
    /// path stays safely within ProGPU's `4092px` coverage atlas bound.
    pub fn compile_batches(&self, scene: &RenderScene, frame: &RenderFrame) -> ProGpuSceneBatch {
        compile_scene_batches(
            scene,
            frame.viewport,
            frame.background_argb,
            frame.selection_color,
            &frame.selection,
        )
    }

    fn rasterize_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        let w = (frame.viewport.width.max(1.0) as usize).min(4096);
        let h = (frame.viewport.height.max(1.0) as usize).min(4096);
        let wf = w as f64;
        let hf = h as f64;
        let (bg_r, bg_g, bg_b, bg_a) = argb_to_rgba(frame.background_argb);
        let bg_px = [bg_r, bg_g, bg_b, bg_a];
        let mut buf = vec![0u8; w * h * 4];
        fill_rgba_fast(&mut buf, bg_px);

        let sel_set: HashSet<&str> = if frame.selection.is_empty() {
            HashSet::new()
        } else {
            frame.selection.iter().map(String::as_str).collect()
        };
        type CachedRgbaImage = (u32, u32, Vec<u8>);
        let mut resolved_images: HashMap<&str, Option<CachedRgbaImage>> = HashMap::new();
        let mut item_fills: Vec<ProGpuFillBatch> = Vec::new();
        let mut item_masks: Vec<ProGpuFillBatch> = Vec::new();
        let mut item_text_runs: Vec<ProGpuTextRunBatch> = Vec::new();
        let mut item_text_rules: Vec<ProGpuTextRuleBatch> = Vec::new();
        let mut scratch_stats = ProGpuBatchStatistics::default();
        let vp = frame.viewport;

        // Execute all items in exact painter's order matching `SkiaRenderBackend`:
        // per item: raster image -> non-mask fills -> strokes/dots/stroke_groups -> bg masks -> text.
        for item in &scene.items {
            if !item.bounds.is_empty() {
                let s0 = vp.world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.min_y));
                let s1 = vp.world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.max_y));
                let sx_min = s0.x.min(s1.x);
                let sx_max = s0.x.max(s1.x);
                let sy_min = s0.y.min(s1.y);
                let sy_max = s0.y.max(s1.y);
                if sx_max < -16.0 || sx_min > wf + 16.0 || sy_max < -16.0 || sy_min > hf + 16.0 {
                    continue;
                }
            }

            let is_selected = !sel_set.is_empty()
                && (sel_set.contains(item.key.as_str()) || sel_set.contains(item.entity.as_str()));
            let base_argb = resolve_argb_alpha(
                None,
                if is_selected && frame.selection_color != 0 {
                    frame.selection_color
                } else {
                    item.paint.argb
                },
            );
            let stroke_width = if is_selected {
                2.4
            } else {
                (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0)
            };
            let clip_rect = item_clip_screen_rect(item, vp);
            let clip_polys = item_clip_screen_polygons(item, vp);

            // 1. Raster image (or fallback boundary outline when unresolved)
            let img_name = item
                .cad_image
                .as_ref()
                .filter(|ci| ci.visible && !ci.file_name.is_empty())
                .map(|ci| ci.file_name.as_str())
                .or(item.image.as_deref());
            if let Some(img) = img_name {
                let mut img_clip_rect = clip_rect;
                let mut img_clip_polys = clip_polys.clone();
                if let Some(ref ic) = item.image_clip {
                    img_clip_rect = combine_clip_screen_rect(img_clip_rect, ic, vp);
                    append_clip_screen_polygon(&mut img_clip_polys, ic, vp);
                }
                let img_alpha = ((resolve_argb_alpha(None, item.paint.argb) >> 24) & 0xFF) as u8;
                let entry = resolved_images
                    .entry(img)
                    .or_insert_with(|| self.resolve_image(img));
                let mut blitted = false;
                if let Some((iw, ih, ref rgba)) = *entry {
                    if iw > 0 && ih > 0 {
                        if let Some(ref ci) = item.cad_image {
                            if ci.corners.len() >= 4 {
                                blit_rgba_affine_quad(
                                    &mut buf,
                                    w,
                                    h,
                                    rgba,
                                    iw as usize,
                                    ih as usize,
                                    ci,
                                    vp,
                                    bg_px,
                                    img_alpha,
                                    img_clip_rect,
                                    &img_clip_polys,
                                );
                                blitted = true;
                            }
                        }
                        if !blitted && !item.bounds.is_empty() {
                            let p0 = vp
                                .world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.max_y));
                            let p1 = vp
                                .world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.min_y));
                            blit_rgba_nearest(
                                &mut buf,
                                w,
                                h,
                                rgba,
                                iw as usize,
                                ih as usize,
                                p0.x,
                                p0.y,
                                p1.x,
                                p1.y,
                                img_alpha,
                                img_clip_rect,
                                &img_clip_polys,
                            );
                            blitted = true;
                        }
                    }
                }
                if !blitted {
                    if let Some(ref ci) = item.cad_image {
                        if ci.corners.len() >= 4 {
                            let outline_pts = if !ci.clip_outside && ci.clip_polygon.len() >= 3 {
                                ci.clip_polygon.as_slice()
                            } else {
                                &ci.corners[..4]
                            };
                            draw_closed_world_outline_rgba(
                                &mut buf,
                                w,
                                h,
                                outline_pts,
                                vp,
                                base_argb,
                                stroke_width,
                                img_clip_rect,
                                &img_clip_polys,
                            );
                        }
                    } else if !item.bounds.is_empty() {
                        let b = item.bounds;
                        let corners = [
                            Vec3::xy(b.min_x, b.min_y),
                            Vec3::xy(b.max_x, b.min_y),
                            Vec3::xy(b.max_x, b.max_y),
                            Vec3::xy(b.min_x, b.max_y),
                        ];
                        draw_closed_world_outline_rgba(
                            &mut buf,
                            w,
                            h,
                            &corners,
                            vp,
                            base_argb,
                            stroke_width,
                            img_clip_rect,
                            &img_clip_polys,
                        );
                    }
                }
            }

            // 2. Non-mask filled regions + item.filled contours
            item_fills.clear();
            item_masks.clear();
            for region in &item.regions {
                if region.contours.is_empty() {
                    continue;
                }
                let is_bg_mask =
                    region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB);
                let fill_argb = if is_bg_mask {
                    resolve_background_mask_argb(frame.background_argb)
                } else {
                    resolve_argb_alpha(region.argb, base_argb)
                };
                let target = if is_bg_mask {
                    &mut item_masks
                } else {
                    &mut item_fills
                };
                push_fill_contours(
                    &region.contours,
                    region.fill_rule,
                    fill_argb,
                    if is_bg_mask {
                        None
                    } else {
                        region.gradient.clone()
                    },
                    vp,
                    wf,
                    hf,
                    clip_rect,
                    &clip_polys,
                    target,
                    &mut scratch_stats,
                );
            }
            if item.filled && !item.contours.is_empty() {
                push_fill_contours(
                    &item.contours,
                    CadFillRule::EvenOdd,
                    base_argb,
                    None,
                    vp,
                    wf,
                    hf,
                    clip_rect,
                    &clip_polys,
                    &mut item_fills,
                    &mut scratch_stats,
                );
            }
            for fill in &item_fills {
                if let Some(ref grad) = fill.gradient {
                    fill_contours_gradient_rgba(
                        &mut buf,
                        w,
                        h,
                        &fill.contours,
                        fill.fill_rule,
                        grad,
                        ((fill.argb >> 24) & 0xFF) as u8,
                        vp,
                        fill.clip_rect,
                        &fill.clip_polygons,
                    );
                } else {
                    fill_contours_aet_rgba(
                        &mut buf,
                        w,
                        h,
                        &fill.contours,
                        fill.fill_rule,
                        fill.argb,
                        fill.clip_rect,
                        &fill.clip_polygons,
                    );
                }
            }

            // 3. Contours, strokes, dots, and stroke_groups in deterministic order
            let sw = stroke_width.clamp(1.0, 12.0);
            let dot_r = (stroke_width * 0.75).max(1.0);
            let use_pattern = !item.filled
                && item.paint.pattern.as_ref().is_some_and(|pat| {
                    !pat.dashes.is_empty()
                        && pat.dashes.iter().map(|d| d.abs() * vp.zoom).sum::<f64>() >= 2.5
                });
            for c in item.contours.iter().chain(item.strokes.iter()) {
                if use_pattern {
                    if let Some(ref pat) = item.paint.pattern {
                        for styled in pat.apply(c) {
                            rasterize_contour_rgba(
                                &mut buf,
                                w,
                                h,
                                &styled,
                                vp,
                                base_argb,
                                sw,
                                dot_r,
                                clip_rect,
                                &clip_polys,
                            );
                        }
                        continue;
                    }
                }
                rasterize_contour_rgba(
                    &mut buf,
                    w,
                    h,
                    c,
                    vp,
                    base_argb,
                    sw,
                    dot_r,
                    clip_rect,
                    &clip_polys,
                );
            }
            for grp in &item.stroke_groups {
                let g_argb = if is_selected && frame.selection_color != 0 {
                    resolve_argb_alpha(None, frame.selection_color)
                } else {
                    resolve_argb_alpha(grp.argb, item.paint.argb)
                };
                for c in &grp.contours {
                    rasterize_contour_rgba(
                        &mut buf,
                        w,
                        h,
                        c,
                        vp,
                        g_argb,
                        sw,
                        dot_r,
                        clip_rect,
                        &clip_polys,
                    );
                }
            }

            // 4. Background masks (Wipeout / MText masks) render AFTER this item's strokes
            //    and BEFORE this item's text (and never over later items!)
            for mask in &item_masks {
                fill_contours_aet_rgba(
                    &mut buf,
                    w,
                    h,
                    &mask.contours,
                    mask.fill_rule,
                    mask.argb,
                    mask.clip_rect,
                    &mask.clip_polygons,
                );
            }

            // 5. Text runs & text rules (honoring `item.text_clip`)
            if item.cad_text.is_some() || item.text.is_some() {
                item_text_runs.clear();
                item_text_rules.clear();
                collect_item_text(
                    item,
                    vp,
                    is_selected,
                    frame.selection_color,
                    base_argb,
                    clip_rect,
                    &clip_polys,
                    &mut item_text_runs,
                    &mut item_text_rules,
                );
                for run in &item_text_runs {
                    draw_vector_text_run_rgba(&mut buf, w, h, run);
                }
                for rule in &item_text_rules {
                    draw_line_clipped_rgba(
                        &mut buf,
                        w,
                        h,
                        rule.x0,
                        rule.y0,
                        rule.x1,
                        rule.y1,
                        rule.argb,
                        rule.thickness.clamp(0.75, 4.0),
                        rule.clip_rect,
                        &rule.clip_polygons,
                    );
                }
            }
        }

        buf
    }
}

impl IRenderBackend for ProGpuRenderBackend {
    fn render(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<RenderImage, String> {
        let w = (frame.viewport.width.max(1.0) as u32).min(4096);
        let h = (frame.viewport.height.max(1.0) as u32).min(4096);
        Ok(RenderImage {
            width: w,
            height: h,
            format: "image/x-rgba8".to_string(),
            bytes: self.rasterize_rgba8(scene, frame),
        })
    }

    fn id(&self) -> &str {
        "progpu"
    }
}

impl IRasterRenderBackend for ProGpuRenderBackend {
    fn render_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<Vec<u8>, String> {
        Ok(self.rasterize_rgba8(scene, frame))
    }
}

/// Zero-allocation Sutherland-Hodgman polygon clip against `(min_x, min_y, max_x, max_y)`.
///
/// Writes the resulting clipped polygon into `buf_a` (using `buf_b` as scratch) and returns `true`
/// if at least 3 vertices remain.
pub fn clip_polygon_to_rect_into(
    points: &[(f64, f64)],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    buf_a: &mut Vec<(f64, f64)>,
    buf_b: &mut Vec<(f64, f64)>,
) -> bool {
    buf_a.clear();
    if points.len() < 3 {
        return false;
    }
    let mut pmin_x = f64::INFINITY;
    let mut pmax_x = f64::NEG_INFINITY;
    let mut pmin_y = f64::INFINITY;
    let mut pmax_y = f64::NEG_INFINITY;
    for &(x, y) in points {
        pmin_x = pmin_x.min(x);
        pmax_x = pmax_x.max(x);
        pmin_y = pmin_y.min(y);
        pmax_y = pmax_y.max(y);
    }
    if pmax_x < min_x || pmin_x > max_x || pmax_y < min_y || pmin_y > max_y {
        return false;
    }
    if pmin_x >= min_x && pmax_x <= max_x && pmin_y >= min_y && pmax_y <= max_y {
        buf_a.extend_from_slice(points);
        return true;
    }

    buf_a.extend_from_slice(points);
    clip_edge_into(buf_a, buf_b, |p| p.0 >= min_x, |u, v| intersect_x(u, v, min_x));
    if buf_b.len() < 3 {
        buf_a.clear();
        return false;
    }
    clip_edge_into(buf_b, buf_a, |p| p.0 <= max_x, |u, v| intersect_x(u, v, max_x));
    if buf_a.len() < 3 {
        buf_a.clear();
        return false;
    }
    clip_edge_into(buf_a, buf_b, |p| p.1 >= min_y, |u, v| intersect_y(u, v, min_y));
    if buf_b.len() < 3 {
        buf_a.clear();
        return false;
    }
    clip_edge_into(buf_b, buf_a, |p| p.1 <= max_y, |u, v| intersect_y(u, v, max_y));
    buf_a.len() >= 3
}

/// Sutherland-Hodgman polygon clip against an axis-aligned rectangle `(min_x, min_y, max_x, max_y)`.
///
/// Fast-paths polygons completely inside or outside the rectangle, and ping-pongs two buffers
/// instead of allocating 5 intermediate `Vec`s.
pub fn clip_polygon_to_rect(
    points: &[(f64, f64)],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Vec<(f64, f64)> {
    let mut a = Vec::with_capacity(points.len().saturating_add(4));
    let mut b = Vec::with_capacity(points.len().saturating_add(4));
    if clip_polygon_to_rect_into(points, min_x, min_y, max_x, max_y, &mut a, &mut b) {
        a
    } else {
        Vec::new()
    }
}

fn clip_edge_into(
    input: &[(f64, f64)],
    out: &mut Vec<(f64, f64)>,
    inside: impl Fn((f64, f64)) -> bool,
    intersect: impl Fn((f64, f64), (f64, f64)) -> (f64, f64),
) {
    out.clear();
    let mut prev = input[input.len() - 1];
    let mut prev_in = inside(prev);
    for &cur in input {
        let cur_in = inside(cur);
        if cur_in {
            if !prev_in {
                out.push(intersect(prev, cur));
            }
            out.push(cur);
        } else if prev_in {
            out.push(intersect(prev, cur));
        }
        prev = cur;
        prev_in = cur_in;
    }
}

#[inline]
fn intersect_x(a: (f64, f64), b: (f64, f64), x: f64) -> (f64, f64) {
    let dx = b.0 - a.0;
    if dx.abs() < 1e-12 {
        (x, a.1)
    } else {
        let t = ((x - a.0) / dx).clamp(0.0, 1.0);
        (x, a.1 + (b.1 - a.1) * t)
    }
}

#[inline]
fn intersect_y(a: (f64, f64), b: (f64, f64), y: f64) -> (f64, f64) {
    let dy = b.1 - a.1;
    if dy.abs() < 1e-12 {
        (a.0, y)
    } else {
        let t = ((y - a.1) / dy).clamp(0.0, 1.0);
        (a.0 + (b.0 - a.0) * t, y)
    }
}

/// Fast RGBA8 buffer clear via exponential slice-doubling `copy_within` (zero unsafe code).
fn fill_rgba_fast(buf: &mut [u8], px: [u8; 4]) {
    let total = buf.len();
    if total < 4 {
        return;
    }
    buf[0..4].copy_from_slice(&px);
    let mut filled = 4usize;
    while filled < total {
        let copy_len = filled.min(total - filled);
        buf.copy_within(0..copy_len, filled);
        filled += copy_len;
    }
}

fn combine_clip_screen_rect(
    acc: Option<(f64, f64, f64, f64)>,
    clip: &RenderClip,
    vp: Viewport,
) -> Option<(f64, f64, f64, f64)> {
    if clip.inverted {
        return acc;
    }
    let r = if !clip.bounds.is_empty() {
        let c0 = vp.world_to_screen(Vec3::xy(clip.bounds.min_x, clip.bounds.min_y));
        let c1 = vp.world_to_screen(Vec3::xy(clip.bounds.max_x, clip.bounds.max_y));
        (c0.x.min(c1.x), c0.y.min(c1.y), c0.x.max(c1.x), c0.y.max(c1.y))
    } else if clip.has_polygon_geometry() {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for c in clip.contours() {
            for &p in &c.points {
                let s = vp.world_to_screen(p);
                min_x = min_x.min(s.x);
                min_y = min_y.min(s.y);
                max_x = max_x.max(s.x);
                max_y = max_y.max(s.y);
            }
        }
        if !min_x.is_finite() || !min_y.is_finite() {
            return acc;
        }
        (min_x, min_y, max_x, max_y)
    } else {
        return acc;
    };
    Some(match acc {
        Some((ax0, ay0, ax1, ay1)) => (ax0.max(r.0), ay0.max(r.1), ax1.min(r.2), ay1.min(r.3)),
        None => r,
    })
}

fn append_clip_screen_polygon(
    out: &mut Vec<ScreenClipPolygon>,
    clip: &RenderClip,
    vp: Viewport,
) {
    if clip.has_polygon_geometry() {
        let rings: Vec<Vec<(f64, f64)>> = clip
            .contours()
            .into_iter()
            .filter(|c| c.points.len() >= 3)
            .map(|c| {
                c.points
                    .iter()
                    .map(|&p| {
                        let s = vp.world_to_screen(p);
                        (s.x, s.y)
                    })
                    .collect()
            })
            .collect();
        if !rings.is_empty() {
            out.push((rings, clip.inverted));
        }
    } else if clip.inverted && !clip.bounds.is_empty() {
        let c0 = vp.world_to_screen(Vec3::xy(clip.bounds.min_x, clip.bounds.min_y));
        let c1 = vp.world_to_screen(Vec3::xy(clip.bounds.max_x, clip.bounds.max_y));
        let (x0, y0, x1, y1) = (c0.x.min(c1.x), c0.y.min(c1.y), c0.x.max(c1.x), c0.y.max(c1.y));
        out.push((vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]], true));
    }
}

/// Intersects all active non-inverted clip bounds on `item` into a screen-space clip rectangle.
fn item_clip_screen_rect(item: &RenderItem, vp: Viewport) -> Option<(f64, f64, f64, f64)> {
    let mut acc: Option<(f64, f64, f64, f64)> = None;
    let iter = if !item.clips.is_empty() {
        item.clips.as_slice()
    } else if let Some(ref c) = item.clip {
        std::slice::from_ref(c)
    } else {
        &[]
    };
    for clip in iter {
        acc = combine_clip_screen_rect(acc, clip, vp);
    }
    acc
}

/// Collects all polygonal or inverted clip boundaries in screen coordinates.
fn item_clip_screen_polygons(item: &RenderItem, vp: Viewport) -> Vec<ScreenClipPolygon> {
    let mut out = Vec::new();
    let iter = if !item.clips.is_empty() {
        item.clips.as_slice()
    } else if let Some(ref c) = item.clip {
        std::slice::from_ref(c)
    } else {
        &[]
    };
    for clip in iter {
        append_clip_screen_polygon(&mut out, clip, vp);
    }
    out
}

type QuantizedClipPolys = Vec<(Vec<Vec<(i64, i64)>>, bool)>;

fn quantize_clip_polygons(polys: &[ScreenClipPolygon]) -> QuantizedClipPolys {
    if polys.is_empty() {
        return Vec::new();
    }
    polys
        .iter()
        .map(|(rings, inv)| {
            (
                rings
                    .iter()
                    .map(|poly| {
                        poly.iter()
                            .map(|&(x, y)| ((x * 10.0).round() as i64, (y * 10.0).round() as i64))
                            .collect()
                    })
                    .collect(),
                *inv,
            )
        })
        .collect()
}

#[inline]
fn passes_poly_clips(x: f64, y: f64, clip_polys: &[ScreenClipPolygon]) -> bool {
    for (rings, inverted) in clip_polys {
        let mut inside = false;
        for poly in rings {
            if poly.len() >= 3 && point_in_poly_2d(x, y, poly) {
                inside = !inside;
            }
        }
        if *inverted {
            if inside {
                return false;
            }
        } else if !inside {
            return false;
        }
    }
    true
}

#[inline]
fn normalize_cad_argb(argb: u32) -> u32 {
    if (argb & 0xFF00_0000) == 0 && (argb & 0x00FF_FFFF) != 0 {
        argb | 0xFF00_0000
    } else {
        argb
    }
}

#[inline]
fn resolve_background_mask_argb(background_argb: u32) -> u32 {
    if background_argb == 0 {
        0
    } else {
        (background_argb & 0x00FF_FFFF) | 0xFF00_0000
    }
}

#[inline]
fn resolve_argb_alpha(local: Option<u32>, inherited: u32) -> u32 {
    let inh = normalize_cad_argb(inherited);
    let ia = (inh >> 24) & 0xFF;
    let Some(c) = local else {
        return inh;
    };
    let loc = normalize_cad_argb(c);
    let la = (loc >> 24) & 0xFF;
    let a = ((la * ia + 127) / 255).min(255);
    (loc & 0x00FF_FFFF) | (a << 24)
}

type StrokeBatchKey = (Option<ClipKey>, QuantizedClipPolys, u32, u32);
type StrokeIndexMap = HashMap<StrokeBatchKey, usize>;

fn compile_scene_batches(
    scene: &RenderScene,
    vp: Viewport,
    background_argb: u32,
    selection_color: u32,
    selection: &[String],
) -> ProGpuSceneBatch {
    let w = vp.width.max(1.0);
    let h = vp.height.max(1.0);
    let mut out = ProGpuSceneBatch::default();
    out.stats.total_items = scene.items.len();

    let sel_set: HashSet<&str> = if selection.is_empty() {
        HashSet::new()
    } else {
        selection.iter().map(String::as_str).collect()
    };

    let mut stroke_index: StrokeIndexMap = HashMap::new();

    for item in &scene.items {
        if !item.bounds.is_empty() {
            let s0 = vp.world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.min_y));
            let s1 = vp.world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.max_y));
            let sx_min = s0.x.min(s1.x);
            let sx_max = s0.x.max(s1.x);
            let sy_min = s0.y.min(s1.y);
            let sy_max = s0.y.max(s1.y);
            if sx_max < -16.0 || sx_min > w + 16.0 || sy_max < -16.0 || sy_min > h + 16.0 {
                out.stats.culled_items += 1;
                continue;
            }
        }
        out.stats.visible_items += 1;

        let is_selected = !sel_set.is_empty()
            && (sel_set.contains(item.key.as_str()) || sel_set.contains(item.entity.as_str()));
        let base_argb = resolve_argb_alpha(
            None,
            if is_selected && selection_color != 0 {
                selection_color
            } else {
                item.paint.argb
            },
        );
        let stroke_width = if is_selected {
            2.4
        } else {
            (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0)
        };
        let width_tenths = (stroke_width * 10.0).round().max(10.0) as u32;
        let clip_rect = item_clip_screen_rect(item, vp);
        let clip_key = clip_rect.map(|(x0, y0, x1, y1)| ClipKey::from_rect(x0, y0, x1, y1));
        let clip_polys = item_clip_screen_polygons(item, vp);
        let quantized_clips = quantize_clip_polygons(&clip_polys);

        // 1. Filled regions with automatic ProGPU 4092px atlas guard
        //    Background masks (`is_background_mask` / `BACKGROUND_MASK_ARGB`) are routed to
        //    `out.mask_fills` so they render AFTER strokes and BEFORE text.
        for region in &item.regions {
            if region.contours.is_empty() {
                continue;
            }
            let is_bg_mask = region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB);
            let fill_argb = if is_bg_mask {
                resolve_background_mask_argb(background_argb)
            } else {
                resolve_argb_alpha(region.argb, base_argb)
            };
            let target_fills = if is_bg_mask {
                &mut out.mask_fills
            } else {
                &mut out.fills
            };
            push_fill_contours(
                &region.contours,
                region.fill_rule,
                fill_argb,
                if is_bg_mask { None } else { region.gradient.clone() },
                vp,
                w,
                h,
                clip_rect,
                &clip_polys,
                target_fills,
                &mut out.stats,
            );
        }

        // 1b. `item.filled == true` (SOLID, TRACE, 3DFACE, arrowheads)
        if item.filled && !item.contours.is_empty() {
            push_fill_contours(
                &item.contours,
                CadFillRule::EvenOdd,
                base_argb,
                None,
                vp,
                w,
                h,
                clip_rect,
                &clip_polys,
                &mut out.fills,
                &mut out.stats,
            );
        }

        // 2. Contours & strokes (with analytic dash splitting when visible; never dash filled items)
        let dot_r = (stroke_width * 0.75).max(1.0);
        for c in item.contours.iter().chain(item.strokes.iter()) {
            if !item.filled {
                if let Some(ref pat) = item.paint.pattern {
                    if !pat.dashes.is_empty() {
                        let period_px: f64 = pat.dashes.iter().map(|d| d.abs() * vp.zoom).sum();
                        if period_px >= 2.5 {
                            for styled in pat.apply(c) {
                                push_contour_into_batches(
                                    &styled,
                                    vp,
                                    clip_key,
                                    clip_rect,
                                    &quantized_clips,
                                    &clip_polys,
                                    base_argb,
                                    width_tenths,
                                    dot_r,
                                    &mut stroke_index,
                                    &mut out.strokes,
                                    &mut out.dots,
                                    &mut out.stats,
                                );
                            }
                            continue;
                        }
                    }
                }
            }
            push_contour_into_batches(
                c,
                vp,
                clip_key,
                clip_rect,
                &quantized_clips,
                &clip_polys,
                base_argb,
                width_tenths,
                dot_r,
                &mut stroke_index,
                &mut out.strokes,
                &mut out.dots,
                &mut out.stats,
            );
        }

        for grp in &item.stroke_groups {
            let g_argb = if is_selected && selection_color != 0 {
                resolve_argb_alpha(None, selection_color)
            } else {
                resolve_argb_alpha(grp.argb, item.paint.argb)
            };
            for c in &grp.contours {
                push_contour_into_batches(
                    c,
                    vp,
                    clip_key,
                    clip_rect,
                    &quantized_clips,
                    &clip_polys,
                    g_argb,
                    width_tenths,
                    dot_r,
                    &mut stroke_index,
                    &mut out.strokes,
                    &mut out.dots,
                    &mut out.stats,
                );
            }
        }

        // 3. Text runs & rules (honoring `item.text_clip` + full 2x2 affine & style metadata)
        if item.cad_text.is_some() || item.text.is_some() {
            collect_item_text(
                item,
                vp,
                is_selected,
                selection_color,
                base_argb,
                clip_rect,
                &clip_polys,
                &mut out.text_runs,
                &mut out.text_rules,
            );
        }
    }

    out.stats.fill_batches = out.fills.len() + out.mask_fills.len();
    out.stats.stroke_batches = out.strokes.len();
    out.stats.dot_instances = out.dots.len();
    out.stats.text_runs = out.text_runs.len();
    out.stats.text_rules = out.text_rules.len();
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_item_text(
    item: &RenderItem,
    vp: Viewport,
    is_selected: bool,
    selection_color: u32,
    base_argb: u32,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polys: &[ScreenClipPolygon],
    text_runs: &mut Vec<ProGpuTextRunBatch>,
    text_rules: &mut Vec<ProGpuTextRuleBatch>,
) {
    let mut text_clip_rect = clip_rect;
    let mut text_clip_polys = clip_polys.to_vec();
    if let Some(ref tc) = item.text_clip {
        text_clip_rect = combine_clip_screen_rect(text_clip_rect, tc, vp);
        append_clip_screen_polygon(&mut text_clip_polys, tc, vp);
    }
    if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
        let y_scale = ct.y_axis.length().max(1e-6);
        let angle_rad = (-ct.x_axis.y).atan2(ct.x_axis.x);
        let x_axis = (ct.x_axis.x / y_scale, -ct.x_axis.y / y_scale);
        let y_axis = (-ct.y_axis.x / y_scale, ct.y_axis.y / y_scale);
        for run in &layout.runs {
            if run.text.is_empty() {
                continue;
            }
            let font_px = run.style.height * y_scale * vp.zoom;
            if !font_px.is_finite() || font_px < 1.4 {
                continue;
            }
            let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
            let s = vp.world_to_screen(world_base);
            let run_argb = if is_selected && selection_color != 0 {
                resolve_argb_alpha(None, selection_color)
            } else {
                resolve_argb_alpha(run.style.argb, item.paint.argb)
            };
            let wf = if run.style.width_factor.is_finite() && run.style.width_factor > 0.05 {
                run.style.width_factor
            } else {
                1.0
            };
            let ob_deg = if run.style.oblique_degrees.is_finite() {
                run.style.oblique_degrees.clamp(-85.0, 85.0)
            } else {
                0.0
            };
            text_runs.push(ProGpuTextRunBatch {
                text: run.text.clone(),
                x: s.x,
                y: s.y,
                font_px: font_px.clamp(1.5, 256.0),
                angle_rad,
                x_axis,
                y_axis,
                font_family: run.style.font_family.clone(),
                bold: run.style.bold,
                italic: run.style.italic,
                width_factor: wf,
                oblique_degrees: ob_deg,
                argb: run_argb,
                clip_rect: text_clip_rect,
                clip_polygons: text_clip_polys.clone(),
            });
        }
        for rule in &layout.rules {
            let p0 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
            let p1 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
            if (p1.x - p0.x).hypot(p1.y - p0.y) < 1.5 {
                continue;
            }
            let r_argb = if is_selected && selection_color != 0 {
                resolve_argb_alpha(None, selection_color)
            } else {
                resolve_argb_alpha(rule.color, item.paint.argb)
            };
            let rw = rule.thickness * y_scale * vp.zoom;
            text_rules.push(ProGpuTextRuleBatch {
                x0: p0.x,
                y0: p0.y,
                x1: p1.x,
                y1: p1.y,
                thickness: if rw.is_finite() { rw.clamp(0.75, 3.0) } else { 1.0 },
                argb: r_argb,
                clip_rect: text_clip_rect,
                clip_polygons: text_clip_polys.clone(),
            });
        }
    } else if let Some(ref ct) = item.cad_text {
        if !ct.content.is_empty() {
            let y_scale = ct.y_axis.length().max(1e-6);
            let font_px = ct.height * y_scale * vp.zoom;
            if font_px.is_finite() && font_px >= 1.4 {
                let angle_rad = (-ct.x_axis.y).atan2(ct.x_axis.x);
                let x_axis = (ct.x_axis.x / y_scale, -ct.x_axis.y / y_scale);
                let y_axis = (-ct.y_axis.x / y_scale, ct.y_axis.y / y_scale);
                let wf = if ct.width_factor.is_finite() && ct.width_factor > 0.05 {
                    ct.width_factor
                } else {
                    1.0
                };
                let ob_deg = if ct.oblique_angle.is_finite() {
                    ct.oblique_angle.clamp(-85.0, 85.0)
                } else {
                    0.0
                };
                let fam = if !ct.font_family.trim().is_empty() {
                    ct.font_family.clone()
                } else {
                    ct.font.clone()
                };
                let s = vp.world_to_screen(ct.origin);
                text_runs.push(ProGpuTextRunBatch {
                    text: ct.content.clone(),
                    x: s.x,
                    y: s.y,
                    font_px: font_px.clamp(1.5, 256.0),
                    angle_rad,
                    x_axis,
                    y_axis,
                    font_family: fam,
                    bold: false,
                    italic: false,
                    width_factor: wf,
                    oblique_degrees: ob_deg,
                    argb: base_argb,
                    clip_rect: text_clip_rect,
                    clip_polygons: text_clip_polys,
                });
            }
        }
    } else if let Some(ref text) = item.text {
        if !text.trim().is_empty() {
            let world_base = if !item.bounds.is_empty() {
                Vec3::xy(item.bounds.min_x, item.bounds.min_y)
            } else {
                item.source_to_world.point(Vec3::ZERO)
            };
            let font_px = if !item.bounds.is_empty() && item.bounds.height() > 0.05 {
                item.bounds.height() * vp.zoom
            } else {
                (2.5 * vp.zoom).max(10.0)
            };
            if font_px.is_finite() && font_px >= 1.4 {
                let s = vp.world_to_screen(world_base);
                text_runs.push(ProGpuTextRunBatch {
                    text: text.clone(),
                    x: s.x,
                    y: s.y,
                    font_px: font_px.clamp(1.5, 256.0),
                    angle_rad: 0.0,
                    x_axis: (1.0, 0.0),
                    y_axis: (0.0, 1.0),
                    font_family: String::new(),
                    bold: false,
                    italic: false,
                    width_factor: 1.0,
                    oblique_degrees: 0.0,
                    argb: base_argb,
                    clip_rect: text_clip_rect,
                    clip_polygons: text_clip_polys,
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rasterize_contour_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    c: &RenderContour,
    vp: Viewport,
    argb: u32,
    sw: f64,
    dot_r: f64,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if c.points.is_empty() {
        return;
    }
    if c.points.len() == 1
        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
    {
        let s = vp.world_to_screen(c.points[0]);
        draw_disc_rgba(buf, w, h, s.x, s.y, dot_r, argb, clip_rect, clip_polygons);
        return;
    }
    for seg in c.points.windows(2) {
        let s0 = vp.world_to_screen(seg[0]);
        let s1 = vp.world_to_screen(seg[1]);
        draw_line_clipped_rgba(
            buf,
            w,
            h,
            s0.x,
            s0.y,
            s1.x,
            s1.y,
            argb,
            sw,
            clip_rect,
            clip_polygons,
        );
    }
    if c.closed && c.points.len() > 2 {
        let s0 = vp.world_to_screen(*c.points.last().unwrap());
        let s1 = vp.world_to_screen(c.points[0]);
        draw_line_clipped_rgba(
            buf,
            w,
            h,
            s0.x,
            s0.y,
            s1.x,
            s1.y,
            argb,
            sw,
            clip_rect,
            clip_polygons,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_fill_contours(
    src_contours: &[RenderContour],
    fill_rule: CadFillRule,
    fill_argb: u32,
    gradient: Option<CadGradient>,
    vp: Viewport,
    w: f64,
    h: f64,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
    out_fills: &mut Vec<ProGpuFillBatch>,
    stats: &mut ProGpuBatchStatistics,
) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut projected: Vec<Vec<(f64, f64)>> = Vec::with_capacity(src_contours.len());
    for c in src_contours {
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
        return;
    }
    let oversized = (max_x - min_x) > PROGPU_MAX_PATH_RASTER_EXTENT
        || (max_y - min_y) > PROGPU_MAX_PATH_RASTER_EXTENT;
    let contours = if oversized {
        stats.oversized_fills_clipped += 1;
        let (cx0, cy0, cx1, cy1) = clip_rect.unwrap_or((-4.0, -4.0, w + 4.0, h + 4.0));
        let cx0 = cx0.max(-4.0);
        let cy0 = cy0.max(-4.0);
        let cx1 = cx1.min(w + 4.0);
        let cy1 = cy1.min(h + 4.0);
        projected
            .into_iter()
            .filter_map(|poly| {
                let clipped = clip_polygon_to_rect(&poly, cx0, cy0, cx1, cy1);
                if clipped.len() >= 3 {
                    Some(clipped)
                } else {
                    None
                }
            })
            .collect()
    } else {
        projected
    };
    if !contours.is_empty() {
        out_fills.push(ProGpuFillBatch {
            argb: fill_argb,
            fill_rule,
            clip_rect,
            clip_polygons: clip_polygons.to_vec(),
            contours,
            was_viewport_clipped: oversized,
            gradient,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn push_contour_into_batches(
    c: &RenderContour,
    vp: Viewport,
    clip_key: Option<ClipKey>,
    clip_rect: Option<(f64, f64, f64, f64)>,
    quantized_clips: &QuantizedClipPolys,
    clip_polygons: &[ScreenClipPolygon],
    argb: u32,
    width_tenths: u32,
    dot_r: f64,
    stroke_index: &mut StrokeIndexMap,
    strokes: &mut Vec<ProGpuStrokeBatch>,
    dots: &mut Vec<ProGpuDotInstance>,
    stats: &mut ProGpuBatchStatistics,
) {
    if c.points.is_empty() {
        return;
    }
    if c.points.len() == 1
        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
    {
        let s = vp.world_to_screen(c.points[0]);
        if s.x.is_finite() && s.y.is_finite() {
            dots.push(ProGpuDotInstance {
                x: s.x,
                y: s.y,
                radius: dot_r,
                argb,
                clip_rect,
                clip_polygons: clip_polygons.to_vec(),
            });
        }
        return;
    }
    let mut pts = Vec::with_capacity(c.points.len());
    for &p in &c.points {
        let s = vp.world_to_screen(p);
        if s.x.is_finite() && s.y.is_finite() {
            pts.push((s.x, s.y));
        }
    }
    if pts.len() >= 2 {
        stats.stroke_polylines += 1;
        stats.stroke_segments += pts.len() - 1 + usize::from(c.closed && pts.len() > 2);
        let key = (clip_key, quantized_clips.clone(), argb, width_tenths);
        let idx = *stroke_index.entry(key).or_insert_with(|| {
            let next = strokes.len();
            strokes.push(ProGpuStrokeBatch {
                argb,
                stroke_width: f64::from(width_tenths) * 0.1,
                clip_rect: clip_key.map(ClipKey::as_rect),
                clip_polygons: clip_polygons.to_vec(),
                polylines: Vec::new(),
            });
            next
        });
        strokes[idx].polylines.push((pts, c.closed));
    }
}

#[inline]
fn argb_to_rgba(argb: u32) -> (u8, u8, u8, u8) {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    (r, g, b, a)
}

#[inline]
fn div255(v: u32) -> u8 {
    ((v + 1 + (v >> 8)) >> 8) as u8
}

#[inline]
fn effective_clip_bounds(
    w: usize,
    h: usize,
    clip_rect: Option<(f64, f64, f64, f64)>,
) -> Option<(i32, i32, i32, i32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (0i32, 0i32, w as i32 - 1, h as i32 - 1);
    if let Some((cx0, cy0, cx1, cy1)) = clip_rect {
        x0 = x0.max(cx0.ceil() as i32);
        y0 = y0.max(cy0.ceil() as i32);
        x1 = x1.min(cx1.floor() as i32);
        y1 = y1.min(cy1.floor() as i32);
    }
    if x0 <= x1 && y0 <= y1 {
        Some((x0, y0, x1, y1))
    } else {
        None
    }
}

/// Liang-Barsky parametric line clipping against `(min_x, min_y, max_x, max_y)`.
#[allow(clippy::too_many_arguments)]
fn clip_line_liang_barsky(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Option<(f64, f64, f64, f64)> {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let checks = [
        (-dx, x0 - min_x),
        (dx, max_x - x0),
        (-dy, y0 - min_y),
        (dy, max_y - y0),
    ];
    for (p, q) in checks {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    Some((x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy))
}

#[allow(clippy::too_many_arguments)]
fn draw_closed_world_outline_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    world_pts: &[Vec3],
    vp: Viewport,
    argb: u32,
    width: f64,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if world_pts.len() < 3 {
        return;
    }
    for i in 0..world_pts.len() {
        let a = vp.world_to_screen(world_pts[i]);
        let b = vp.world_to_screen(world_pts[(i + 1) % world_pts.len()]);
        draw_line_clipped_rgba(
            buf,
            w,
            h,
            a.x,
            a.y,
            b.x,
            b.y,
            argb,
            width,
            clip_rect,
            clip_polygons,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_rgba_affine_quad(
    dst: &mut [u8],
    dw: usize,
    dh: usize,
    src: &[u8],
    sw: usize,
    sh: usize,
    ci: &netdxf_shadow_geometry::CadImage,
    vp: Viewport,
    bg_px: [u8; 4],
    img_alpha: u8,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if img_alpha == 0 {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(dw, dh, clip_rect) else {
        return;
    };
    if sw == 0 || sh == 0 || ci.corners.len() < 4 {
        return;
    }
    let s0 = vp.world_to_screen(ci.corners[0]);
    let s1 = vp.world_to_screen(ci.corners[1]);
    let s2 = vp.world_to_screen(ci.corners[2]);
    let s3 = vp.world_to_screen(ci.corners[3]);
    let min_x = (s0.x.min(s1.x).min(s2.x).min(s3.x).floor() as i32).max(cx0);
    let max_x = (s0.x.max(s1.x).max(s2.x).max(s3.x).ceil() as i32).min(cx1);
    let min_y = (s0.y.min(s1.y).min(s2.y).min(s3.y).floor() as i32).max(cy0);
    let max_y = (s0.y.max(s1.y).max(s2.y).max(s3.y).ceil() as i32).min(cy1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    // Affine basis from top-left s3: u along (s2 - s3) when non-degenerate, else (s1 - s0);
    // v along (s0 - s3).
    let (ux, uy) = {
        let top_x = s2.x - s3.x;
        let top_y = s2.y - s3.y;
        if top_x.hypot(top_y) > 1e-6 {
            (top_x, top_y)
        } else {
            (s1.x - s0.x, s1.y - s0.y)
        }
    };
    let vx = s0.x - s3.x;
    let vy = s0.y - s3.y;
    let det = ux * vy - uy * vx;
    if det.abs() < 1e-9 {
        return;
    }
    let inv_det = 1.0 / det;
    let clip_poly: Vec<(f64, f64)> = ci
        .clip_polygon
        .iter()
        .map(|&p| {
            let sp = vp.world_to_screen(p);
            (sp.x, sp.y)
        })
        .collect();
    let has_poly_clip = clip_poly.len() >= 3;
    let needs_adjust = ci.brightness != 50 || ci.contrast != 50 || ci.fade != 0;
    let contrast = (f64::from(ci.contrast.clamp(0, 100)) / 50.0).clamp(0.0, 2.0);
    let bright = (f64::from(ci.brightness.clamp(0, 100)) - 50.0) * 2.55;
    let fade = f64::from(ci.fade.clamp(0, 100)) / 100.0;
    let inv_fade = 1.0 - fade;
    let sw_f = sw as f64;
    let sh_f = sh as f64;
    let du_dx = vy * inv_det;
    let dv_dx = -uy * inv_det;

    for py in min_y..=max_y {
        let fy = f64::from(py) + 0.5;
        let rx0 = (f64::from(min_x) + 0.5) - s3.x;
        let ry0 = fy - s3.y;
        let mut u = (rx0 * vy - ry0 * vx) * inv_det;
        let mut v = (ux * ry0 - uy * rx0) * inv_det;
        let dst_row = py as usize * dw;
        for px in min_x..=max_x {
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let fx = f64::from(px) + 0.5;
                let inside = if !clip_polygons.is_empty() && !passes_poly_clips(fx, fy, clip_polygons) {
                    false
                } else if has_poly_clip {
                    let pip = point_in_poly_2d(fx, fy, &clip_poly);
                    if ci.clip_outside { !pip } else { pip }
                } else {
                    true
                };
                if inside {
                    let sx = ((u * sw_f) as usize).min(sw - 1);
                    let sy = ((v * sh_f) as usize).min(sh - 1);
                    let s_idx = (sy * sw + sx) * 4;
                    if s_idx + 3 < src.len() {
                        let raw_sa = src[s_idx + 3];
                        let sa = if img_alpha == 255 {
                            raw_sa
                        } else {
                            div255(u32::from(raw_sa) * u32::from(img_alpha))
                        };
                        if sa > 0 {
                            let (mut sr, mut sg, mut sb) =
                                (src[s_idx], src[s_idx + 1], src[s_idx + 2]);
                            if needs_adjust {
                                let adj = |c: u8, bg_c: u8| -> u8 {
                                    let v = ((f64::from(c) - 127.5) * contrast + 127.5 + bright)
                                        .clamp(0.0, 255.0);
                                    (v * inv_fade + f64::from(bg_c) * fade)
                                        .round()
                                        .clamp(0.0, 255.0) as u8
                                };
                                sr = adj(sr, bg_px[0]);
                                sg = adj(sg, bg_px[1]);
                                sb = adj(sb, bg_px[2]);
                            }
                            let d_idx = (dst_row + px as usize) * 4;
                            if sa == 255 {
                                dst[d_idx] = sr;
                                dst[d_idx + 1] = sg;
                                dst[d_idx + 2] = sb;
                                dst[d_idx + 3] = 255;
                            } else {
                                let alpha = u32::from(sa);
                                let inv = 255 - alpha;
                                dst[d_idx] =
                                    div255(u32::from(sr) * alpha + u32::from(dst[d_idx]) * inv);
                                dst[d_idx + 1] =
                                    div255(u32::from(sg) * alpha + u32::from(dst[d_idx + 1]) * inv);
                                dst[d_idx + 2] =
                                    div255(u32::from(sb) * alpha + u32::from(dst[d_idx + 2]) * inv);
                                dst[d_idx + 3] = 255;
                            }
                        }
                    }
                }
            }
            u += du_dx;
            v += dv_dx;
        }
    }
}

#[inline]
fn point_in_poly_2d(px: f64, py: f64, poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[inline]
fn insertion_sort_active_edges(active: &mut [(f64, f64, i32, i32)]) {
    for i in 1..active.len() {
        let cur = active[i];
        let mut j = i;
        while j > 0 && active[j - 1].0 > cur.0 {
            active[j] = active[j - 1];
            j -= 1;
        }
        active[j] = cur;
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_rgba_nearest(
    dst: &mut [u8],
    dw: usize,
    dh: usize,
    src: &[u8],
    sw: usize,
    sh: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    img_alpha: u8,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if img_alpha == 0 {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(dw, dh, clip_rect) else {
        return;
    };
    let min_x = (x0.min(x1).floor() as i32).max(cx0);
    let max_x = (x0.max(x1).ceil() as i32).min(cx1);
    let min_y = (y0.min(y1).floor() as i32).max(cy0);
    let max_y = (y0.max(y1).ceil() as i32).min(cy1);
    if min_x > max_x || min_y > max_y || sw == 0 || sh == 0 {
        return;
    }
    let span_x = (x1 - x0).abs().max(1.0);
    let span_y = (y1 - y0).abs().max(1.0);
    let origin_x = x0.min(x1);
    let origin_y = y0.min(y1);
    let inv_span_x = (sw as f64) / span_x;
    let inv_span_y = (sh as f64) / span_y;
    let has_poly = !clip_polygons.is_empty();

    for py in min_y..=max_y {
        let fy = f64::from(py) + 0.5;
        let sy = (((f64::from(py) - origin_y) * inv_span_y) as isize).clamp(0, sh as isize - 1)
            as usize;
        let src_row = sy * sw;
        let dst_row = py as usize * dw;
        for px in min_x..=max_x {
            if has_poly && !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                continue;
            }
            let sx = (((f64::from(px) - origin_x) * inv_span_x) as isize)
                .clamp(0, sw as isize - 1) as usize;
            let s_idx = (src_row + sx) * 4;
            if s_idx + 3 < src.len() {
                let raw_sa = src[s_idx + 3];
                let sa = if img_alpha == 255 {
                    raw_sa
                } else {
                    div255(u32::from(raw_sa) * u32::from(img_alpha))
                };
                if sa == 0 {
                    continue;
                }
                let d_idx = (dst_row + px as usize) * 4;
                if sa == 255 {
                    dst[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
                } else {
                    let alpha = u32::from(sa);
                    let inv = 255 - alpha;
                    dst[d_idx] = div255(u32::from(src[s_idx]) * alpha + u32::from(dst[d_idx]) * inv);
                    dst[d_idx + 1] =
                        div255(u32::from(src[s_idx + 1]) * alpha + u32::from(dst[d_idx + 1]) * inv);
                    dst[d_idx + 2] =
                        div255(u32::from(src[s_idx + 2]) * alpha + u32::from(dst[d_idx + 2]) * inv);
                    dst[d_idx + 3] = 255;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_clipped_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    argb: u32,
    width: f64,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let half = ((width - 1.0) * 0.5).round().max(0.0) as i32;
    let pad = f64::from(half) + 1.0;
    let Some((lx0, ly0, lx1, ly1)) = clip_line_liang_barsky(
        x0,
        y0,
        x1,
        y1,
        f64::from(cx0) - pad,
        f64::from(cy0) - pad,
        f64::from(cx1) + pad,
        f64::from(cy1) + pad,
    ) else {
        return;
    };

    let (r, g, b, a) = argb_to_rgba(argb);
    if a == 0 {
        return;
    }
    let has_poly = !clip_polygons.is_empty();
    let mut ix0 = lx0.round() as i32;
    let mut iy0 = ly0.round() as i32;
    let ix1 = lx1.round() as i32;
    let iy1 = ly1.round() as i32;

    let dx = (ix1 - ix0).abs();
    let sx = if ix0 < ix1 { 1 } else { -1 };
    let dy = -(iy1 - iy0).abs();
    let sy = if iy0 < iy1 { 1 } else { -1 };
    let mut err = dx + dy;

    if a == 255 {
        let px_bytes = [r, g, b, 255];
        if half == 0 {
            loop {
                if ix0 >= cx0
                    && ix0 <= cx1
                    && iy0 >= cy0
                    && iy0 <= cy1
                    && (!has_poly
                        || passes_poly_clips(
                            f64::from(ix0) + 0.5,
                            f64::from(iy0) + 0.5,
                            clip_polygons,
                        ))
                {
                    let idx = (iy0 as usize * w + ix0 as usize) * 4;
                    buf[idx..idx + 4].copy_from_slice(&px_bytes);
                }
                if ix0 == ix1 && iy0 == iy1 {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    ix0 += sx;
                }
                if e2 <= dx {
                    err += dx;
                    iy0 += sy;
                }
            }
        } else {
            loop {
                let y_lo = (iy0 - half).max(cy0);
                let y_hi = (iy0 + half).min(cy1);
                let x_lo = (ix0 - half).max(cx0);
                let x_hi = (ix0 + half).min(cx1);
                for py in y_lo..=y_hi {
                    let row = py as usize * w;
                    let fy = f64::from(py) + 0.5;
                    for px in x_lo..=x_hi {
                        if has_poly
                            && !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons)
                        {
                            continue;
                        }
                        let idx = (row + px as usize) * 4;
                        buf[idx..idx + 4].copy_from_slice(&px_bytes);
                    }
                }
                if ix0 == ix1 && iy0 == iy1 {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    ix0 += sx;
                }
                if e2 <= dx {
                    err += dx;
                    iy0 += sy;
                }
            }
        }
    } else {
        let alpha = u32::from(a);
        let inv = 255 - alpha;
        let ra = u32::from(r) * alpha;
        let ga = u32::from(g) * alpha;
        let ba = u32::from(b) * alpha;
        loop {
            let y_lo = (iy0 - half).max(cy0);
            let y_hi = (iy0 + half).min(cy1);
            let x_lo = (ix0 - half).max(cx0);
            let x_hi = (ix0 + half).min(cx1);
            for py in y_lo..=y_hi {
                let row = py as usize * w;
                let fy = f64::from(py) + 0.5;
                for px in x_lo..=x_hi {
                    if has_poly && !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        continue;
                    }
                    let idx = (row + px as usize) * 4;
                    buf[idx] = div255(ra + u32::from(buf[idx]) * inv);
                    buf[idx + 1] = div255(ga + u32::from(buf[idx + 1]) * inv);
                    buf[idx + 2] = div255(ba + u32::from(buf[idx + 2]) * inv);
                    buf[idx + 3] = 255;
                }
            }
            if ix0 == ix1 && iy0 == iy1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                ix0 += sx;
            }
            if e2 <= dx {
                err += dx;
                iy0 += sy;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_disc_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    cx: f64,
    cy: f64,
    radius: f64,
    argb: u32,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    if !(cx.is_finite() && cy.is_finite() && radius.is_finite()) {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let (r, g, b, a) = argb_to_rgba(argb);
    if a == 0 {
        return;
    }
    let has_poly = !clip_polygons.is_empty();
    let rad = radius.ceil().max(1.0) as i32;
    let r2 = radius * radius;
    let icx = cx.round() as i32;
    let icy = cy.round() as i32;
    let y_lo = (icy - rad).max(cy0);
    let y_hi = (icy + rad).min(cy1);
    let x_lo = (icx - rad).max(cx0);
    let x_hi = (icx + rad).min(cx1);
    if x_lo > x_hi || y_lo > y_hi {
        return;
    }

    if a == 255 {
        let px_bytes = [r, g, b, 255];
        for py in y_lo..=y_hi {
            let oy = py - icy;
            let oy2 = f64::from(oy * oy);
            let row = py as usize * w;
            let fy = f64::from(py) + 0.5;
            for px in x_lo..=x_hi {
                let ox = px - icx;
                if f64::from(ox * ox) + oy2 <= r2
                    && (!has_poly || passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons))
                {
                    let idx = (row + px as usize) * 4;
                    buf[idx..idx + 4].copy_from_slice(&px_bytes);
                }
            }
        }
    } else {
        let alpha = u32::from(a);
        let inv = 255 - alpha;
        let ra = u32::from(r) * alpha;
        let ga = u32::from(g) * alpha;
        let ba = u32::from(b) * alpha;
        for py in y_lo..=y_hi {
            let oy = py - icy;
            let oy2 = f64::from(oy * oy);
            let row = py as usize * w;
            let fy = f64::from(py) + 0.5;
            for px in x_lo..=x_hi {
                let ox = px - icx;
                if f64::from(ox * ox) + oy2 <= r2
                    && (!has_poly || passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons))
                {
                    let idx = (row + px as usize) * 4;
                    buf[idx] = div255(ra + u32::from(buf[idx]) * inv);
                    buf[idx + 1] = div255(ga + u32::from(buf[idx + 1]) * inv);
                    buf[idx + 2] = div255(ba + u32::from(buf[idx + 2]) * inv);
                    buf[idx + 3] = 255;
                }
            }
        }
    }
}

struct AetEdge {
    y_start: i32,
    y_end: i32,
    x: f64,
    inv_slope: f64,
    dir: i32,
}

fn build_aet_edges(contours: &[Vec<(f64, f64)>], cy0: i32, cy1: i32) -> Vec<AetEdge> {
    let mut edges = Vec::new();
    for poly in contours {
        let n = poly.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (x0, y0) = poly[i];
            let (x1, y1) = poly[(i + 1) % n];
            let dy = y1 - y0;
            if dy.abs() < 1e-12 {
                continue;
            }
            let (ymin, ymax, xmin, inv_slope, dir) = if y0 < y1 {
                (y0, y1, x0, (x1 - x0) / dy, 1)
            } else {
                (y1, y0, x1, (x0 - x1) / (y0 - y1), -1)
            };
            let ys = (ymin - 0.5).ceil() as i32;
            let ye = (ymax - 0.5).floor() as i32;
            if ys > ye || ye < cy0 || ys > cy1 {
                continue;
            }
            let clamped_ys = ys.max(cy0);
            let clamped_ye = ye.min(cy1);
            let x_at_start = xmin + (f64::from(clamped_ys) + 0.5 - ymin) * inv_slope;
            edges.push(AetEdge {
                y_start: clamped_ys,
                y_end: clamped_ye,
                x: x_at_start,
                inv_slope,
                dir,
            });
        }
    }
    edges.sort_by_key(|e| e.y_start);
    edges
}

/// Active Edge Table (AET) scanline rasterizer with hoisted opaque/translucent span blending
/// and optional polygonal/inverted clip mask support.
#[allow(clippy::too_many_arguments)]
fn fill_contours_aet_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    contours: &[Vec<(f64, f64)>],
    fill_rule: CadFillRule,
    argb: u32,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let (r, g, b, a) = argb_to_rgba(argb);
    if a == 0 {
        return;
    }
    let edges = build_aet_edges(contours, cy0, cy1);
    if edges.is_empty() {
        return;
    }

    let y_first = edges[0].y_start;
    let y_last = edges.iter().map(|e| e.y_end).max().unwrap_or(y_first);
    let mut active: Vec<(f64, f64, i32, i32)> = Vec::new(); // (x, inv_slope, y_end, dir)
    let mut next_edge = 0usize;

    let opaque = a == 255;
    let px_bytes = [r, g, b, 255];
    let alpha = u32::from(a);
    let inv = 255 - alpha;
    let ra = u32::from(r) * alpha;
    let ga = u32::from(g) * alpha;
    let ba = u32::from(b) * alpha;

    for py in y_first..=y_last {
        while next_edge < edges.len() && edges[next_edge].y_start <= py {
            let e = &edges[next_edge];
            active.push((e.x, e.inv_slope, e.y_end, e.dir));
            next_edge += 1;
        }
        active.retain(|e| e.2 >= py);
        if active.len() < 2 {
            for e in &mut active {
                e.0 += e.1;
            }
            continue;
        }
        insertion_sort_active_edges(&mut active);

        let row = py as usize * w;
        let fy = f64::from(py) + 0.5;
        match fill_rule {
            CadFillRule::EvenOdd => {
                let mut merged: Option<(i32, i32)> = None;
                for pair in active.chunks_exact(2) {
                    let x0 = ((pair[0].0 - 0.5).ceil() as i32).max(cx0);
                    let x1 = ((pair[1].0 - 0.5).floor() as i32).min(cx1);
                    if x0 <= x1 {
                        match merged {
                            Some((m0, m1)) if x0 <= m1 + 1 => {
                                merged = Some((m0, m1.max(x1)));
                            }
                            Some((m0, m1)) => {
                                fill_span(
                                    buf,
                                    row,
                                    fy,
                                    m0,
                                    m1,
                                    opaque,
                                    px_bytes,
                                    ra,
                                    ga,
                                    ba,
                                    inv,
                                    clip_polygons,
                                );
                                merged = Some((x0, x1));
                            }
                            None => {
                                merged = Some((x0, x1));
                            }
                        }
                    }
                }
                if let Some((m0, m1)) = merged {
                    fill_span(
                        buf,
                        row,
                        fy,
                        m0,
                        m1,
                        opaque,
                        px_bytes,
                        ra,
                        ga,
                        ba,
                        inv,
                        clip_polygons,
                    );
                }
            }
            CadFillRule::NonZero => {
                let mut winding = 0i32;
                let mut merged: Option<(i32, i32)> = None;
                for pair in active.windows(2) {
                    winding += pair[0].3;
                    if winding != 0 {
                        let x0 = ((pair[0].0 - 0.5).ceil() as i32).max(cx0);
                        let x1 = ((pair[1].0 - 0.5).floor() as i32).min(cx1);
                        if x0 <= x1 {
                            match merged {
                                Some((m0, m1)) if x0 <= m1 + 1 => {
                                    merged = Some((m0, m1.max(x1)));
                                }
                                Some((m0, m1)) => {
                                    fill_span(
                                        buf,
                                        row,
                                        fy,
                                        m0,
                                        m1,
                                        opaque,
                                        px_bytes,
                                        ra,
                                        ga,
                                        ba,
                                        inv,
                                        clip_polygons,
                                    );
                                    merged = Some((x0, x1));
                                }
                                None => {
                                    merged = Some((x0, x1));
                                }
                            }
                        }
                    }
                }
                if let Some((m0, m1)) = merged {
                    fill_span(
                        buf,
                        row,
                        fy,
                        m0,
                        m1,
                        opaque,
                        px_bytes,
                        ra,
                        ga,
                        ba,
                        inv,
                        clip_polygons,
                    );
                }
            }
        }
        for e in &mut active {
            e.0 += e.1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_contours_gradient_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    contours: &[Vec<(f64, f64)>],
    fill_rule: CadFillRule,
    gradient: &CadGradient,
    alpha: u8,
    vp: Viewport,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPolygon],
) {
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let edges = build_aet_edges(contours, cy0, cy1);
    if edges.is_empty() {
        return;
    }
    let has_poly = !clip_polygons.is_empty();
    if alpha == 0 {
        return;
    }
    let plan = GradientPlan::from_cad_gradient(gradient, alpha);
    let inv_frame = gradient.frame.try_inverse(1e-9).unwrap_or_default();
    // Precompute 256-entry RGBA8 lookup table once per gradient fill
    let mut lut = [[0u8; 4]; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let c = sample_gradient_color(&plan, (i as f64) / 255.0);
        let (r, g, b, a) = argb_to_rgba(c);
        *slot = [r, g, b, a];
    }
    let step_x_world = vp.screen_to_world(Vec3::xy(1.0, 0.0)) - vp.screen_to_world(Vec3::ZERO);
    let dlocal_dx = inv_frame.direction(step_x_world);
    let vx = plan.end.x - plan.start.x;
    let vy = plan.end.y - plan.start.y;
    let lin_denom = vx * vx + vy * vy;
    let dt_dx_lin = if !plan.radial && lin_denom > 1e-12 {
        (dlocal_dx.x * vx + dlocal_dx.y * vy) / lin_denom
    } else {
        0.0
    };
    let inv_rad = 1.0 / plan.radius.max(1e-6);

    let y_first = edges[0].y_start;
    let y_last = edges.iter().map(|e| e.y_end).max().unwrap_or(y_first);
    let mut active: Vec<(f64, f64, i32, i32)> = Vec::new();
    let mut next_edge = 0usize;

    for py in y_first..=y_last {
        while next_edge < edges.len() && edges[next_edge].y_start <= py {
            let e = &edges[next_edge];
            active.push((e.x, e.inv_slope, e.y_end, e.dir));
            next_edge += 1;
        }
        active.retain(|e| e.2 >= py);
        if active.len() < 2 {
            for e in &mut active {
                e.0 += e.1;
            }
            continue;
        }
        insertion_sort_active_edges(&mut active);

        let row = py as usize * w;
        let fy = f64::from(py) + 0.5;
        let mut paint_span = |x0: i32, x1: i32| {
            let w0 = vp.screen_to_world(Vec3::xy(f64::from(x0) + 0.5, fy));
            let mut local = inv_frame.point(w0);
            if !plan.radial {
                let mut t = if lin_denom <= 1e-12 {
                    0.0
                } else {
                    ((local.x - plan.start.x) * vx + (local.y - plan.start.y) * vy) / lin_denom
                };
                for px in x0..=x1 {
                    if !has_poly || passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        let li = (t.clamp(0.0, 1.0) * 255.0).round() as usize;
                        let [r, g, b, a] = lut[li];
                        let idx = (row + px as usize) * 4;
                        if a == 255 {
                            buf[idx] = r;
                            buf[idx + 1] = g;
                            buf[idx + 2] = b;
                            buf[idx + 3] = 255;
                        } else if a > 0 {
                            let da = buf[idx + 3];
                            if da == 0 {
                                buf[idx] = r;
                                buf[idx + 1] = g;
                                buf[idx + 2] = b;
                                buf[idx + 3] = a;
                            } else if da == 255 {
                                let aa = u32::from(a);
                                let inv = 255 - aa;
                                buf[idx] = div255(u32::from(r) * aa + u32::from(buf[idx]) * inv);
                                buf[idx + 1] =
                                    div255(u32::from(g) * aa + u32::from(buf[idx + 1]) * inv);
                                buf[idx + 2] =
                                    div255(u32::from(b) * aa + u32::from(buf[idx + 2]) * inv);
                                buf[idx + 3] = 255;
                            } else {
                                let aa = u32::from(a);
                                let inv = 255 - aa;
                                let d_w = u32::from(div255(u32::from(da) * inv));
                                let out_a = (aa + d_w).min(255);
                                buf[idx] = ((u32::from(r) * aa + u32::from(buf[idx]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 1] = ((u32::from(g) * aa + u32::from(buf[idx + 1]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 2] = ((u32::from(b) * aa + u32::from(buf[idx + 2]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 3] = out_a as u8;
                            }
                        }
                    }
                    t += dt_dx_lin;
                }
            } else {
                for px in x0..=x1 {
                    if !has_poly || passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        let dx = local.x - plan.start.x;
                        let dy = local.y - plan.start.y;
                        let t = (dx.hypot(dy) * inv_rad).clamp(0.0, 1.0);
                        let li = (t * 255.0).round() as usize;
                        let [r, g, b, a] = lut[li];
                        let idx = (row + px as usize) * 4;
                        if a == 255 {
                            buf[idx] = r;
                            buf[idx + 1] = g;
                            buf[idx + 2] = b;
                            buf[idx + 3] = 255;
                        } else if a > 0 {
                            let da = buf[idx + 3];
                            if da == 0 {
                                buf[idx] = r;
                                buf[idx + 1] = g;
                                buf[idx + 2] = b;
                                buf[idx + 3] = a;
                            } else if da == 255 {
                                let aa = u32::from(a);
                                let inv = 255 - aa;
                                buf[idx] = div255(u32::from(r) * aa + u32::from(buf[idx]) * inv);
                                buf[idx + 1] =
                                    div255(u32::from(g) * aa + u32::from(buf[idx + 1]) * inv);
                                buf[idx + 2] =
                                    div255(u32::from(b) * aa + u32::from(buf[idx + 2]) * inv);
                                buf[idx + 3] = 255;
                            } else {
                                let aa = u32::from(a);
                                let inv = 255 - aa;
                                let d_w = u32::from(div255(u32::from(da) * inv));
                                let out_a = (aa + d_w).min(255);
                                buf[idx] = ((u32::from(r) * aa + u32::from(buf[idx]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 1] = ((u32::from(g) * aa + u32::from(buf[idx + 1]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 2] = ((u32::from(b) * aa + u32::from(buf[idx + 2]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                buf[idx + 3] = out_a as u8;
                            }
                        }
                    }
                    local = local + dlocal_dx;
                }
            }
        };

        match fill_rule {
            CadFillRule::EvenOdd => {
                let mut merged: Option<(i32, i32)> = None;
                for pair in active.chunks_exact(2) {
                    let x0 = ((pair[0].0 - 0.5).ceil() as i32).max(cx0);
                    let x1 = ((pair[1].0 - 0.5).floor() as i32).min(cx1);
                    if x0 <= x1 {
                        match merged {
                            Some((m0, m1)) if x0 <= m1 + 1 => {
                                merged = Some((m0, m1.max(x1)));
                            }
                            Some((m0, m1)) => {
                                paint_span(m0, m1);
                                merged = Some((x0, x1));
                            }
                            None => {
                                merged = Some((x0, x1));
                            }
                        }
                    }
                }
                if let Some((m0, m1)) = merged {
                    paint_span(m0, m1);
                }
            }
            CadFillRule::NonZero => {
                let mut winding = 0i32;
                let mut merged: Option<(i32, i32)> = None;
                for pair in active.windows(2) {
                    winding += pair[0].3;
                    if winding != 0 {
                        let x0 = ((pair[0].0 - 0.5).ceil() as i32).max(cx0);
                        let x1 = ((pair[1].0 - 0.5).floor() as i32).min(cx1);
                        if x0 <= x1 {
                            match merged {
                                Some((m0, m1)) if x0 <= m1 + 1 => {
                                    merged = Some((m0, m1.max(x1)));
                                }
                                Some((m0, m1)) => {
                                    paint_span(m0, m1);
                                    merged = Some((x0, x1));
                                }
                                None => {
                                    merged = Some((x0, x1));
                                }
                            }
                        }
                    }
                }
                if let Some((m0, m1)) = merged {
                    paint_span(m0, m1);
                }
            }
        }
        for e in &mut active {
            e.0 += e.1;
        }
    }
}

#[inline]
fn sample_gradient_color(plan: &GradientPlan, t: f64) -> u32 {
    if plan.colors.is_empty() {
        return plan.color1;
    }
    if plan.colors.len() == 1 || t <= plan.positions[0] {
        return plan.colors[0];
    }
    let last = plan.colors.len() - 1;
    if t >= plan.positions[last] {
        return plan.colors[last];
    }
    for i in 0..last {
        let p0 = plan.positions[i];
        let p1 = plan.positions[i + 1];
        if t >= p0 && t <= p1 {
            let f = if (p1 - p0).abs() < 1e-9 {
                0.0
            } else {
                (t - p0) / (p1 - p0)
            };
            let c0 = plan.colors[i];
            let c1 = plan.colors[i + 1];
            let lerp = |shift: u32| -> u32 {
                let a = ((c0 >> shift) & 0xFF) as f64;
                let b = ((c1 >> shift) & 0xFF) as f64;
                ((a + (b - a) * f).round().clamp(0.0, 255.0) as u32) << shift
            };
            return lerp(24) | lerp(16) | lerp(8) | lerp(0);
        }
    }
    plan.colors[last]
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn fill_span(
    buf: &mut [u8],
    row: usize,
    fy: f64,
    x0: i32,
    x1: i32,
    opaque: bool,
    px_bytes: [u8; 4],
    ra: u32,
    ga: u32,
    ba: u32,
    inv: u32,
    clip_polygons: &[ScreenClipPolygon],
) {
    if clip_polygons.is_empty() {
        let start = (row + x0 as usize) * 4;
        let end = (row + x1 as usize + 1) * 4;
        if opaque {
            for chunk in buf[start..end].chunks_exact_mut(4) {
                chunk.copy_from_slice(&px_bytes);
            }
        } else {
            for chunk in buf[start..end].chunks_exact_mut(4) {
                chunk[0] = div255(ra + u32::from(chunk[0]) * inv);
                chunk[1] = div255(ga + u32::from(chunk[1]) * inv);
                chunk[2] = div255(ba + u32::from(chunk[2]) * inv);
                chunk[3] = 255;
            }
        }
    } else {
        for px in x0..=x1 {
            if !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                continue;
            }
            let idx = (row + px as usize) * 4;
            if opaque {
                buf[idx..idx + 4].copy_from_slice(&px_bytes);
            } else {
                buf[idx] = div255(ra + u32::from(buf[idx]) * inv);
                buf[idx + 1] = div255(ga + u32::from(buf[idx + 1]) * inv);
                buf[idx + 2] = div255(ba + u32::from(buf[idx + 2]) * inv);
                buf[idx + 3] = 255;
            }
        }
    }
}

/// Software stroke-glyph rasterizer fallback for [`ProGpuTextRunBatch`] in `rasterize_rgba8`.
fn draw_vector_text_run_rgba(buf: &mut [u8], w: usize, h: usize, run: &ProGpuTextRunBatch) {
    if run.text.is_empty() || run.font_px < 1.5 {
        return;
    }
    let scale = run.font_px / 6.0;
    let adv = run.font_px * 0.62;
    let wf = if run.width_factor.is_finite() && run.width_factor > 0.05 {
        run.width_factor
    } else {
        1.0
    };
    let ob_deg = if run.oblique_degrees.abs() > 1e-3 {
        run.oblique_degrees
    } else if run.italic {
        12.0
    } else {
        0.0
    };
    let shear = -ob_deg.clamp(-85.0, 85.0).to_radians().tan();
    let (ax, ay) = if run.x_axis.0.hypot(run.x_axis.1) > 1e-6
        && run.y_axis.0.hypot(run.y_axis.1) > 1e-6
    {
        (run.x_axis, run.y_axis)
    } else {
        let (sin_a, cos_a) = run.angle_rad.sin_cos();
        ((cos_a, sin_a), (-sin_a, cos_a))
    };
    let sw = (run.font_px * if run.bold { 0.14 } else { 0.1 }).clamp(1.0, 3.0);
    let mut pen_x = 0.0f64;
    for ch in run.text.chars() {
        if let Some(strokes) = simple_vector_glyph(ch) {
            for &(x0, y0, x1, y1) in strokes {
                let lx0 = pen_x + f64::from(x0) * scale;
                let ly0 = -f64::from(y0) * scale;
                let lx1 = pen_x + f64::from(x1) * scale;
                let ly1 = -f64::from(y1) * scale;
                let px0 = lx0 * wf + ly0 * shear;
                let px1 = lx1 * wf + ly1 * shear;
                let sx0 = run.x + px0 * ax.0 + ly0 * ay.0;
                let sy0 = run.y + px0 * ax.1 + ly0 * ay.1;
                let sx1 = run.x + px1 * ax.0 + ly1 * ay.0;
                let sy1 = run.y + px1 * ax.1 + ly1 * ay.1;
                draw_line_clipped_rgba(
                    buf,
                    w,
                    h,
                    sx0,
                    sy0,
                    sx1,
                    sy1,
                    run.argb,
                    sw,
                    run.clip_rect,
                    &run.clip_polygons,
                );
            }
        }
        pen_x += adv;
    }
}

/// Minimal 4x6 vector stroke table (y=0 baseline, y=6 cap-height) for headless RGBA8 text fallback.
fn simple_vector_glyph(ch: char) -> Option<&'static [(u8, u8, u8, u8)]> {
    match ch.to_ascii_uppercase() {
        ' ' => None,
        '0' => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 0), (0, 0, 3, 6)]),
        '1' => Some(&[(1, 5, 2, 6), (2, 6, 2, 0), (0, 0, 3, 0)]),
        '2' => Some(&[(0, 5, 1, 6), (1, 6, 2, 6), (2, 6, 3, 5), (3, 5, 3, 4), (3, 4, 0, 0), (0, 0, 3, 0)]),
        '3' => Some(&[(0, 6, 3, 6), (3, 6, 3, 0), (3, 0, 0, 0), (1, 3, 3, 3)]),
        '4' => Some(&[(0, 6, 0, 3), (0, 3, 3, 3), (3, 6, 3, 0)]),
        '5' => Some(&[(3, 6, 0, 6), (0, 6, 0, 3), (0, 3, 3, 3), (3, 3, 3, 0), (3, 0, 0, 0)]),
        '6' => Some(&[(3, 6, 0, 6), (0, 6, 0, 0), (0, 0, 3, 0), (3, 0, 3, 3), (3, 3, 0, 3)]),
        '7' => Some(&[(0, 6, 3, 6), (3, 6, 1, 0)]),
        '8' => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 0), (0, 3, 3, 3)]),
        '9' => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 3), (0, 3, 3, 3)]),
        'A' => Some(&[(0, 0, 1, 6), (1, 6, 2, 6), (2, 6, 3, 0), (0, 2, 3, 2)]),
        'B' => Some(&[(0, 0, 0, 6), (0, 6, 2, 6), (2, 6, 3, 5), (3, 5, 2, 3), (0, 3, 2, 3), (2, 3, 3, 1), (3, 1, 2, 0), (2, 0, 0, 0)]),
        'C' => Some(&[(3, 6, 0, 6), (0, 6, 0, 0), (0, 0, 3, 0)]),
        'D' => Some(&[(0, 0, 0, 6), (0, 6, 2, 6), (2, 6, 3, 4), (3, 4, 3, 2), (3, 2, 2, 0), (2, 0, 0, 0)]),
        'E' => Some(&[(3, 6, 0, 6), (0, 6, 0, 0), (0, 0, 3, 0), (0, 3, 2, 3)]),
        'F' => Some(&[(3, 6, 0, 6), (0, 6, 0, 0), (0, 3, 2, 3)]),
        'G' => Some(&[(3, 6, 0, 6), (0, 6, 0, 0), (0, 0, 3, 0), (3, 0, 3, 3), (3, 3, 1, 3)]),
        'H' => Some(&[(0, 0, 0, 6), (3, 0, 3, 6), (0, 3, 3, 3)]),
        'I' => Some(&[(0, 6, 3, 6), (1, 6, 1, 0), (0, 0, 3, 0)]),
        'J' => Some(&[(0, 6, 3, 6), (2, 6, 2, 0), (2, 0, 0, 0), (0, 0, 0, 2)]),
        'K' => Some(&[(0, 0, 0, 6), (3, 6, 0, 3), (0, 3, 3, 0)]),
        'L' => Some(&[(0, 6, 0, 0), (0, 0, 3, 0)]),
        'M' => Some(&[(0, 0, 0, 6), (0, 6, 1, 3), (1, 3, 3, 6), (3, 6, 3, 0)]),
        'N' => Some(&[(0, 0, 0, 6), (0, 6, 3, 0), (3, 0, 3, 6)]),
        'O' => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 0)]),
        'P' => Some(&[(0, 0, 0, 6), (0, 6, 3, 6), (3, 6, 3, 3), (3, 3, 0, 3)]),
        'Q' => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 0), (2, 2, 3, 0)]),
        'R' => Some(&[(0, 0, 0, 6), (0, 6, 3, 6), (3, 6, 3, 3), (3, 3, 0, 3), (1, 3, 3, 0)]),
        'S' => Some(&[(3, 6, 0, 6), (0, 6, 0, 3), (0, 3, 3, 3), (3, 3, 3, 0), (3, 0, 0, 0)]),
        'T' => Some(&[(0, 6, 3, 6), (1, 6, 1, 0)]),
        'U' => Some(&[(0, 6, 0, 0), (0, 0, 3, 0), (3, 0, 3, 6)]),
        'V' => Some(&[(0, 6, 1, 0), (1, 0, 3, 6)]),
        'W' => Some(&[(0, 6, 0, 0), (0, 0, 1, 3), (1, 3, 3, 0), (3, 0, 3, 6)]),
        'X' => Some(&[(0, 0, 3, 6), (0, 6, 3, 0)]),
        'Y' => Some(&[(0, 6, 1, 3), (3, 6, 1, 3), (1, 3, 1, 0)]),
        'Z' => Some(&[(0, 6, 3, 6), (3, 6, 0, 0), (0, 0, 3, 0)]),
        '-' => Some(&[(0, 3, 3, 3)]),
        '+' => Some(&[(0, 3, 3, 3), (1, 1, 1, 5)]),
        '.' => Some(&[(1, 0, 2, 0), (1, 1, 2, 1)]),
        ',' => Some(&[(2, 1, 1, 0)]),
        ':' => Some(&[(1, 1, 2, 1), (1, 4, 2, 4)]),
        '/' => Some(&[(0, 0, 3, 6)]),
        '(' => Some(&[(2, 6, 1, 4), (1, 4, 1, 2), (1, 2, 2, 0)]),
        ')' => Some(&[(1, 6, 2, 4), (2, 4, 2, 2), (2, 2, 1, 0)]),
        '=' => Some(&[(0, 2, 3, 2), (0, 4, 3, 4)]),
        '°' => Some(&[(1, 4, 2, 4), (2, 4, 2, 6), (2, 6, 1, 6), (1, 6, 1, 4)]),
        '±' => Some(&[(0, 4, 3, 4), (1, 2, 1, 6), (0, 1, 3, 1)]),
        '⌀' | 'Ø' => Some(&[(0, 1, 3, 1), (3, 1, 3, 5), (3, 5, 0, 5), (0, 5, 0, 1), (0, 0, 3, 6)]),
        _ => Some(&[(0, 0, 3, 0), (3, 0, 3, 6), (3, 6, 0, 6), (0, 6, 0, 0)]),
    }
}
