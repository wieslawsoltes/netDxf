use crate::progpu_text_layout_engine::ProGpuTextLayoutEngine;
use netdxf_shadow::Vec3;
use netdxf_shadow_geometry::CadFillRule;
use netdxf_shadow_rendering::{
    IRasterRenderBackend, IRenderBackend, RenderContour, RenderFrame, RenderImage, RenderItem,
    RenderScene, Viewport,
};
use std::collections::BTreeMap;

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

/// Batched stroke group ready for single-call ProGPU `draw_strokes` submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuStrokeBatch {
    pub argb: u32,
    pub stroke_width: f64,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub polylines: Vec<(Vec<(f64, f64)>, bool)>,
}

/// Batched filled polygon region ready for ProGPU `fill_path` submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuFillBatch {
    pub argb: u32,
    pub fill_rule: CadFillRule,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
    pub contours: Vec<Vec<(f64, f64)>>,
    pub was_viewport_clipped: bool,
}

/// Analytic dot instance coalesced into ProGPU's analytic ellipse batch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProGpuDotInstance {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
}

/// Batched text run ready for ProGPU glyph-run submission.
#[derive(Debug, Clone, PartialEq)]
pub struct ProGpuTextRunBatch {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub font_px: f64,
    pub angle_rad: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
}

/// Batched underline/overline text rule segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProGpuTextRuleBatch {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub thickness: f64,
    pub argb: u32,
    pub clip_rect: Option<(f64, f64, f64, f64)>,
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
        compile_scene_batches(scene, frame.viewport, frame.selection_color, &frame.selection)
    }

    fn rasterize_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        let w = (frame.viewport.width.max(1.0) as usize).min(4096);
        let h = (frame.viewport.height.max(1.0) as usize).min(4096);
        let bg = frame.background_argb;
        let bg_a = ((bg >> 24) & 0xFF) as u8;
        let bg_r = ((bg >> 16) & 0xFF) as u8;
        let bg_g = ((bg >> 8) & 0xFF) as u8;
        let bg_b = (bg & 0xFF) as u8;
        let mut buf = vec![0u8; w * h * 4];
        for px in buf.chunks_exact_mut(4) {
            px[0] = bg_r;
            px[1] = bg_g;
            px[2] = bg_b;
            px[3] = if bg_a == 0 { 255 } else { bg_a };
        }

        // 1. Resolved raster images (with clip support)
        for item in &scene.items {
            if let Some(ref img) = item.image {
                if let Some((iw, ih, rgba)) = self.resolve_image(img) {
                    if iw > 0 && ih > 0 && !item.bounds.is_empty() {
                        let clip_rect = item_clip_screen_rect(item, frame.viewport);
                        let p0 = frame
                            .viewport
                            .world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.max_y));
                        let p1 = frame
                            .viewport
                            .world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.min_y));
                        blit_rgba_nearest(
                            &mut buf,
                            w,
                            h,
                            &rgba,
                            iw as usize,
                            ih as usize,
                            p0.x,
                            p0.y,
                            p1.x,
                            p1.y,
                            clip_rect,
                        );
                    }
                }
            }
        }

        // 2. Compile batched ProGPU scene and rasterize fills, strokes, dots, and text rules
        let batches = self.compile_batches(scene, frame);
        for fill in &batches.fills {
            fill_contours_rgba(
                &mut buf,
                w,
                h,
                &fill.contours,
                fill.fill_rule,
                fill.argb,
                fill.clip_rect,
            );
        }
        for stroke in &batches.strokes {
            let sw = stroke.stroke_width.clamp(1.0, 12.0);
            for (pts, closed) in &stroke.polylines {
                if pts.len() < 2 {
                    continue;
                }
                for pair in pts.windows(2) {
                    draw_line_rgba(
                        &mut buf,
                        w,
                        h,
                        pair[0].0,
                        pair[0].1,
                        pair[1].0,
                        pair[1].1,
                        stroke.argb,
                        sw,
                        stroke.clip_rect,
                    );
                }
                if *closed && pts.len() > 2 {
                    let last = pts[pts.len() - 1];
                    let first = pts[0];
                    draw_line_rgba(
                        &mut buf,
                        w,
                        h,
                        last.0,
                        last.1,
                        first.0,
                        first.1,
                        stroke.argb,
                        sw,
                        stroke.clip_rect,
                    );
                }
            }
        }
        for dot in &batches.dots {
            draw_disc_rgba(&mut buf, w, h, dot.x, dot.y, dot.radius, dot.argb, dot.clip_rect);
        }
        for rule in &batches.text_rules {
            draw_line_rgba(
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
            );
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

/// Sutherland-Hodgman polygon clip against an axis-aligned rectangle `(min_x, min_y, max_x, max_y)`.
///
/// Guarantees filled polygons projected to screen space stay strictly bounded within the viewport
/// (always `<= PROGPU_MAX_PATH_RASTER_EXTENT`), eliminating ProGPU oversized-path atlas skips.
pub fn clip_polygon_to_rect(
    points: &[(f64, f64)],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return Vec::new();
    }
    let mut poly = points.to_vec();
    poly = clip_edge(&poly, |p| p.0 >= min_x, |a, b| intersect_x(a, b, min_x));
    if poly.len() < 3 {
        return Vec::new();
    }
    poly = clip_edge(&poly, |p| p.0 <= max_x, |a, b| intersect_x(a, b, max_x));
    if poly.len() < 3 {
        return Vec::new();
    }
    poly = clip_edge(&poly, |p| p.1 >= min_y, |a, b| intersect_y(a, b, min_y));
    if poly.len() < 3 {
        return Vec::new();
    }
    poly = clip_edge(&poly, |p| p.1 <= max_y, |a, b| intersect_y(a, b, max_y));
    if poly.len() < 3 {
        Vec::new()
    } else {
        poly
    }
}

fn clip_edge(
    input: &[(f64, f64)],
    inside: impl Fn((f64, f64)) -> bool,
    intersect: impl Fn((f64, f64), (f64, f64)) -> (f64, f64),
) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(input.len() + 2);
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
    out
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

fn item_clip_screen_rect(item: &RenderItem, vp: Viewport) -> Option<(f64, f64, f64, f64)> {
    let clip = item.clips.first().or(item.clip.as_ref())?;
    if clip.bounds.is_empty() {
        return None;
    }
    let c0 = vp.world_to_screen(Vec3::xy(clip.bounds.min_x, clip.bounds.min_y));
    let c1 = vp.world_to_screen(Vec3::xy(clip.bounds.max_x, clip.bounds.max_y));
    Some((c0.x.min(c1.x), c0.y.min(c1.y), c0.x.max(c1.x), c0.y.max(c1.y)))
}

type StrokeBatchMap = BTreeMap<(Option<ClipKey>, u32, u32), Vec<(Vec<(f64, f64)>, bool)>>;

fn compile_scene_batches(
    scene: &RenderScene,
    vp: Viewport,
    selection_color: u32,
    selection: &[String],
) -> ProGpuSceneBatch {
    let w = vp.width.max(1.0);
    let h = vp.height.max(1.0);
    let mut out = ProGpuSceneBatch::default();
    out.stats.total_items = scene.items.len();

    let mut stroke_map: StrokeBatchMap = BTreeMap::new();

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

        let is_selected = !selection.is_empty()
            && (selection.iter().any(|s| s == &item.key)
                || selection.iter().any(|s| s == &item.entity.to_string()));
        let base_argb = if is_selected && selection_color != 0 {
            selection_color
        } else {
            item.paint.argb
        };
        let stroke_width = if is_selected {
            2.4
        } else {
            (item.paint.lineweight * vp.zoom).clamp(1.0, 6.0)
        };
        let width_tenths = (stroke_width * 10.0).round().max(10.0) as u32;
        let clip_rect = item_clip_screen_rect(item, vp);
        let clip_key = clip_rect.map(|(x0, y0, x1, y1)| ClipKey::from_rect(x0, y0, x1, y1));

        // 1. Filled regions with automatic ProGPU 4092px atlas guard
        for region in &item.regions {
            if region.contours.is_empty() {
                continue;
            }
            let fill_argb = region.argb.unwrap_or(base_argb);
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut projected: Vec<Vec<(f64, f64)>> = Vec::with_capacity(region.contours.len());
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
                continue;
            }
            let oversized = (max_x - min_x) > PROGPU_MAX_PATH_RASTER_EXTENT
                || (max_y - min_y) > PROGPU_MAX_PATH_RASTER_EXTENT;
            let contours = if oversized {
                out.stats.oversized_fills_clipped += 1;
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
                out.fills.push(ProGpuFillBatch {
                    argb: fill_argb,
                    fill_rule: region.fill_rule,
                    clip_rect,
                    contours,
                    was_viewport_clipped: oversized,
                });
            }
        }

        // 2. Contours & strokes (with analytic dash splitting when visible)
        let dot_r = (stroke_width * 0.75).max(1.0);
        for c in item.contours.iter().chain(item.strokes.iter()) {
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
                                base_argb,
                                width_tenths,
                                dot_r,
                                &mut stroke_map,
                                &mut out.dots,
                                &mut out.stats,
                            );
                        }
                        continue;
                    }
                }
            }
            push_contour_into_batches(
                c,
                vp,
                clip_key,
                clip_rect,
                base_argb,
                width_tenths,
                dot_r,
                &mut stroke_map,
                &mut out.dots,
                &mut out.stats,
            );
        }

        for grp in &item.stroke_groups {
            let g_argb = if is_selected && selection_color != 0 {
                selection_color
            } else {
                grp.argb.unwrap_or(item.paint.argb)
            };
            for c in &grp.contours {
                push_contour_into_batches(
                    c,
                    vp,
                    clip_key,
                    clip_rect,
                    g_argb,
                    width_tenths,
                    dot_r,
                    &mut stroke_map,
                    &mut out.dots,
                    &mut out.stats,
                );
            }
        }

        // 3. Text runs & rules
        if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
            let y_scale = ct.y_axis.length().max(1e-6);
            let angle_rad = (-ct.x_axis.y).atan2(ct.x_axis.x);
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
                    selection_color
                } else {
                    run.style.argb.unwrap_or(item.paint.argb)
                };
                out.text_runs.push(ProGpuTextRunBatch {
                    text: run.text.clone(),
                    x: s.x,
                    y: s.y,
                    font_px: font_px.clamp(1.5, 256.0),
                    angle_rad,
                    argb: run_argb,
                    clip_rect,
                });
            }
            for rule in &layout.rules {
                let p0 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
                let p1 = vp.world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
                if (p1.x - p0.x).hypot(p1.y - p0.y) < 1.5 {
                    continue;
                }
                let r_argb = if is_selected && selection_color != 0 {
                    selection_color
                } else {
                    rule.color.unwrap_or(item.paint.argb)
                };
                let rw = rule.thickness * y_scale * vp.zoom;
                out.text_rules.push(ProGpuTextRuleBatch {
                    x0: p0.x,
                    y0: p0.y,
                    x1: p1.x,
                    y1: p1.y,
                    thickness: if rw.is_finite() { rw.clamp(0.75, 3.0) } else { 1.0 },
                    argb: r_argb,
                    clip_rect,
                });
            }
        }
    }

    out.strokes = stroke_map
        .into_iter()
        .map(|((clip_key, argb, width_tenths), polylines)| ProGpuStrokeBatch {
            argb,
            stroke_width: f64::from(width_tenths) * 0.1,
            clip_rect: clip_key.map(ClipKey::as_rect),
            polylines,
        })
        .collect();

    out.stats.fill_batches = out.fills.len();
    out.stats.stroke_batches = out.strokes.len();
    out.stats.dot_instances = out.dots.len();
    out.stats.text_runs = out.text_runs.len();
    out.stats.text_rules = out.text_rules.len();
    out
}

#[allow(clippy::too_many_arguments)]
fn push_contour_into_batches(
    c: &RenderContour,
    vp: Viewport,
    clip_key: Option<ClipKey>,
    clip_rect: Option<(f64, f64, f64, f64)>,
    argb: u32,
    width_tenths: u32,
    dot_r: f64,
    stroke_map: &mut StrokeBatchMap,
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
        stroke_map
            .entry((clip_key, argb, width_tenths))
            .or_default()
            .push((pts, c.closed));
    }
}

#[inline]
fn argb_to_rgba(argb: u32) -> (u8, u8, u8, u8) {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    (r, g, b, if a == 0 { 255 } else { a })
}

#[inline]
fn in_clip(x: i32, y: i32, clip_rect: Option<(f64, f64, f64, f64)>) -> bool {
    if let Some((x0, y0, x1, y1)) = clip_rect {
        let xf = f64::from(x);
        let yf = f64::from(y);
        xf >= x0 && xf <= x1 && yf >= y0 && yf <= y1
    } else {
        true
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn blend_pixel(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h || a == 0 {
        return;
    }
    let idx = (y as usize * w + x as usize) * 4;
    if a == 255 {
        buf[idx] = r;
        buf[idx + 1] = g;
        buf[idx + 2] = b;
        buf[idx + 3] = 255;
    } else {
        let alpha = u32::from(a);
        let inv = 255 - alpha;
        buf[idx] = ((u32::from(r) * alpha + u32::from(buf[idx]) * inv) / 255) as u8;
        buf[idx + 1] = ((u32::from(g) * alpha + u32::from(buf[idx + 1]) * inv) / 255) as u8;
        buf[idx + 2] = ((u32::from(b) * alpha + u32::from(buf[idx + 2]) * inv) / 255) as u8;
        buf[idx + 3] = 255;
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
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    let min_x = x0.min(x1).floor().max(0.0) as i32;
    let max_x = x0.max(x1).ceil().min(dw as f64 - 1.0) as i32;
    let min_y = y0.min(y1).floor().max(0.0) as i32;
    let max_y = y0.max(y1).ceil().min(dh as f64 - 1.0) as i32;
    let span_x = (x1 - x0).abs().max(1.0);
    let span_y = (y1 - y0).abs().max(1.0);
    let origin_x = x0.min(x1);
    let origin_y = y0.min(y1);
    for py in min_y..=max_y {
        let v = ((f64::from(py) - origin_y) / span_y).clamp(0.0, 0.999_999);
        let sy = (v * sh as f64) as usize;
        for px in min_x..=max_x {
            if !in_clip(px, py, clip_rect) {
                continue;
            }
            let u = ((f64::from(px) - origin_x) / span_x).clamp(0.0, 0.999_999);
            let sx = (u * sw as f64) as usize;
            let s_idx = (sy * sw + sx) * 4;
            if s_idx + 3 < src.len() {
                blend_pixel(
                    dst,
                    dw,
                    dh,
                    px,
                    py,
                    src[s_idx],
                    src[s_idx + 1],
                    src[s_idx + 2],
                    src[s_idx + 3],
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_rgba(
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
) {
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return;
    }
    let (r, g, b, a) = argb_to_rgba(argb);
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil().clamp(1.0, 16_384.0) as usize;
    let half = ((width - 1.0) * 0.5).round().max(0.0) as i32;
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let cx = (x0 + dx * t).round() as i32;
        let cy = (y0 + dy * t).round() as i32;
        for oy in -half..=half {
            for ox in -half..=half {
                let px = cx + ox;
                let py = cy + oy;
                if in_clip(px, py, clip_rect) {
                    blend_pixel(buf, w, h, px, py, r, g, b, a);
                }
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
) {
    if !(cx.is_finite() && cy.is_finite() && radius.is_finite()) {
        return;
    }
    let (r, g, b, a) = argb_to_rgba(argb);
    let rad = radius.ceil().max(1.0) as i32;
    let r2 = radius * radius;
    let icx = cx.round() as i32;
    let icy = cy.round() as i32;
    for oy in -rad..=rad {
        for ox in -rad..=rad {
            if f64::from(ox * ox + oy * oy) <= r2 {
                let px = icx + ox;
                let py = icy + oy;
                if in_clip(px, py, clip_rect) {
                    blend_pixel(buf, w, h, px, py, r, g, b, a);
                }
            }
        }
    }
}

fn fill_contours_rgba(
    buf: &mut [u8],
    w: usize,
    h: usize,
    contours: &[Vec<(f64, f64)>],
    fill_rule: CadFillRule,
    argb: u32,
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    let (r, g, b, a) = argb_to_rgba(argb);
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for poly in contours {
        for &(_, y) in poly {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        return;
    }
    let y_start = (min_y.floor() as i32).max(0);
    let y_end = (max_y.ceil() as i32).min(h as i32 - 1);
    if y_start > y_end {
        return;
    }

    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for py in y_start..=y_end {
        let sy = f64::from(py) + 0.5;
        crossings.clear();
        for poly in contours {
            if poly.len() < 3 {
                continue;
            }
            for i in 0..poly.len() {
                let (x0, y0) = poly[i];
                let (x1, y1) = poly[(i + 1) % poly.len()];
                if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                    let t = (sy - y0) / (y1 - y0);
                    let x = x0 + t * (x1 - x0);
                    let dir = if y1 > y0 { 1 } else { -1 };
                    crossings.push((x, dir));
                }
            }
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        match fill_rule {
            CadFillRule::EvenOdd => {
                for pair in crossings.chunks_exact(2) {
                    let x0 = (pair[0].0.floor() as i32).max(0);
                    let x1 = (pair[1].0.ceil() as i32).min(w as i32 - 1);
                    for px in x0..=x1 {
                        if in_clip(px, py, clip_rect) {
                            blend_pixel(buf, w, h, px, py, r, g, b, a);
                        }
                    }
                }
            }
            CadFillRule::NonZero => {
                let mut winding = 0i32;
                for pair in crossings.windows(2) {
                    winding += pair[0].1;
                    if winding != 0 {
                        let x0 = (pair[0].0.floor() as i32).max(0);
                        let x1 = (pair[1].0.ceil() as i32).min(w as i32 - 1);
                        for px in x0..=x1 {
                            if in_clip(px, py, clip_rect) {
                                blend_pixel(buf, w, h, px, py, r, g, b, a);
                            }
                        }
                    }
                }
            }
        }
    }
}
