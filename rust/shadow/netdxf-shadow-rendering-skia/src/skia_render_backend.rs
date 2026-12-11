use crate::skia_text_layout_engine::SkiaTextLayoutEngine;
use netdxf_shadow::Vec3;
use netdxf_shadow_geometry::{CadFillRule, CadGradient};
use netdxf_shadow_rendering::{
    GradientPlan, IRasterRenderBackend, IRenderBackend, RenderContour, RenderFrame, RenderImage,
    RenderItem, RenderScene, Viewport,
};
use std::collections::{HashMap, HashSet};

/// Trait for resolving external raster image file paths into RGBA pixel buffers.
pub trait ISkiaImageResolver: Send + Sync {
    fn resolve_rgba(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)>;

    fn resolve(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.resolve_rgba(file_name)
    }
}

/// Versioned image resolver allowing texture-cache invalidation.
pub trait IVersionedSkiaImageResolver: ISkiaImageResolver {
    fn version(&self) -> u64;

    fn revision(&self) -> u64 {
        self.version()
    }
}

/// Skia CAD rendering backend with optional native `skia-safe` acceleration and
/// deterministic zero-dependency RGBA8 + SVG rendering.
#[derive(Default)]
pub struct SkiaRenderBackend {
    pub text_engine: SkiaTextLayoutEngine,
    image_resolver: Option<Box<dyn ISkiaImageResolver>>,
}

impl SkiaRenderBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_image_resolver(mut self, resolver: Box<dyn ISkiaImageResolver>) -> Self {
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

    pub fn render_svg(&self, scene: &RenderScene, frame: &RenderFrame) -> String {
        netdxf_shadow_rendering::SvgRenderBackend.render_svg_string(scene, frame)
    }

    pub fn dispose(&mut self) {
        self.image_resolver = None;
        self.text_engine.clear_cache();
    }

    fn rasterize_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        #[cfg(feature = "skia-native")]
        {
            if let Some(bytes) = self.rasterize_with_skia_native(scene, frame) {
                return bytes;
            }
        }
        self.rasterize_software_rgba8(scene, frame)
    }

    #[cfg(feature = "skia-native")]
    fn rasterize_with_skia_native(
        &self,
        scene: &RenderScene,
        frame: &RenderFrame,
    ) -> Option<Vec<u8>> {
        use skia_safe::shader::GradientShaderColors;
        use skia_safe::{
            surfaces, AlphaType, Color, ColorType, Data, Font, ImageInfo, Matrix as SkMatrix,
            Paint, PaintStyle, PathBuilder, PathFillType, Rect, Shader, TileMode,
        };
        let w = (frame.viewport.width.max(1.0) as i32).min(4096);
        let h = (frame.viewport.height.max(1.0) as i32).min(4096);
        let wf = w as f64;
        let hf = h as f64;
        let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
        let row_bytes = (w as usize) * 4;
        let mut pixels = vec![0u8; row_bytes * (h as usize)];
        {
            let mut surface = surfaces::wrap_pixels(&info, &mut pixels, row_bytes, None)?;
            let canvas = surface.canvas();
            canvas.clear(Color::new(frame.background_argb));

        let sel_set: HashSet<&str> = if frame.selection.is_empty() {
            HashSet::new()
        } else {
            frame.selection.iter().map(String::as_str).collect()
        };

        // Hoist reusable Paint & Font instances outside item loops
        let mut fill_paint = Paint::default();
        fill_paint.set_anti_alias(true);
        fill_paint.set_style(PaintStyle::Fill);

        let mut stroke_paint = Paint::default();
        stroke_paint.set_anti_alias(true);

        let mut dot_paint = Paint::default();
        dot_paint.set_anti_alias(true);
        dot_paint.set_style(PaintStyle::Fill);

        let mut text_paint = Paint::default();
        text_paint.set_anti_alias(true);

        let mut rule_paint = Paint::default();
        rule_paint.set_anti_alias(true);
        rule_paint.set_style(PaintStyle::Stroke);

        let img_paint = Paint::default();
        let mut font = Font::default();
        let mut resolved_sk_images: HashMap<&str, Option<skia_safe::Image>> = HashMap::new();

        for item in &scene.items {
            // Frustum cull offscreen items
            if !item_in_viewport(item, frame.viewport, wf, hf) {
                continue;
            }

            let is_selected = !sel_set.is_empty()
                && (sel_set.contains(item.key.as_str()) || sel_set.contains(item.entity.as_str()));
            let base_argb = if is_selected && frame.selection_color != 0 {
                frame.selection_color
            } else {
                item.paint.argb
            };

            // Apply full clip chain (polygonal or rectangular)
            let mut clipped_depth = 0usize;
            let clip_slice = if !item.clips.is_empty() {
                item.clips.as_slice()
            } else if let Some(ref c) = item.clip {
                std::slice::from_ref(c)
            } else {
                &[]
            };
            for clip in clip_slice {
                if clip.polygon.len() >= 3 {
                    let mut cb = PathBuilder::new();
                    for (i, &p) in clip.polygon.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            cb.move_to((s.x as f32, s.y as f32));
                        } else {
                            cb.line_to((s.x as f32, s.y as f32));
                        }
                    }
                    cb.close();
                    canvas.save();
                    let clip_op = if clip.inverted {
                        skia_safe::ClipOp::Difference
                    } else {
                        skia_safe::ClipOp::Intersect
                    };
                    canvas.clip_path(&cb.detach(), Some(clip_op), true);
                    clipped_depth += 1;
                } else if !clip.bounds.is_empty() {
                    let c0 = frame
                        .viewport
                        .world_to_screen(Vec3::xy(clip.bounds.min_x, clip.bounds.min_y));
                    let c1 = frame
                        .viewport
                        .world_to_screen(Vec3::xy(clip.bounds.max_x, clip.bounds.max_y));
                    let r = Rect::from_ltrb(
                        c0.x.min(c1.x) as f32,
                        c0.y.min(c1.y) as f32,
                        c0.x.max(c1.x) as f32,
                        c0.y.max(c1.y) as f32,
                    );
                    canvas.save();
                    canvas.clip_rect(r, None, true);
                    clipped_depth += 1;
                }
            }

            // Raster image blit (memoized per frame)
            if let Some(ref image_file) = item.image {
                let sk_img_opt = resolved_sk_images
                    .entry(image_file.as_str())
                    .or_insert_with(|| {
                        let (iw, ih, rgba) = self.resolve_image(image_file)?;
                        let img_info = ImageInfo::new(
                            (iw as i32, ih as i32),
                            ColorType::RGBA8888,
                            AlphaType::Unpremul,
                            None,
                        );
                        let data = Data::new_copy(&rgba);
                        skia_safe::images::raster_from_data(&img_info, data, (iw as usize) * 4)
                    });
                if let Some(ref sk_img) = *sk_img_opt {
                    let p0 = frame
                        .viewport
                        .world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.max_y));
                    let p1 = frame
                        .viewport
                        .world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.min_y));
                    let dst = Rect::from_ltrb(
                        p0.x.min(p1.x) as f32,
                        p0.y.min(p1.y) as f32,
                        p0.x.max(p1.x) as f32,
                        p0.y.max(p1.y) as f32,
                    );
                    canvas.draw_image_rect(sk_img, None, dst, &img_paint);
                }
            }

            // Filled regions (with native Skia linear/radial gradient support!)
            for region in &item.regions {
                if region.contours.is_empty() {
                    continue;
                }
                if let Some(ref grad) = region.gradient {
                    let alpha = ((base_argb >> 24) & 0xFF) as u8;
                    let plan = GradientPlan::from_cad_gradient(
                        grad,
                        if alpha == 0 { 255 } else { alpha },
                    );
                    let colors: Vec<Color> = plan.colors.iter().map(|&c| Color::new(c)).collect();
                    let pos: Vec<f32> = plan.positions.iter().map(|&p| p as f32).collect();
                    let s0 = frame.viewport.world_to_screen(grad.frame.point(plan.start));
                    let s1 = frame.viewport.world_to_screen(grad.frame.point(plan.end));
                    let shader = if plan.radial {
                        let rad = (grad.frame.direction(Vec3::xy(plan.radius, 0.0)).length()
                            * frame.viewport.zoom)
                            .max(1e-3) as f32;
                        Shader::radial_gradient(
                            (s0.x as f32, s0.y as f32),
                            rad,
                            GradientShaderColors::Colors(&colors),
                            Some(pos.as_slice()),
                            TileMode::Clamp,
                            None,
                            None::<&SkMatrix>,
                        )
                    } else {
                        Shader::linear_gradient(
                            ((s0.x as f32, s0.y as f32), (s1.x as f32, s1.y as f32)),
                            GradientShaderColors::Colors(&colors),
                            Some(pos.as_slice()),
                            TileMode::Clamp,
                            None,
                            None::<&SkMatrix>,
                        )
                    };
                    fill_paint.set_shader(shader);
                } else {
                    fill_paint.set_shader(None);
                    fill_paint.set_color(Color::new(resolve_argb_alpha(region.argb, base_argb)));
                }
                let mut builder = PathBuilder::new_with_fill_type(match region.fill_rule {
                    CadFillRule::EvenOdd => PathFillType::EvenOdd,
                    CadFillRule::NonZero => PathFillType::Winding,
                });
                for c in &region.contours {
                    add_skia_contour(&mut builder, c, frame);
                }
                let path = builder.detach();
                canvas.draw_path(&path, &fill_paint);
            }
            fill_paint.set_shader(None);

            // Strokes & contours batched into ONE PathBuilder per item (zero unnecessary cloning!)
            stroke_paint.set_color(Color::new(base_argb));
            stroke_paint.set_style(if item.filled {
                PaintStyle::StrokeAndFill
            } else {
                PaintStyle::Stroke
            });
            let sw = if is_selected {
                2.4_f32
            } else {
                (item.paint.lineweight * 96.0 / 25.4).max(1.0) as f32
            };
            stroke_paint.set_stroke_width(sw);
            dot_paint.set_color(Color::new(base_argb));

            let use_pattern = if let Some(ref pat) = item.paint.pattern {
                if !pat.dashes.is_empty() && !item.filled {
                    let period_px: f64 =
                        pat.dashes.iter().map(|d| d.abs() * frame.viewport.zoom).sum();
                    period_px >= 2.5
                } else {
                    false
                }
            } else {
                false
            };

            let mut item_builder = PathBuilder::new();
            let mut has_path = false;
            if use_pattern {
                if let Some(ref pat) = item.paint.pattern {
                    for c in item.contours.iter().chain(item.strokes.iter()) {
                        for styled in pat.apply(c) {
                            if styled.points.len() == 1
                                || (styled.points.len() == 2
                                    && Vec3::distance(styled.points[0], styled.points[1]) <= 1e-9)
                            {
                                let s = frame.viewport.world_to_screen(styled.points[0]);
                                canvas.draw_circle((s.x as f32, s.y as f32), 1.2, &dot_paint);
                            } else if styled.points.len() >= 2 {
                                add_skia_contour(&mut item_builder, &styled, frame);
                                has_path = true;
                            }
                        }
                    }
                }
            } else {
                for c in item.contours.iter().chain(item.strokes.iter()) {
                    if c.points.is_empty() {
                        continue;
                    }
                    if c.points.len() == 1
                        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
                    {
                        let s = frame.viewport.world_to_screen(c.points[0]);
                        canvas.draw_circle((s.x as f32, s.y as f32), 1.2, &dot_paint);
                        continue;
                    }
                    add_skia_contour(&mut item_builder, c, frame);
                    has_path = true;
                }
            }
            if has_path {
                canvas.draw_path(&item_builder.detach(), &stroke_paint);
            }

            // Stroke groups batched into 1 PathBuilder per group
            stroke_paint.set_style(PaintStyle::Stroke);
            for group in &item.stroke_groups {
                if group.contours.is_empty() {
                    continue;
                }
                let g_argb = if is_selected && frame.selection_color != 0 {
                    frame.selection_color
                } else {
                    resolve_argb_alpha(group.argb, item.paint.argb)
                };
                stroke_paint.set_color(Color::new(g_argb));
                let mut gb = PathBuilder::new();
                let mut g_any = false;
                for c in &group.contours {
                    if c.points.len() >= 2 {
                        add_skia_contour(&mut gb, c, frame);
                        g_any = true;
                    }
                }
                if g_any {
                    canvas.draw_path(&gb.detach(), &stroke_paint);
                }
            }

            // Text runs & rules (reusing text_paint, rule_paint, font)
            if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
                let y_scale = ct.y_axis.length().max(1e-6);
                let angle_deg = (-ct.x_axis.y).atan2(ct.x_axis.x).to_degrees() as f32;
                for run in &layout.runs {
                    if run.text.is_empty() {
                        continue;
                    }
                    let font_px = (run.style.height * y_scale * frame.viewport.zoom) as f32;
                    if font_px < 1.2 {
                        continue;
                    }
                    let r_argb = if is_selected && frame.selection_color != 0 {
                        frame.selection_color
                    } else {
                        resolve_argb_alpha(run.style.argb, item.paint.argb)
                    };
                    text_paint.set_color(Color::new(r_argb));
                    font.set_size(font_px.clamp(1.5, 256.0));
                    let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
                    let s = frame.viewport.world_to_screen(world_base);
                    if angle_deg.abs() > 0.05 {
                        canvas.save();
                        canvas.rotate(angle_deg, Some((s.x as f32, s.y as f32).into()));
                        canvas.draw_str(&run.text, (s.x as f32, s.y as f32), &font, &text_paint);
                        canvas.restore();
                    } else {
                        canvas.draw_str(&run.text, (s.x as f32, s.y as f32), &font, &text_paint);
                    }
                }
                for rule in &layout.rules {
                    let wa = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
                    let wb = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
                    let sa = frame.viewport.world_to_screen(wa);
                    let sb = frame.viewport.world_to_screen(wb);
                    let r_argb = if is_selected && frame.selection_color != 0 {
                        frame.selection_color
                    } else {
                        resolve_argb_alpha(rule.color, item.paint.argb)
                    };
                    rule_paint.set_color(Color::new(r_argb));
                    rule_paint.set_stroke_width(
                        (rule.thickness * y_scale * frame.viewport.zoom).clamp(0.7, 6.0) as f32,
                    );
                    canvas.draw_line(
                        (sa.x as f32, sa.y as f32),
                        (sb.x as f32, sb.y as f32),
                        &rule_paint,
                    );
                }
            } else if let Some(ref text) = item.text {
                text_paint.set_color(Color::new(base_argb));
                font.set_size(12.0);
                let origin = item.source_to_world.point(Vec3::ZERO);
                let s = frame.viewport.world_to_screen(origin);
                canvas.draw_str(text, (s.x as f32, s.y as f32), &font, &text_paint);
            }

            for _ in 0..clipped_depth {
                canvas.restore();
            }
        }
        }
        Some(pixels)
    }

    fn rasterize_software_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        let w = (frame.viewport.width.max(1.0) as usize).min(4096);
        let h = (frame.viewport.height.max(1.0) as usize).min(4096);
        let wf = w as f64;
        let hf = h as f64;
        let bg = unpack_argb_to_rgba(frame.background_argb);
        let mut pixels = vec![0u8; w * h * 4];
        for chunk in pixels.chunks_exact_mut(4) {
            chunk.copy_from_slice(&bg);
        }

        let sel_set: HashSet<&str> = if frame.selection.is_empty() {
            HashSet::new()
        } else {
            frame.selection.iter().map(String::as_str).collect()
        };
        type CachedRgbaImage = (u32, u32, Vec<u8>);
        let mut resolved_images: HashMap<&str, Option<CachedRgbaImage>> = HashMap::new();

        for item in &scene.items {
            if !item_in_viewport(item, frame.viewport, wf, hf) {
                continue;
            }
            let clip_rect = item_clip_screen_rect(item, frame.viewport);
            let is_selected = !sel_set.is_empty()
                && (sel_set.contains(item.key.as_str()) || sel_set.contains(item.entity.as_str()));
            let base_argb = if is_selected && frame.selection_color != 0 {
                frame.selection_color
            } else {
                item.paint.argb
            };

            // Blit resolved raster image into bounds if present
            if let Some(ref image_file) = item.image {
                let entry = resolved_images
                    .entry(image_file.as_str())
                    .or_insert_with(|| self.resolve_image(image_file));
                if let Some((iw, ih, ref rgba)) = *entry {
                    blit_image_rgba(&mut pixels, w, h, iw, ih, rgba, item, frame, clip_rect);
                }
            }

            // Fill closed regions using AET scanline (respecting fill_rule & gradient!)
            for region in &item.regions {
                if region.contours.is_empty() {
                    continue;
                }
                if let Some(ref grad) = region.gradient {
                    fill_contours_gradient_rgba(
                        &mut pixels,
                        w,
                        h,
                        &region.contours,
                        region.fill_rule,
                        grad,
                        ((base_argb >> 24) & 0xFF) as u8,
                        frame,
                        clip_rect,
                    );
                } else {
                    let fill_rgba = unpack_argb_to_rgba(resolve_argb_alpha(region.argb, base_argb));
                    fill_contours_aet_rgba(
                        &mut pixels,
                        w,
                        h,
                        &region.contours,
                        region.fill_rule,
                        frame,
                        fill_rgba,
                        clip_rect,
                    );
                }
            }

            let stroke_rgba = unpack_argb_to_rgba(base_argb);
            let radius = ((item.paint.lineweight * 0.5).floor() as i32).clamp(0, 4);

            if item.filled && !item.contours.is_empty() {
                fill_contours_aet_rgba(
                    &mut pixels,
                    w,
                    h,
                    &item.contours,
                    CadFillRule::EvenOdd,
                    frame,
                    stroke_rgba,
                    clip_rect,
                );
            }

            let has_pattern = item
                .paint
                .pattern
                .as_ref()
                .is_some_and(|p| {
                    !p.dashes.is_empty()
                        && p.dashes.iter().map(|d| d.abs() * frame.viewport.zoom).sum::<f64>()
                            >= 2.5
                });
            for c in item.contours.iter().chain(item.strokes.iter()) {
                if has_pattern {
                    if let Some(ref pat) = item.paint.pattern {
                        for sc in pat.apply(c) {
                            stroke_contour_rgba(
                                &mut pixels,
                                w,
                                h,
                                &sc,
                                frame,
                                stroke_rgba,
                                radius,
                                clip_rect,
                            );
                        }
                    }
                } else {
                    stroke_contour_rgba(
                        &mut pixels,
                        w,
                        h,
                        c,
                        frame,
                        stroke_rgba,
                        radius,
                        clip_rect,
                    );
                }
            }

            for group in &item.stroke_groups {
                let g_argb = if is_selected && frame.selection_color != 0 {
                    frame.selection_color
                } else {
                    resolve_argb_alpha(group.argb, item.paint.argb)
                };
                let g_rgba = unpack_argb_to_rgba(g_argb);
                for c in &group.contours {
                    stroke_contour_rgba(&mut pixels, w, h, c, frame, g_rgba, radius, clip_rect);
                }
            }
        }
        pixels
    }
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

fn item_clip_screen_rect(item: &RenderItem, vp: Viewport) -> Option<(f64, f64, f64, f64)> {
    let mut acc: Option<(f64, f64, f64, f64)> = None;
    let slice = if !item.clips.is_empty() {
        item.clips.as_slice()
    } else if let Some(ref c) = item.clip {
        std::slice::from_ref(c)
    } else {
        &[]
    };
    for clip in slice {
        if clip.bounds.is_empty() {
            continue;
        }
        let c0 = vp.world_to_screen(Vec3::xy(clip.bounds.min_x, clip.bounds.min_y));
        let c1 = vp.world_to_screen(Vec3::xy(clip.bounds.max_x, clip.bounds.max_y));
        let r = (c0.x.min(c1.x), c0.y.min(c1.y), c0.x.max(c1.x), c0.y.max(c1.y));
        acc = Some(match acc {
            Some((ax0, ay0, ax1, ay1)) => (ax0.max(r.0), ay0.max(r.1), ax1.min(r.2), ay1.min(r.3)),
            None => r,
        });
    }
    acc
}

#[inline]
fn resolve_argb_alpha(local: Option<u32>, inherited: u32) -> u32 {
    let Some(c) = local else {
        return inherited;
    };
    let la = (c >> 24) & 0xFF;
    let ia = (inherited >> 24) & 0xFF;
    let la_eff = if la == 0 { 255 } else { la };
    let ia_eff = if ia == 0 { 255 } else { ia };
    let a = ((la_eff * ia_eff + 127) / 255).min(255);
    (c & 0x00FF_FFFF) | (a << 24)
}

#[cfg(feature = "skia-native")]
fn add_skia_contour(path: &mut skia_safe::PathBuilder, c: &RenderContour, frame: &RenderFrame) {
    if c.points.len() < 2 {
        return;
    }
    let s0 = frame.viewport.world_to_screen(c.points[0]);
    path.move_to((s0.x as f32, s0.y as f32));
    for &p in &c.points[1..] {
        let s = frame.viewport.world_to_screen(p);
        path.line_to((s.x as f32, s.y as f32));
    }
    if c.closed {
        path.close();
    }
}

#[inline]
fn unpack_argb_to_rgba(argb: u32) -> [u8; 4] {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    [r, g, b, if a == 0 { 255 } else { a }]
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
    for (p, q) in [
        (-dx, x0 - min_x),
        (dx, max_x - x0),
        (-dy, y0 - min_y),
        (dy, max_y - y0),
    ] {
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
fn stroke_contour_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    c: &RenderContour,
    frame: &RenderFrame,
    rgba: [u8; 4],
    radius: i32,
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    for seg in c.points.windows(2) {
        let s0 = frame.viewport.world_to_screen(seg[0]);
        let s1 = frame.viewport.world_to_screen(seg[1]);
        draw_line_clipped_rgba(pixels, w, h, s0.x, s0.y, s1.x, s1.y, rgba, radius, clip_rect);
    }
    if c.closed && c.points.len() >= 3 {
        let s0 = frame.viewport.world_to_screen(*c.points.last().unwrap());
        let s1 = frame.viewport.world_to_screen(c.points[0]);
        draw_line_clipped_rgba(pixels, w, h, s0.x, s0.y, s1.x, s1.y, rgba, radius, clip_rect);
    }
}

struct AetEdge {
    y_start: i32,
    y_end: i32,
    x: f64,
    inv_slope: f64,
    dir: i32,
}

fn build_aet_edges(
    contours: &[RenderContour],
    frame: &RenderFrame,
    cy0: i32,
    cy1: i32,
) -> Vec<AetEdge> {
    let mut edges = Vec::new();
    let mut screen = Vec::new();
    for c in contours {
        if c.points.len() < 3 {
            continue;
        }
        screen.clear();
        screen.reserve(c.points.len());
        for &p in &c.points {
            let s = frame.viewport.world_to_screen(p);
            if s.x.is_finite() && s.y.is_finite() {
                screen.push((s.x, s.y));
            }
        }
        let n = screen.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (x0, y0) = screen[i];
            let (x1, y1) = screen[(i + 1) % n];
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

#[allow(clippy::too_many_arguments)]
fn fill_contours_aet_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    contours: &[RenderContour],
    fill_rule: CadFillRule,
    frame: &RenderFrame,
    rgba: [u8; 4],
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    if rgba[3] == 0 {
        return;
    }
    let edges = build_aet_edges(contours, frame, cy0, cy1);
    if edges.is_empty() {
        return;
    }
    let y_first = edges[0].y_start;
    let y_last = edges.iter().map(|e| e.y_end).max().unwrap_or(y_first);
    let mut active: Vec<(f64, f64, i32, i32)> = Vec::new();
    let mut next_edge = 0usize;

    let opaque = rgba[3] == 255;
    let a = u32::from(rgba[3]);
    let inv = 255 - a;
    let ra = u32::from(rgba[0]) * a;
    let ga = u32::from(rgba[1]) * a;
    let ba = u32::from(rgba[2]) * a;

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
        active.sort_by(|x, y| x.0.total_cmp(&y.0));
        let row = py as usize * w;

        let mut paint_span = |x0: i32, x1: i32| {
            let start = (row + x0 as usize) * 4;
            let end = (row + x1 as usize + 1) * 4;
            if opaque {
                for chunk in pixels[start..end].chunks_exact_mut(4) {
                    chunk.copy_from_slice(&rgba);
                }
            } else {
                for chunk in pixels[start..end].chunks_exact_mut(4) {
                    chunk[0] = div255(ra + u32::from(chunk[0]) * inv);
                    chunk[1] = div255(ga + u32::from(chunk[1]) * inv);
                    chunk[2] = div255(ba + u32::from(chunk[2]) * inv);
                    chunk[3] = 255;
                }
            }
        };

        match fill_rule {
            CadFillRule::EvenOdd => {
                for pair in active.chunks_exact(2) {
                    let x0 = (pair[0].0.floor() as i32).max(cx0);
                    let x1 = (pair[1].0.ceil() as i32).min(cx1);
                    if x0 <= x1 {
                        paint_span(x0, x1);
                    }
                }
            }
            CadFillRule::NonZero => {
                let mut winding = 0i32;
                for pair in active.windows(2) {
                    winding += pair[0].3;
                    if winding != 0 {
                        let x0 = (pair[0].0.floor() as i32).max(cx0);
                        let x1 = (pair[1].0.ceil() as i32).min(cx1);
                        if x0 <= x1 {
                            paint_span(x0, x1);
                        }
                    }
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
    pixels: &mut [u8],
    w: usize,
    h: usize,
    contours: &[RenderContour],
    fill_rule: CadFillRule,
    gradient: &CadGradient,
    alpha: u8,
    frame: &RenderFrame,
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let edges = build_aet_edges(contours, frame, cy0, cy1);
    if edges.is_empty() {
        return;
    }
    let eff_alpha = if alpha == 0 { 255 } else { alpha };
    let plan = GradientPlan::from_cad_gradient(gradient, eff_alpha);
    let inv_frame = gradient.frame.try_inverse(1e-9).unwrap_or_default();
    let mut lut = [[0u8; 4]; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = unpack_argb_to_rgba(sample_gradient_color(&plan, (i as f64) / 255.0));
    }
    let step_x_world = frame.viewport.screen_to_world(Vec3::xy(1.0, 0.0))
        - frame.viewport.screen_to_world(Vec3::ZERO);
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
        for i in 1..active.len() {
            let cur = active[i];
            let mut j = i;
            while j > 0 && active[j - 1].0 > cur.0 {
                active[j] = active[j - 1];
                j -= 1;
            }
            active[j] = cur;
        }
        let row = py as usize * w;
        let fy = f64::from(py) + 0.5;
        let mut paint_span = |x0: i32, x1: i32| {
            let w0 = frame
                .viewport
                .screen_to_world(Vec3::xy(f64::from(x0) + 0.5, fy));
            let mut local = inv_frame.point(w0);
            if !plan.radial {
                let mut t = if lin_denom <= 1e-12 {
                    0.0
                } else {
                    ((local.x - plan.start.x) * vx + (local.y - plan.start.y) * vy) / lin_denom
                };
                for px in x0..=x1 {
                    let rgba = lut[(t.clamp(0.0, 1.0) * 255.0).round() as usize];
                    let idx = (row + px as usize) * 4;
                    if rgba[3] == 255 {
                        pixels[idx..idx + 4].copy_from_slice(&rgba);
                    } else if rgba[3] > 0 {
                        let aa = u32::from(rgba[3]);
                        let inv = 255 - aa;
                        pixels[idx] = div255(u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * inv);
                        pixels[idx + 1] =
                            div255(u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * inv);
                        pixels[idx + 2] =
                            div255(u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * inv);
                        pixels[idx + 3] = 255;
                    }
                    t += dt_dx_lin;
                }
            } else {
                for px in x0..=x1 {
                    let dx = local.x - plan.start.x;
                    let dy = local.y - plan.start.y;
                    let t = (dx.hypot(dy) * inv_rad).clamp(0.0, 1.0);
                    let rgba = lut[(t * 255.0).round() as usize];
                    let idx = (row + px as usize) * 4;
                    if rgba[3] == 255 {
                        pixels[idx..idx + 4].copy_from_slice(&rgba);
                    } else if rgba[3] > 0 {
                        let aa = u32::from(rgba[3]);
                        let inv = 255 - aa;
                        pixels[idx] = div255(u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * inv);
                        pixels[idx + 1] =
                            div255(u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * inv);
                        pixels[idx + 2] =
                            div255(u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * inv);
                        pixels[idx + 3] = 255;
                    }
                    local = local + dlocal_dx;
                }
            }
        };

        match fill_rule {
            CadFillRule::EvenOdd => {
                for pair in active.chunks_exact(2) {
                    let x0 = (pair[0].0.floor() as i32).max(cx0);
                    let x1 = (pair[1].0.ceil() as i32).min(cx1);
                    if x0 <= x1 {
                        paint_span(x0, x1);
                    }
                }
            }
            CadFillRule::NonZero => {
                let mut winding = 0i32;
                for pair in active.windows(2) {
                    winding += pair[0].3;
                    if winding != 0 {
                        let x0 = (pair[0].0.floor() as i32).max(cx0);
                        let x1 = (pair[1].0.ceil() as i32).min(cx1);
                        if x0 <= x1 {
                            paint_span(x0, x1);
                        }
                    }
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

#[allow(clippy::too_many_arguments)]
fn blit_image_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    iw: u32,
    ih: u32,
    src: &[u8],
    item: &RenderItem,
    frame: &RenderFrame,
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    if iw == 0 || ih == 0 || src.len() < (iw as usize) * (ih as usize) * 4 || item.bounds.is_empty()
    {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let p0 = frame
        .viewport
        .world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.max_y));
    let p1 = frame
        .viewport
        .world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.min_y));
    let ox = p0.x.min(p1.x);
    let oy = p0.y.min(p1.y);
    let span_x = (p1.x - p0.x).abs().max(1.0);
    let span_y = (p1.y - p0.y).abs().max(1.0);
    let min_x = (ox.floor() as i32).max(cx0);
    let max_x = (p0.x.max(p1.x).ceil() as i32).min(cx1);
    let min_y = (oy.floor() as i32).max(cy0);
    let max_y = (p0.y.max(p1.y).ceil() as i32).min(cy1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let inv_x = (iw as f64) / span_x;
    let inv_y = (ih as f64) / span_y;

    for y in min_y..=max_y {
        let sy = (((f64::from(y) - oy) * inv_y) as isize).clamp(0, ih as isize - 1) as usize;
        let srow = sy * (iw as usize);
        let drow = y as usize * w;
        for x in min_x..=max_x {
            let sx = (((f64::from(x) - ox) * inv_x) as isize).clamp(0, iw as isize - 1) as usize;
            let s_idx = (srow + sx) * 4;
            let d_idx = (drow + x as usize) * 4;
            if s_idx + 4 <= src.len() && d_idx + 4 <= pixels.len() {
                let sa = src[s_idx + 3];
                if sa == 255 {
                    pixels[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
                } else if sa > 0 {
                    let aa = u32::from(sa);
                    let inv = 255 - aa;
                    pixels[d_idx] = div255(u32::from(src[s_idx]) * aa + u32::from(pixels[d_idx]) * inv);
                    pixels[d_idx + 1] =
                        div255(u32::from(src[s_idx + 1]) * aa + u32::from(pixels[d_idx + 1]) * inv);
                    pixels[d_idx + 2] =
                        div255(u32::from(src[s_idx + 2]) * aa + u32::from(pixels[d_idx + 2]) * inv);
                    pixels[d_idx + 3] = 255;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_clipped_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    rgba: [u8; 4],
    radius: i32,
    clip_rect: Option<(f64, f64, f64, f64)>,
) {
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) || rgba[3] == 0 {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let pad = f64::from(radius) + 1.0;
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

    let mut ix0 = lx0.round() as i32;
    let mut iy0 = ly0.round() as i32;
    let ix1 = lx1.round() as i32;
    let iy1 = ly1.round() as i32;
    let dx = (ix1 - ix0).abs();
    let sx = if ix0 < ix1 { 1 } else { -1 };
    let dy = -(iy1 - iy0).abs();
    let sy = if iy0 < iy1 { 1 } else { -1 };
    let mut err = dx + dy;

    if rgba[3] == 255 {
        loop {
            let y_lo = (iy0 - radius).max(cy0);
            let y_hi = (iy0 + radius).min(cy1);
            let x_lo = (ix0 - radius).max(cx0);
            let x_hi = (ix0 + radius).min(cx1);
            for py in y_lo..=y_hi {
                let row = py as usize * w;
                for px in x_lo..=x_hi {
                    let idx = (row + px as usize) * 4;
                    pixels[idx..idx + 4].copy_from_slice(&rgba);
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
    } else {
        let a = u32::from(rgba[3]);
        let inv = 255 - a;
        let ra = u32::from(rgba[0]) * a;
        let ga = u32::from(rgba[1]) * a;
        let ba = u32::from(rgba[2]) * a;
        loop {
            let y_lo = (iy0 - radius).max(cy0);
            let y_hi = (iy0 + radius).min(cy1);
            let x_lo = (ix0 - radius).max(cx0);
            let x_hi = (ix0 + radius).min(cx1);
            for py in y_lo..=y_hi {
                let row = py as usize * w;
                for px in x_lo..=x_hi {
                    let idx = (row + px as usize) * 4;
                    pixels[idx] = div255(ra + u32::from(pixels[idx]) * inv);
                    pixels[idx + 1] = div255(ga + u32::from(pixels[idx + 1]) * inv);
                    pixels[idx + 2] = div255(ba + u32::from(pixels[idx + 2]) * inv);
                    pixels[idx + 3] = 255;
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

impl IRenderBackend for SkiaRenderBackend {
    fn id(&self) -> &'static str {
        "skia"
    }

    fn render(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<RenderImage, String> {
        let bytes = self.rasterize_rgba8(scene, frame);
        Ok(RenderImage {
            width: frame.viewport.width.max(1.0) as u32,
            height: frame.viewport.height.max(1.0) as u32,
            format: "image/x-rgba8".into(),
            bytes,
        })
    }
}

impl IRasterRenderBackend for SkiaRenderBackend {
    fn render_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<Vec<u8>, String> {
        Ok(self.rasterize_rgba8(scene, frame))
    }
}
