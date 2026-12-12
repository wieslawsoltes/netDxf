use crate::skia_text_layout_engine::SkiaTextLayoutEngine;
#[cfg(feature = "skia-native")]
use netdxf_shadow::Bounds2;
use netdxf_shadow::Vec3;
use netdxf_shadow_geometry::{CadFillRule, CadGradient, BACKGROUND_MASK_ARGB};
use netdxf_shadow_rendering::{
    GradientPlan, IRasterRenderBackend, IRenderBackend, RenderClip, RenderContour, RenderFrame,
    RenderImage, RenderItem, RenderScene, Viewport,
};
use std::collections::{HashMap, HashSet};
#[cfg(feature = "skia-native")]
use std::sync::Mutex;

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

#[cfg(feature = "skia-native")]
struct RetainedSkiaWorldBatch {
    argb: u32,
    screen_width: f32,
    path: skia_safe::Path,
    bounds: Bounds2,
}

#[cfg(feature = "skia-native")]
enum RetainedSkiaDrawStep {
    Batch(usize),
    Item(usize),
}

#[cfg(feature = "skia-native")]
struct RetainedSkiaWorldScene {
    key: (String, i64, String, u64, usize),
    origin: Vec3,
    steps: Vec<RetainedSkiaDrawStep>,
    batches: Vec<RetainedSkiaWorldBatch>,
    simple_count: usize,
}

/// Skia CAD rendering backend with optional native `skia-safe` acceleration and
/// deterministic zero-dependency RGBA8 + SVG rendering.
#[derive(Default)]
pub struct SkiaRenderBackend {
    pub text_engine: SkiaTextLayoutEngine,
    image_resolver: Option<Box<dyn ISkiaImageResolver>>,
    #[cfg(feature = "skia-native")]
    typeface_cache: Mutex<HashMap<(String, bool, bool), Option<skia_safe::Typeface>>>,
    #[cfg(feature = "skia-native")]
    retained_world_scene: Mutex<Option<RetainedSkiaWorldScene>>,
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
        #[cfg(feature = "skia-native")]
        {
            if let Ok(mut tf) = self.typeface_cache.lock() {
                tf.clear();
            }
            if let Ok(mut ws) = self.retained_world_scene.lock() {
                *ws = None;
            }
        }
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
    fn resolve_cached_typeface(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<skia_safe::Typeface> {
        let key = (family.to_string(), bold, italic);
        if let Ok(guard) = self.typeface_cache.lock() {
            if let Some(existing) = guard.get(&key) {
                return existing.clone();
            }
        }
        thread_local! {
            static SKIA_FONT_MGR: std::cell::RefCell<Option<skia_safe::FontMgr>> =
                const { std::cell::RefCell::new(None) };
        }
        let weight = if bold {
            skia_safe::font_style::Weight::BOLD
        } else {
            skia_safe::font_style::Weight::NORMAL
        };
        let slant = if italic {
            skia_safe::font_style::Slant::Italic
        } else {
            skia_safe::font_style::Slant::Upright
        };
        let style = skia_safe::FontStyle::new(weight, skia_safe::font_style::Width::NORMAL, slant);
        let matched = SKIA_FONT_MGR.with(|cell| {
            let mut slot = cell.borrow_mut();
            let mgr = slot.get_or_insert_with(skia_safe::FontMgr::new);
            mgr.match_family_style(family, style)
        });
        if let Ok(mut guard) = self.typeface_cache.lock() {
            if guard.len() >= 256 {
                guard.clear();
            }
            guard.insert(key, matched.clone());
        }
        matched
    }

    #[cfg(feature = "skia-native")]
    fn ensure_retained_world_scene(&self, scene: &RenderScene) -> bool {
        let b = scene.bounds;
        if scene.scene_generation == 0
            || scene.items.len() < 32
            || b.is_empty()
            || !b.min_x.is_finite()
            || !b.max_x.is_finite()
            || !b.min_y.is_finite()
            || !b.max_y.is_finite()
        {
            return false;
        }
        let bw = b.width();
        let bh = b.height();
        if !bw.is_finite() || !bh.is_finite() || bw > 1e6 || bh > 1e6 {
            return false;
        }
        let key = (
            scene.document_id.clone(),
            scene.revision,
            scene.layout.clone(),
            scene.scene_generation,
            scene.items.len(),
        );
        if let Ok(guard) = self.retained_world_scene.lock() {
            if let Some(ref existing) = *guard {
                if existing.key == key {
                    return existing.simple_count > 0;
                }
            }
        }
        let origin = b.center();
        let mut steps = Vec::new();
        let mut batches = Vec::new();
        type RetainedStrokePending = HashMap<(u32, u32), (skia_safe::PathBuilder, Bounds2, f32)>;
        let mut pending: RetainedStrokePending = HashMap::new();
        let mut simple_count = 0usize;

        let flush_pending = |pending: &mut RetainedStrokePending,
                             batches: &mut Vec<RetainedSkiaWorldBatch>,
                             steps: &mut Vec<RetainedSkiaDrawStep>| {
            if pending.is_empty() {
                return;
            }
            let mut entries: Vec<_> = pending.drain().collect();
            entries.sort_by_key(|(k, _)| *k);
            for ((argb, _), (mut builder, bounds, screen_width)) in entries {
                let path = builder.detach();
                if !path.is_empty() {
                    let b_idx = batches.len();
                    batches.push(RetainedSkiaWorldBatch {
                        argb,
                        screen_width,
                        path,
                        bounds,
                    });
                    steps.push(RetainedSkiaDrawStep::Batch(b_idx));
                }
            }
        };

        for (idx, item) in scene.items.iter().enumerate() {
            if is_retained_batchable_stroke(item) {
                let color = resolve_argb_alpha(None, item.paint.argb);
                let width = (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0) as f32;
                let w_key = (width * 10.0).round().max(10.0) as u32;
                let entry = pending.entry((color, w_key)).or_insert_with(|| {
                    (
                        skia_safe::PathBuilder::new_with_fill_type(skia_safe::PathFillType::EvenOdd),
                        Bounds2::EMPTY,
                        width,
                    )
                });
                entry.1 = if entry.1.is_empty() {
                    item.bounds
                } else {
                    entry.1.union(item.bounds)
                };
                for c in item.contours.iter().chain(item.strokes.iter()) {
                    add_skia_contour_local(&mut entry.0, c, origin);
                }
                simple_count += 1;
                continue;
            }
            flush_pending(&mut pending, &mut batches, &mut steps);
            steps.push(RetainedSkiaDrawStep::Item(idx));
        }
        flush_pending(&mut pending, &mut batches, &mut steps);

        let has_simple = simple_count > 0;
        if let Ok(mut guard) = self.retained_world_scene.lock() {
            *guard = Some(RetainedSkiaWorldScene {
                key,
                origin,
                steps,
                batches,
                simple_count,
            });
        }
        has_simple
    }

    #[cfg(feature = "skia-native")]
    #[allow(clippy::too_many_arguments, deprecated)]
    fn draw_native_item<'a>(
        &self,
        canvas: &skia_safe::Canvas,
        item: &'a RenderItem,
        frame: &RenderFrame,
        sel_set: &HashSet<&str>,
        fill_paint: &mut skia_safe::Paint,
        stroke_paint: &mut skia_safe::Paint,
        dot_paint: &mut skia_safe::Paint,
        text_paint: &mut skia_safe::Paint,
        rule_paint: &mut skia_safe::Paint,
        img_paint: &mut skia_safe::Paint,
        font: &mut skia_safe::Font,
        resolved_sk_images: &mut HashMap<&'a str, Option<skia_safe::Image>>,
    ) {
        use skia_safe::shader::GradientShaderColors;
        use skia_safe::{
            AlphaType, Color, ColorType, Data, ImageInfo, Matrix as SkMatrix, PaintStyle,
            PathBuilder, PathFillType, Rect, Shader, TileMode,
        };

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
        let sw = if is_selected {
            2.4_f32
        } else {
            (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0) as f32
        };

        let clip_slice = if !item.clips.is_empty() {
            item.clips.as_slice()
        } else if let Some(ref c) = item.clip {
            std::slice::from_ref(c)
        } else {
            &[]
        };

        // Apply full clip chain (polygonal or rectangular, honoring clip.inverted in both!)
        let mut clipped_depth = 0usize;
        for clip in clip_slice {
            if apply_skia_clip(canvas, clip, frame) {
                clipped_depth += 1;
            }
        }

        // Raster image blit (affine quad via corners with top U-axis s2-s3, item.paint.argb
        // alpha opacity, item.image_clip + clip_polygon + clip_outside, brightness/contrast/fade,
        // and fallback boundary outline when unresolved)
        let img_name = item
            .cad_image
            .as_ref()
            .filter(|ci| ci.visible && !ci.file_name.is_empty())
            .map(|ci| ci.file_name.as_str())
            .or(item.image.as_deref());
        if let Some(image_file) = img_name {
            let img_clipped = item
                .image_clip
                .as_ref()
                .is_some_and(|ic| apply_skia_clip(canvas, ic, frame));
            let img_alpha = ((resolve_argb_alpha(None, item.paint.argb) >> 24) & 0xFF) as u8;
            let sk_img_opt = resolved_sk_images.entry(image_file).or_insert_with(|| {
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
                img_paint.set_alpha(img_alpha);
                if let Some(ref ci) = item.cad_image {
                    if ci.corners.len() >= 4 {
                        let s0 = frame.viewport.world_to_screen(ci.corners[0]);
                        let s1 = frame.viewport.world_to_screen(ci.corners[1]);
                        let s2 = frame.viewport.world_to_screen(ci.corners[2]);
                        let s3 = frame.viewport.world_to_screen(ci.corners[3]);
                        let (ux, uy) = {
                            let top_x = s2.x - s3.x;
                            let top_y = s2.y - s3.y;
                            if top_x.hypot(top_y) > 1e-6 {
                                (top_x, top_y)
                            } else {
                                (s1.x - s0.x, s1.y - s0.y)
                            }
                        };
                        let iw = (sk_img.width() as f32).max(1.0);
                        let ih = (sk_img.height() as f32).max(1.0);
                        let mat = SkMatrix::from_affine(&[
                            (ux as f32) / iw,
                            (uy as f32) / iw,
                            ((s0.x - s3.x) as f32) / ih,
                            ((s0.y - s3.y) as f32) / ih,
                            s3.x as f32,
                            s3.y as f32,
                        ]);
                        if ci.brightness != 50 || ci.contrast != 50 || ci.fade != 0 {
                            let contrast =
                                (f32::from(ci.contrast.clamp(0, 100)) / 50.0).clamp(0.0, 2.0);
                            let fade = f32::from(ci.fade.clamp(0, 100)) / 100.0;
                            let bright = (f32::from(ci.brightness.clamp(0, 100)) - 50.0) / 100.0;
                            let gain = contrast * (1.0 - fade);
                            let offset = (0.5 * (1.0 - contrast) + bright) * (1.0 - fade);
                            let bg_r = (((frame.background_argb >> 16) & 0xFF) as f32) / 255.0;
                            let bg_g = (((frame.background_argb >> 8) & 0xFF) as f32) / 255.0;
                            let bg_b = ((frame.background_argb & 0xFF) as f32) / 255.0;
                            let cm = [
                                gain, 0.0, 0.0, 0.0, offset + fade * bg_r,
                                0.0, gain, 0.0, 0.0, offset + fade * bg_g,
                                0.0, 0.0, gain, 0.0, offset + fade * bg_b,
                                0.0, 0.0, 0.0, 1.0, 0.0,
                            ];
                            img_paint
                                .set_color_filter(skia_safe::color_filters::matrix_row_major(&cm));
                        } else {
                            img_paint.set_color_filter(None);
                        }
                        canvas.save();
                        if ci.clip_polygon.len() >= 3 {
                            let mut icb = PathBuilder::new();
                            for (i, &p) in ci.clip_polygon.iter().enumerate() {
                                let sp = frame.viewport.world_to_screen(p);
                                if i == 0 {
                                    icb.move_to((sp.x as f32, sp.y as f32));
                                } else {
                                    icb.line_to((sp.x as f32, sp.y as f32));
                                }
                            }
                            icb.close();
                            let op = if ci.clip_outside {
                                skia_safe::ClipOp::Difference
                            } else {
                                skia_safe::ClipOp::Intersect
                            };
                            canvas.clip_path(&icb.detach(), Some(op), true);
                        }
                        canvas.concat(&mat);
                        canvas.draw_image(sk_img, (0.0, 0.0), Some(img_paint));
                        canvas.restore();
                        img_paint.set_color_filter(None);
                    }
                } else if !item.bounds.is_empty() {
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
                    canvas.draw_image_rect(sk_img, None, dst, img_paint);
                }
                img_paint.set_alpha(255);
            } else {
                // Draw unresolved raster image fallback boundary outline matching ProGPU & Studio.
                stroke_paint.set_style(PaintStyle::Stroke);
                stroke_paint.set_color(Color::new(base_argb));
                stroke_paint.set_stroke_width(sw);
                let mut ob = PathBuilder::new();
                let mut has_outline = false;
                if let Some(ref ci) = item.cad_image {
                    if ci.corners.len() >= 4 {
                        let outline_pts = if !ci.clip_outside && ci.clip_polygon.len() >= 3 {
                            ci.clip_polygon.as_slice()
                        } else {
                            &ci.corners[..4]
                        };
                        for (i, &p) in outline_pts.iter().enumerate() {
                            let sp = frame.viewport.world_to_screen(p);
                            if i == 0 {
                                ob.move_to((sp.x as f32, sp.y as f32));
                            } else {
                                ob.line_to((sp.x as f32, sp.y as f32));
                            }
                        }
                        ob.close();
                        has_outline = true;
                    }
                } else if !item.bounds.is_empty() {
                    let b = item.bounds;
                    let corners = [
                        Vec3::xy(b.min_x, b.min_y),
                        Vec3::xy(b.max_x, b.min_y),
                        Vec3::xy(b.max_x, b.max_y),
                        Vec3::xy(b.min_x, b.max_y),
                    ];
                    for (i, &p) in corners.iter().enumerate() {
                        let sp = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            ob.move_to((sp.x as f32, sp.y as f32));
                        } else {
                            ob.line_to((sp.x as f32, sp.y as f32));
                        }
                    }
                    ob.close();
                    has_outline = true;
                }
                if has_outline {
                    canvas.draw_path(&ob.detach(), stroke_paint);
                }
            }
            if img_clipped {
                canvas.restore();
            }
        }

        // Non-mask filled regions (full 2x2 SkMatrix for linear & radial gradients!)
        let mut has_bg_masks = false;
        for region in &item.regions {
            if region.contours.is_empty() {
                continue;
            }
            if region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB) {
                has_bg_masks = true;
                continue;
            }
            if let Some(ref grad) = region.gradient {
                let grad_argb = resolve_argb_alpha(region.argb, base_argb);
                let alpha = ((grad_argb >> 24) & 0xFF) as u8;
                let plan = GradientPlan::from_cad_gradient(grad, alpha);
                let colors: Vec<Color> = plan.colors.iter().map(|&c| Color::new(c)).collect();
                let pos: Vec<f32> = plan.positions.iter().map(|&p| p as f32).collect();
                let origin = frame.viewport.world_to_screen(grad.frame.translation);
                let scale = frame.viewport.zoom;
                let grad_mat = SkMatrix::from_affine(&[
                    (grad.frame.x.x * scale) as f32,
                    (-grad.frame.x.y * scale) as f32,
                    (grad.frame.y.x * scale) as f32,
                    (-grad.frame.y.y * scale) as f32,
                    origin.x as f32,
                    origin.y as f32,
                ]);
                let shader = if plan.radial {
                    Shader::radial_gradient(
                        (plan.start.x as f32, plan.start.y as f32),
                        plan.radius.max(1e-6) as f32,
                        GradientShaderColors::Colors(&colors),
                        Some(pos.as_slice()),
                        TileMode::Clamp,
                        None,
                        Some(&grad_mat),
                    )
                } else {
                    Shader::linear_gradient(
                        (
                            (plan.start.x as f32, plan.start.y as f32),
                            (plan.end.x as f32, plan.end.y as f32),
                        ),
                        GradientShaderColors::Colors(&colors),
                        Some(pos.as_slice()),
                        TileMode::Clamp,
                        None,
                        Some(&grad_mat),
                    )
                };
                fill_paint.set_shader(shader);
                fill_paint.set_color(Color::WHITE);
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
            canvas.draw_path(&path, fill_paint);
        }
        fill_paint.set_shader(None);

        // Strokes & contours (EvenOdd fill type when `item.filled == true`)
        stroke_paint.set_color(Color::new(base_argb));
        stroke_paint.set_style(if item.filled {
            PaintStyle::StrokeAndFill
        } else {
            PaintStyle::Stroke
        });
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

        let dot_r = (sw * 0.75).max(1.0);
        let mut item_builder = PathBuilder::new_with_fill_type(PathFillType::EvenOdd);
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
                            canvas.draw_circle((s.x as f32, s.y as f32), dot_r, dot_paint);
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
                    canvas.draw_circle((s.x as f32, s.y as f32), dot_r, dot_paint);
                    continue;
                }
                add_skia_contour(&mut item_builder, c, frame);
                has_path = true;
            }
        }
        if has_path {
            canvas.draw_path(&item_builder.detach(), stroke_paint);
        }

        // Stroke groups batched into 1 PathBuilder per group
        stroke_paint.set_style(PaintStyle::Stroke);
        for group in &item.stroke_groups {
            if group.contours.is_empty() {
                continue;
            }
            let g_argb = if is_selected && frame.selection_color != 0 {
                resolve_argb_alpha(None, frame.selection_color)
            } else {
                resolve_argb_alpha(group.argb, item.paint.argb)
            };
            stroke_paint.set_color(Color::new(g_argb));
            dot_paint.set_color(Color::new(g_argb));
            let mut gb = PathBuilder::new();
            let mut g_any = false;
            for c in &group.contours {
                if c.points.is_empty() {
                    continue;
                }
                if c.points.len() == 1
                    || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
                {
                    let s = frame.viewport.world_to_screen(c.points[0]);
                    canvas.draw_circle((s.x as f32, s.y as f32), dot_r, dot_paint);
                    continue;
                }
                add_skia_contour(&mut gb, c, frame);
                g_any = true;
            }
            if g_any {
                canvas.draw_path(&gb.detach(), stroke_paint);
            }
        }

        // Background mask regions rendered AFTER strokes and BEFORE text
        if has_bg_masks {
            fill_paint.set_shader(None);
            let mask_argb = resolve_background_mask_argb(frame.background_argb);
            fill_paint.set_color(Color::new(mask_argb));
            for region in &item.regions {
                if region.contours.is_empty() {
                    continue;
                }
                if !(region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB)) {
                    continue;
                }
                let mut builder = PathBuilder::new_with_fill_type(match region.fill_rule {
                    CadFillRule::EvenOdd => PathFillType::EvenOdd,
                    CadFillRule::NonZero => PathFillType::Winding,
                });
                for c in &region.contours {
                    add_skia_contour(&mut builder, c, frame);
                }
                canvas.draw_path(&builder.detach(), fill_paint);
            }
        }

        // Text runs & rules (honoring `item.text_clip`, cached `FontMgr`+`Typeface`, and `cad_text` without `text_layout`)
        if item.cad_text.is_some() || item.text.is_some() {
            let text_clipped = item
                .text_clip
                .as_ref()
                .is_some_and(|tc| apply_skia_clip(canvas, tc, frame));
            if let Some(ref ct) = item.cad_text {
                let x_len = ct.x_axis.length().max(1e-6);
                let y_len = ct.y_axis.length().max(1e-6);
                let ux_x = ct.x_axis.x / x_len;
                let ux_y = -ct.x_axis.y / x_len;
                let uy_x = -ct.y_axis.x / y_len;
                let uy_y = ct.y_axis.y / y_len;
                let x_to_y = x_len / y_len;
                if let Some(ref layout) = item.text_layout {
                    for run in &layout.runs {
                        if run.text.is_empty() {
                            continue;
                        }
                        let font_px = (run.style.height * y_len * frame.viewport.zoom) as f32;
                        if font_px < 1.2 {
                            continue;
                        }
                        let r_argb = if is_selected && frame.selection_color != 0 {
                            resolve_argb_alpha(None, frame.selection_color)
                        } else {
                            resolve_argb_alpha(run.style.argb, item.paint.argb)
                        };
                        text_paint.set_color(Color::new(r_argb));
                        let fam = if run.style.font_family.is_empty() {
                            "Arial"
                        } else {
                            run.style.font_family.as_str()
                        };
                        if let Some(tf) =
                            self.resolve_cached_typeface(fam, run.style.bold, run.style.italic)
                        {
                            font.set_typeface(tf);
                        }
                        font.set_size(font_px.clamp(1.5, 256.0));
                        let wf = if run.style.width_factor.is_finite()
                            && run.style.width_factor > 0.05
                        {
                            run.style.width_factor
                        } else {
                            1.0
                        };
                        let shear = -run
                            .style
                            .oblique_degrees
                            .clamp(-85.0, 85.0)
                            .to_radians()
                            .tan();
                        let sx = wf * x_to_y;
                        let m11 = (sx * ux_x) as f32;
                        let m12 = (sx * ux_y) as f32;
                        let m21 = (shear * ux_x + uy_x) as f32;
                        let m22 = (shear * ux_y + uy_y) as f32;
                        let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
                        let s = frame.viewport.world_to_screen(world_base);
                        let is_id = (m11 - 1.0).abs() <= 1e-3
                            && m12.abs() <= 1e-3
                            && m21.abs() <= 1e-3
                            && (m22 - 1.0).abs() <= 1e-3;
                        if is_id {
                            canvas.draw_str(
                                &run.text,
                                (s.x as f32, s.y as f32),
                                font,
                                text_paint,
                            );
                        } else {
                            canvas.save();
                            let mat = SkMatrix::from_affine(&[
                                m11, m12, m21, m22, s.x as f32, s.y as f32,
                            ]);
                            canvas.concat(&mat);
                            canvas.draw_str(&run.text, (0.0, 0.0), font, text_paint);
                            canvas.restore();
                        }
                    }
                    for rule in &layout.rules {
                        let wa = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
                        let wb = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
                        let sa = frame.viewport.world_to_screen(wa);
                        let sb = frame.viewport.world_to_screen(wb);
                        let r_argb = if is_selected && frame.selection_color != 0 {
                            resolve_argb_alpha(None, frame.selection_color)
                        } else {
                            resolve_argb_alpha(rule.color, item.paint.argb)
                        };
                        rule_paint.set_color(Color::new(r_argb));
                        rule_paint.set_stroke_width(
                            (rule.thickness * y_len * frame.viewport.zoom).clamp(0.7, 6.0) as f32,
                        );
                        canvas.draw_line(
                            (sa.x as f32, sa.y as f32),
                            (sb.x as f32, sb.y as f32),
                            rule_paint,
                        );
                    }
                } else if !ct.content.is_empty() {
                    let font_px = (ct.height * y_len * frame.viewport.zoom) as f32;
                    if font_px >= 1.2 {
                        text_paint.set_color(Color::new(base_argb));
                        let fam = if !ct.font_family.trim().is_empty() {
                            ct.font_family.as_str()
                        } else if !ct.font.trim().is_empty() {
                            ct.font.as_str()
                        } else {
                            "Arial"
                        };
                        if let Some(tf) = self.resolve_cached_typeface(fam, false, false) {
                            font.set_typeface(tf);
                        }
                        font.set_size(font_px.clamp(1.5, 256.0));
                        let wf = if ct.width_factor.is_finite() && ct.width_factor > 0.05 {
                            ct.width_factor
                        } else {
                            1.0
                        };
                        let shear = -ct.oblique_angle.clamp(-85.0, 85.0).to_radians().tan();
                        let sx = wf * x_to_y;
                        let m11 = (sx * ux_x) as f32;
                        let m12 = (sx * ux_y) as f32;
                        let m21 = (shear * ux_x + uy_x) as f32;
                        let m22 = (shear * ux_y + uy_y) as f32;
                        let s = frame.viewport.world_to_screen(ct.origin);
                        let is_id = (m11 - 1.0).abs() <= 1e-3
                            && m12.abs() <= 1e-3
                            && m21.abs() <= 1e-3
                            && (m22 - 1.0).abs() <= 1e-3;
                        if is_id {
                            canvas.draw_str(
                                &ct.content,
                                (s.x as f32, s.y as f32),
                                font,
                                text_paint,
                            );
                        } else {
                            canvas.save();
                            let mat = SkMatrix::from_affine(&[
                                m11, m12, m21, m22, s.x as f32, s.y as f32,
                            ]);
                            canvas.concat(&mat);
                            canvas.draw_str(&ct.content, (0.0, 0.0), font, text_paint);
                            canvas.restore();
                        }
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
                        item.bounds.height() * frame.viewport.zoom
                    } else {
                        (2.5 * frame.viewport.zoom).max(10.0)
                    };
                    if font_px.is_finite() && font_px >= 1.2 {
                        text_paint.set_color(Color::new(base_argb));
                        *font = skia_safe::Font::default();
                        font.set_size(font_px.clamp(1.5, 256.0) as f32);
                        let s = frame.viewport.world_to_screen(world_base);
                        canvas.draw_str(text, (s.x as f32, s.y as f32), font, text_paint);
                    }
                }
            }
            if text_clipped {
                canvas.restore();
            }
        }

        for _ in 0..clipped_depth {
            canvas.restore();
        }
    }

    #[cfg(feature = "skia-native")]
    fn rasterize_with_skia_native(
        &self,
        scene: &RenderScene,
        frame: &RenderFrame,
    ) -> Option<Vec<u8>> {
        use skia_safe::paint::{Cap, Join};
        use skia_safe::{
            surfaces, AlphaType, Color, ColorType, Font, ImageInfo, Matrix as SkMatrix, Paint,
            PaintStyle, PathBuilder,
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

            // Hoist reusable Paint & Font instances outside item loops (Round cap & join parity!)
            let mut fill_paint = Paint::default();
            fill_paint.set_anti_alias(true);
            fill_paint.set_style(PaintStyle::Fill);

            let mut stroke_paint = Paint::default();
            stroke_paint.set_anti_alias(true);
            stroke_paint.set_stroke_cap(Cap::Round);
            stroke_paint.set_stroke_join(Join::Round);

            let mut dot_paint = Paint::default();
            dot_paint.set_anti_alias(true);
            dot_paint.set_style(PaintStyle::Fill);

            let mut text_paint = Paint::default();
            text_paint.set_anti_alias(true);

            let mut rule_paint = Paint::default();
            rule_paint.set_anti_alias(true);
            rule_paint.set_style(PaintStyle::Stroke);
            rule_paint.set_stroke_cap(Cap::Round);
            rule_paint.set_stroke_join(Join::Round);

            let mut img_paint = Paint::default();
            img_paint.set_anti_alias(true);
            let mut font = Font::default();
            let mut resolved_sk_images: HashMap<&str, Option<skia_safe::Image>> = HashMap::new();

            // Retained origin-centered world-space SkPath fast path (porting `.NET` SkiaRenderBackend.Items.cs)
            let ppu = frame.viewport.zoom;
            let use_retained = frame.selection.is_empty()
                && ppu > 1e-6
                && ppu < 1e6
                && self.ensure_retained_world_scene(scene);
            let mut drew_retained = false;
            if use_retained {
                if let Ok(guard) = self.retained_world_scene.lock() {
                    if let Some(ref retained) = *guard {
                        let tx = (retained.origin.x - frame.viewport.center.x) * ppu
                            + frame.viewport.width * 0.5;
                        let ty = frame.viewport.height * 0.5
                            - (retained.origin.y - frame.viewport.center.y) * ppu;
                        let world_to_screen = SkMatrix::from_affine(&[
                            ppu as f32,
                            0.0,
                            0.0,
                            -ppu as f32,
                            tx as f32,
                            ty as f32,
                        ]);
                        let mut world_pushed = false;
                        for step in &retained.steps {
                            match *step {
                                RetainedSkiaDrawStep::Batch(b_idx) => {
                                    let batch = &retained.batches[b_idx];
                                    if !bounds_in_viewport(batch.bounds, frame.viewport, wf, hf) {
                                        continue;
                                    }
                                    if !world_pushed {
                                        canvas.save();
                                        canvas.concat(&world_to_screen);
                                        world_pushed = true;
                                    }
                                    stroke_paint.set_style(PaintStyle::Stroke);
                                    stroke_paint.set_color(Color::new(resolve_argb_alpha(None, batch.argb)));
                                    stroke_paint
                                        .set_stroke_width((f64::from(batch.screen_width) / ppu) as f32);
                                    canvas.draw_path(&batch.path, &stroke_paint);
                                }
                                RetainedSkiaDrawStep::Item(idx) => {
                                    let item = &scene.items[idx];
                                    if !item_in_viewport(item, frame.viewport, wf, hf) {
                                        continue;
                                    }
                                    if world_pushed {
                                        canvas.restore();
                                        world_pushed = false;
                                    }
                                    self.draw_native_item(
                                        canvas,
                                        item,
                                        frame,
                                        &sel_set,
                                        &mut fill_paint,
                                        &mut stroke_paint,
                                        &mut dot_paint,
                                        &mut text_paint,
                                        &mut rule_paint,
                                        &mut img_paint,
                                        &mut font,
                                        &mut resolved_sk_images,
                                    );
                                }
                            }
                        }
                        if world_pushed {
                            canvas.restore();
                        }
                        drew_retained = true;
                    }
                }
            }

            // Fallback streaming path (used for small scenes, extreme zoom, or active selection)
            if !drew_retained {
                let mut pending_stroke_key: Option<(u32, u32)> = None;
                let mut pending_stroke_builder = PathBuilder::new();
                let flush_pending_strokes = |canvas: &skia_safe::Canvas,
                                             key_slot: &mut Option<(u32, u32)>,
                                             builder: &mut PathBuilder,
                                             paint: &mut Paint| {
                    if let Some((argb, wt)) = key_slot.take() {
                        paint.set_style(PaintStyle::Stroke);
                        paint.set_color(Color::new(resolve_argb_alpha(None, argb)));
                        paint.set_stroke_width((wt as f32) * 0.1);
                        let path = std::mem::replace(builder, PathBuilder::new()).detach();
                        if !path.is_empty() {
                            canvas.draw_path(&path, paint);
                        }
                    }
                };

                for item in &scene.items {
                    if !item_in_viewport(item, frame.viewport, wf, hf) {
                        continue;
                    }
                    let is_selected = !sel_set.is_empty()
                        && (sel_set.contains(item.key.as_str())
                            || sel_set.contains(item.entity.as_str()));
                    let base_argb = resolve_argb_alpha(
                        None,
                        if is_selected && frame.selection_color != 0 {
                            frame.selection_color
                        } else {
                            item.paint.argb
                        },
                    );
                    let clip_slice = if !item.clips.is_empty() {
                        item.clips.as_slice()
                    } else if let Some(ref c) = item.clip {
                        std::slice::from_ref(c)
                    } else {
                        &[]
                    };
                    let sw = if is_selected {
                        2.4_f32
                    } else {
                        (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0) as f32
                    };
                    let width_tenths = (sw * 10.0).round().max(10.0) as u32;

                    let is_simple_unclipped_stroke = clip_slice.is_empty()
                        && !item.filled
                        && item.regions.is_empty()
                        && item.stroke_groups.is_empty()
                        && item.cad_image.is_none()
                        && item.image.is_none()
                        && item.cad_text.is_none()
                        && item.text.is_none();

                    if is_simple_unclipped_stroke {
                        let batch_key = (base_argb, width_tenths);
                        if pending_stroke_key != Some(batch_key) {
                            flush_pending_strokes(
                                canvas,
                                &mut pending_stroke_key,
                                &mut pending_stroke_builder,
                                &mut stroke_paint,
                            );
                            pending_stroke_key = Some(batch_key);
                        }
                        dot_paint.set_color(Color::new(base_argb));
                        let dot_r = (sw * 0.75).max(1.0);
                        let use_pattern = item.paint.pattern.as_ref().is_some_and(|pat| {
                            !pat.dashes.is_empty()
                                && pat
                                    .dashes
                                    .iter()
                                    .map(|d| d.abs() * frame.viewport.zoom)
                                    .sum::<f64>()
                                    >= 2.5
                        });
                        if use_pattern {
                            if let Some(ref pat) = item.paint.pattern {
                                for c in item.contours.iter().chain(item.strokes.iter()) {
                                    for styled in pat.apply(c) {
                                        if styled.points.len() == 1
                                            || (styled.points.len() == 2
                                                && Vec3::distance(
                                                    styled.points[0],
                                                    styled.points[1],
                                                ) <= 1e-9)
                                        {
                                            let s =
                                                frame.viewport.world_to_screen(styled.points[0]);
                                            canvas.draw_circle(
                                                (s.x as f32, s.y as f32),
                                                dot_r,
                                                &dot_paint,
                                            );
                                        } else if styled.points.len() >= 2 {
                                            add_skia_contour(
                                                &mut pending_stroke_builder,
                                                &styled,
                                                frame,
                                            );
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
                                    || (c.points.len() == 2
                                        && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
                                {
                                    let s = frame.viewport.world_to_screen(c.points[0]);
                                    canvas.draw_circle((s.x as f32, s.y as f32), dot_r, &dot_paint);
                                    continue;
                                }
                                add_skia_contour(&mut pending_stroke_builder, c, frame);
                            }
                        }
                        continue;
                    }

                    flush_pending_strokes(
                        canvas,
                        &mut pending_stroke_key,
                        &mut pending_stroke_builder,
                        &mut stroke_paint,
                    );
                    self.draw_native_item(
                        canvas,
                        item,
                        frame,
                        &sel_set,
                        &mut fill_paint,
                        &mut stroke_paint,
                        &mut dot_paint,
                        &mut text_paint,
                        &mut rule_paint,
                        &mut img_paint,
                        &mut font,
                        &mut resolved_sk_images,
                    );
                }
                flush_pending_strokes(
                    canvas,
                    &mut pending_stroke_key,
                    &mut pending_stroke_builder,
                    &mut stroke_paint,
                );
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
        fill_rgba_fast(&mut pixels, bg);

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
            let clip_polys = item_clip_screen_polygons(item, frame.viewport);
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
            let stroke_rgba = unpack_argb_to_rgba(base_argb);
            let stroke_width = if is_selected {
                2.4
            } else {
                (item.paint.lineweight * 96.0 / 25.4).clamp(1.0, 5.0)
            };
            let radius = ((stroke_width - 1.0) * 0.5).round().clamp(0.0, 4.0) as i32;

            // Blit resolved raster image (affine quad with top U-axis s2-s3 + alpha opacity +
            // clip_polygon + clip_outside + brightness/contrast/fade, or fallback boundary outline
            // when unresolved)
            let img_name = item
                .cad_image
                .as_ref()
                .filter(|ci| ci.visible && !ci.file_name.is_empty())
                .map(|ci| ci.file_name.as_str())
                .or(item.image.as_deref());
            if let Some(image_file) = img_name {
                let mut img_clip_rect = clip_rect;
                let mut img_clip_polys = clip_polys.clone();
                if let Some(ref ic) = item.image_clip {
                    img_clip_rect = combine_clip_screen_rect(img_clip_rect, ic, frame.viewport);
                    append_clip_screen_polygon(&mut img_clip_polys, ic, frame.viewport);
                }
                let img_alpha = ((resolve_argb_alpha(None, item.paint.argb) >> 24) & 0xFF) as u8;
                let entry = resolved_images
                    .entry(image_file)
                    .or_insert_with(|| self.resolve_image(image_file));
                let mut blitted = false;
                if let Some((iw, ih, ref rgba)) = *entry {
                    if iw > 0 && ih > 0 {
                        if let Some(ref ci) = item.cad_image {
                            if ci.corners.len() >= 4 {
                                blit_cad_image_affine_rgba(
                                    &mut pixels,
                                    w,
                                    h,
                                    iw as usize,
                                    ih as usize,
                                    rgba,
                                    ci,
                                    frame.viewport,
                                    bg,
                                    img_alpha,
                                    img_clip_rect,
                                    &img_clip_polys,
                                );
                                blitted = true;
                            }
                        }
                        if !blitted {
                            blit_image_rgba(
                                &mut pixels,
                                w,
                                h,
                                iw,
                                ih,
                                rgba,
                                item,
                                frame,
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
                                &mut pixels,
                                w,
                                h,
                                outline_pts,
                                frame.viewport,
                                stroke_rgba,
                                radius,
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
                            &mut pixels,
                            w,
                            h,
                            &corners,
                            frame.viewport,
                            stroke_rgba,
                            radius,
                            img_clip_rect,
                            &img_clip_polys,
                        );
                    }
                }
            }

            // Fill closed non-mask regions using AET scanline (respecting fill_rule, gradient, & polygonal clips)
            let mut has_bg_masks = false;
            for region in &item.regions {
                if region.contours.is_empty() {
                    continue;
                }
                if region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB) {
                    has_bg_masks = true;
                    continue;
                }
                if let Some(ref grad) = region.gradient {
                    let grad_alpha =
                        ((resolve_argb_alpha(region.argb, base_argb) >> 24) & 0xFF) as u8;
                    fill_contours_gradient_rgba(
                        &mut pixels,
                        w,
                        h,
                        &region.contours,
                        region.fill_rule,
                        grad,
                        grad_alpha,
                        frame,
                        clip_rect,
                        &clip_polys,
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
                        &clip_polys,
                    );
                }
            }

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
                    &clip_polys,
                );
            }

            let has_pattern = !item.filled
                && item.paint.pattern.as_ref().is_some_and(|p| {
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
                                &clip_polys,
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
                        &clip_polys,
                    );
                }
            }

            for group in &item.stroke_groups {
                let g_argb = if is_selected && frame.selection_color != 0 {
                    resolve_argb_alpha(None, frame.selection_color)
                } else {
                    resolve_argb_alpha(group.argb, item.paint.argb)
                };
                let g_rgba = unpack_argb_to_rgba(g_argb);
                for c in &group.contours {
                    stroke_contour_rgba(
                        &mut pixels,
                        w,
                        h,
                        c,
                        frame,
                        g_rgba,
                        radius,
                        clip_rect,
                        &clip_polys,
                    );
                }
            }

            // Background mask regions rendered AFTER strokes and BEFORE text
            if has_bg_masks {
                let mask_rgba = unpack_argb_to_rgba(resolve_background_mask_argb(frame.background_argb));
                for region in &item.regions {
                    if region.contours.is_empty() {
                        continue;
                    }
                    if !(region.is_background_mask || region.argb == Some(BACKGROUND_MASK_ARGB)) {
                        continue;
                    }
                    fill_contours_aet_rgba(
                        &mut pixels,
                        w,
                        h,
                        &region.contours,
                        region.fill_rule,
                        frame,
                        mask_rgba,
                        clip_rect,
                        &clip_polys,
                    );
                }
            }

            // CAD text runs, legacy text, and text rules (honoring `item.text_clip`)
            if item.cad_text.is_some() || item.text.is_some() {
                let mut text_clip_rect = clip_rect;
                let mut text_clip_polys = clip_polys.clone();
                if let Some(ref tc) = item.text_clip {
                    text_clip_rect = combine_clip_screen_rect(text_clip_rect, tc, frame.viewport);
                    append_clip_screen_polygon(&mut text_clip_polys, tc, frame.viewport);
                }
                if let Some(ref ct) = item.cad_text {
                    let y_scale = ct.y_axis.length().max(1e-6);
                    let angle_rad = (-ct.x_axis.y).atan2(ct.x_axis.x);
                    let x_axis = (ct.x_axis.x / y_scale, -ct.x_axis.y / y_scale);
                    let y_axis = (-ct.y_axis.x / y_scale, ct.y_axis.y / y_scale);
                    if let Some(ref layout) = item.text_layout {
                        for run in &layout.runs {
                            if run.text.is_empty() {
                                continue;
                            }
                            let font_px = run.style.height * y_scale * frame.viewport.zoom;
                            if !font_px.is_finite() || font_px < 1.4 {
                                continue;
                            }
                            let world_base = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
                            let s = frame.viewport.world_to_screen(world_base);
                            let r_argb = if is_selected && frame.selection_color != 0 {
                                resolve_argb_alpha(None, frame.selection_color)
                            } else {
                                resolve_argb_alpha(run.style.argb, item.paint.argb)
                            };
                            let wf = if run.style.width_factor.is_finite()
                                && run.style.width_factor > 0.05
                            {
                                run.style.width_factor
                            } else {
                                1.0
                            };
                            let ob_deg = if run.style.oblique_degrees.is_finite() {
                                run.style.oblique_degrees.clamp(-85.0, 85.0)
                            } else {
                                0.0
                            };
                            draw_vector_text_rgba(
                                &mut pixels,
                                w,
                                h,
                                &run.text,
                                s.x,
                                s.y,
                                font_px.clamp(1.5, 256.0),
                                angle_rad,
                                x_axis,
                                y_axis,
                                run.style.bold,
                                run.style.italic,
                                wf,
                                ob_deg,
                                unpack_argb_to_rgba(r_argb),
                                text_clip_rect,
                                &text_clip_polys,
                            );
                        }
                        for rule in &layout.rules {
                            let p0 = frame
                                .viewport
                                .world_to_screen(ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1);
                            let p1 = frame
                                .viewport
                                .world_to_screen(ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2);
                            if (p1.x - p0.x).hypot(p1.y - p0.y) < 1.5 {
                                continue;
                            }
                            let r_argb = if is_selected && frame.selection_color != 0 {
                                resolve_argb_alpha(None, frame.selection_color)
                            } else {
                                resolve_argb_alpha(rule.color, item.paint.argb)
                            };
                            let rw = rule.thickness * y_scale * frame.viewport.zoom;
                            let rw_clamped = if rw.is_finite() {
                                rw.clamp(0.75, 4.0)
                            } else {
                                1.0
                            };
                            let rule_radius = ((rw_clamped - 1.0) * 0.5).round().clamp(0.0, 2.0) as i32;
                            draw_line_clipped_rgba(
                                &mut pixels,
                                w,
                                h,
                                p0.x,
                                p0.y,
                                p1.x,
                                p1.y,
                                unpack_argb_to_rgba(r_argb),
                                rule_radius,
                                text_clip_rect,
                                &text_clip_polys,
                            );
                        }
                    } else if !ct.content.is_empty() {
                        let font_px = ct.height * y_scale * frame.viewport.zoom;
                        if font_px.is_finite() && font_px >= 1.4 {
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
                            let s = frame.viewport.world_to_screen(ct.origin);
                            draw_vector_text_rgba(
                                &mut pixels,
                                w,
                                h,
                                &ct.content,
                                s.x,
                                s.y,
                                font_px.clamp(1.5, 256.0),
                                angle_rad,
                                x_axis,
                                y_axis,
                                false,
                                false,
                                wf,
                                ob_deg,
                                stroke_rgba,
                                text_clip_rect,
                                &text_clip_polys,
                            );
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
                            item.bounds.height() * frame.viewport.zoom
                        } else {
                            (2.5 * frame.viewport.zoom).max(10.0)
                        };
                        if font_px.is_finite() && font_px >= 1.4 {
                            let s = frame.viewport.world_to_screen(world_base);
                            draw_vector_text_rgba(
                                &mut pixels,
                                w,
                                h,
                                text,
                                s.x,
                                s.y,
                                font_px.clamp(1.5, 256.0),
                                0.0,
                                (1.0, 0.0),
                                (0.0, 1.0),
                                false,
                                false,
                                1.0,
                                0.0,
                                stroke_rgba,
                                text_clip_rect,
                                &text_clip_polys,
                            );
                        }
                    }
                }
            }
        }
        pixels
    }
}

#[cfg(feature = "skia-native")]
#[inline]
fn bounds_in_viewport(bounds: Bounds2, vp: Viewport, w: f64, h: f64) -> bool {
    if bounds.is_empty() {
        return true;
    }
    let s0 = vp.world_to_screen(Vec3::xy(bounds.min_x, bounds.min_y));
    let s1 = vp.world_to_screen(Vec3::xy(bounds.max_x, bounds.max_y));
    let sx_min = s0.x.min(s1.x);
    let sx_max = s0.x.max(s1.x);
    let sy_min = s0.y.min(s1.y);
    let sy_max = s0.y.max(s1.y);
    !(sx_max < -16.0 || sx_min > w + 16.0 || sy_max < -16.0 || sy_min > h + 16.0)
}

#[cfg(feature = "skia-native")]
fn is_retained_batchable_stroke(item: &RenderItem) -> bool {
    if !item.clips.is_empty()
        || item.clip.is_some()
        || !item.regions.is_empty()
        || item.filled
        || !item.stroke_groups.is_empty()
        || item.cad_image.is_some()
        || item.image.is_some()
        || item.cad_text.is_some()
        || item.text.is_some()
    {
        return false;
    }
    if item
        .paint
        .pattern
        .as_ref()
        .is_some_and(|p| !p.dashes.is_empty())
    {
        return false;
    }
    let alpha = (item.paint.argb >> 24) & 0xFF;
    if alpha != 0 && alpha != 0xFF {
        return false;
    }
    let mut has_contour = false;
    for c in item.contours.iter().chain(item.strokes.iter()) {
        if c.points.is_empty() {
            continue;
        }
        if c.points.len() == 1
            || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
        {
            return false;
        }
        has_contour = true;
    }
    has_contour
}

#[cfg(feature = "skia-native")]
fn apply_skia_clip(canvas: &skia_safe::Canvas, clip: &RenderClip, frame: &RenderFrame) -> bool {
    use skia_safe::{ClipOp, PathBuilder, PathFillType, Rect};
    let clip_op = if clip.inverted {
        ClipOp::Difference
    } else {
        ClipOp::Intersect
    };
    if clip.has_polygon_geometry() {
        let mut cb = PathBuilder::new_with_fill_type(PathFillType::EvenOdd);
        let mut added = false;
        for contour in clip.contours() {
            if contour.points.len() < 3 {
                continue;
            }
            for (i, &p) in contour.points.iter().enumerate() {
                let s = frame.viewport.world_to_screen(p);
                if i == 0 {
                    cb.move_to((s.x as f32, s.y as f32));
                } else {
                    cb.line_to((s.x as f32, s.y as f32));
                }
            }
            cb.close();
            added = true;
        }
        if added {
            canvas.save();
            canvas.clip_path(&cb.detach(), Some(clip_op), true);
            true
        } else {
            false
        }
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
        canvas.clip_rect(r, Some(clip_op), true);
        true
    } else {
        false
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

type ScreenClipPoly = (Vec<Vec<(f64, f64)>>, bool);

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
    out: &mut Vec<ScreenClipPoly>,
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
        acc = combine_clip_screen_rect(acc, clip, vp);
    }
    acc
}

fn item_clip_screen_polygons(item: &RenderItem, vp: Viewport) -> Vec<ScreenClipPoly> {
    let mut out = Vec::new();
    let slice = if !item.clips.is_empty() {
        item.clips.as_slice()
    } else if let Some(ref c) = item.clip {
        std::slice::from_ref(c)
    } else {
        &[]
    };
    for clip in slice {
        append_clip_screen_polygon(&mut out, clip, vp);
    }
    out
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
fn passes_poly_clips(x: f64, y: f64, clip_polys: &[ScreenClipPoly]) -> bool {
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

#[cfg(feature = "skia-native")]
fn add_skia_contour_local(path: &mut skia_safe::PathBuilder, c: &RenderContour, origin: Vec3) {
    if c.points.len() < 2 {
        return;
    }
    let p0 = c.points[0];
    path.move_to(((p0.x - origin.x) as f32, (p0.y - origin.y) as f32));
    for &p in &c.points[1..] {
        path.line_to(((p.x - origin.x) as f32, (p.y - origin.y) as f32));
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
    [r, g, b, a]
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
    clip_polygons: &[ScreenClipPoly],
) {
    if c.points.is_empty() {
        return;
    }
    if c.points.len() == 1
        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
    {
        let s = frame.viewport.world_to_screen(c.points[0]);
        let dot_r = ((f64::from(radius) * 2.0 + 1.0) * 0.75).max(1.2);
        draw_disc_rgba(pixels, w, h, s.x, s.y, dot_r, rgba, clip_rect, clip_polygons);
        return;
    }
    for seg in c.points.windows(2) {
        let s0 = frame.viewport.world_to_screen(seg[0]);
        let s1 = frame.viewport.world_to_screen(seg[1]);
        draw_line_clipped_rgba(
            pixels,
            w,
            h,
            s0.x,
            s0.y,
            s1.x,
            s1.y,
            rgba,
            radius,
            clip_rect,
            clip_polygons,
        );
    }
    if c.closed && c.points.len() >= 3 {
        let s0 = frame.viewport.world_to_screen(*c.points.last().unwrap());
        let s1 = frame.viewport.world_to_screen(c.points[0]);
        draw_line_clipped_rgba(
            pixels,
            w,
            h,
            s0.x,
            s0.y,
            s1.x,
            s1.y,
            rgba,
            radius,
            clip_rect,
            clip_polygons,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_disc_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    cx: f64,
    cy: f64,
    radius: f64,
    rgba: [u8; 4],
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPoly],
) {
    if !(cx.is_finite() && cy.is_finite() && radius.is_finite()) || rgba[3] == 0 {
        return;
    }
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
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
    if rgba[3] == 255 {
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
                    pixels[idx..idx + 4].copy_from_slice(&rgba);
                }
            }
        }
    } else {
        let a = u32::from(rgba[3]);
        let inv = 255 - a;
        let ra = u32::from(rgba[0]) * a;
        let ga = u32::from(rgba[1]) * a;
        let ba = u32::from(rgba[2]) * a;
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
                    pixels[idx] = div255(ra + u32::from(pixels[idx]) * inv);
                    pixels[idx + 1] = div255(ga + u32::from(pixels[idx + 1]) * inv);
                    pixels[idx + 2] = div255(ba + u32::from(pixels[idx + 2]) * inv);
                    pixels[idx + 3] = 255;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_closed_world_outline_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    world_pts: &[Vec3],
    vp: Viewport,
    rgba: [u8; 4],
    radius: i32,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPoly],
) {
    if world_pts.len() < 3 {
        return;
    }
    for i in 0..world_pts.len() {
        let a = vp.world_to_screen(world_pts[i]);
        let b = vp.world_to_screen(world_pts[(i + 1) % world_pts.len()]);
        draw_line_clipped_rgba(
            pixels,
            w,
            h,
            a.x,
            a.y,
            b.x,
            b.y,
            rgba,
            radius,
            clip_rect,
            clip_polygons,
        );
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
    clip_polygons: &[ScreenClipPoly],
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
        let fy = f64::from(py) + 0.5;

        let mut paint_span = |x0: i32, x1: i32| {
            if clip_polygons.is_empty() {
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
            } else {
                for px in x0..=x1 {
                    if !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        continue;
                    }
                    let idx = (row + px as usize) * 4;
                    if opaque {
                        pixels[idx..idx + 4].copy_from_slice(&rgba);
                    } else {
                        pixels[idx] = div255(ra + u32::from(pixels[idx]) * inv);
                        pixels[idx + 1] = div255(ga + u32::from(pixels[idx + 1]) * inv);
                        pixels[idx + 2] = div255(ba + u32::from(pixels[idx + 2]) * inv);
                        pixels[idx + 3] = 255;
                    }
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
    clip_polygons: &[ScreenClipPoly],
) {
    let Some((cx0, cy0, cx1, cy1)) = effective_clip_bounds(w, h, clip_rect) else {
        return;
    };
    let edges = build_aet_edges(contours, frame, cy0, cy1);
    if edges.is_empty() {
        return;
    }
    let has_poly = !clip_polygons.is_empty();
    if alpha == 0 {
        return;
    }
    let plan = GradientPlan::from_cad_gradient(gradient, alpha);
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
                    if !has_poly || passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        let rgba = lut[(t.clamp(0.0, 1.0) * 255.0).round() as usize];
                        let idx = (row + px as usize) * 4;
                        if rgba[3] == 255 {
                            pixels[idx..idx + 4].copy_from_slice(&rgba);
                        } else if rgba[3] > 0 {
                            let da = pixels[idx + 3];
                            if da == 0 {
                                pixels[idx..idx + 4].copy_from_slice(&rgba);
                            } else if da == 255 {
                                let aa = u32::from(rgba[3]);
                                let inv = 255 - aa;
                                pixels[idx] =
                                    div255(u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * inv);
                                pixels[idx + 1] =
                                    div255(u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * inv);
                                pixels[idx + 2] =
                                    div255(u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * inv);
                                pixels[idx + 3] = 255;
                            } else {
                                let aa = u32::from(rgba[3]);
                                let inv = 255 - aa;
                                let d_w = u32::from(div255(u32::from(da) * inv));
                                let out_a = (aa + d_w).min(255);
                                pixels[idx] = ((u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 1] = ((u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 2] = ((u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 3] = out_a as u8;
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
                        let rgba = lut[(t * 255.0).round() as usize];
                        let idx = (row + px as usize) * 4;
                        if rgba[3] == 255 {
                            pixels[idx..idx + 4].copy_from_slice(&rgba);
                        } else if rgba[3] > 0 {
                            let da = pixels[idx + 3];
                            if da == 0 {
                                pixels[idx..idx + 4].copy_from_slice(&rgba);
                            } else if da == 255 {
                                let aa = u32::from(rgba[3]);
                                let inv = 255 - aa;
                                pixels[idx] =
                                    div255(u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * inv);
                                pixels[idx + 1] =
                                    div255(u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * inv);
                                pixels[idx + 2] =
                                    div255(u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * inv);
                                pixels[idx + 3] = 255;
                            } else {
                                let aa = u32::from(rgba[3]);
                                let inv = 255 - aa;
                                let d_w = u32::from(div255(u32::from(da) * inv));
                                let out_a = (aa + d_w).min(255);
                                pixels[idx] = ((u32::from(rgba[0]) * aa + u32::from(pixels[idx]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 1] = ((u32::from(rgba[1]) * aa + u32::from(pixels[idx + 1]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 2] = ((u32::from(rgba[2]) * aa + u32::from(pixels[idx + 2]) * d_w + out_a / 2) / out_a).min(255) as u8;
                                pixels[idx + 3] = out_a as u8;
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

#[allow(clippy::too_many_arguments)]
fn blit_cad_image_affine_rgba(
    dst: &mut [u8],
    dw: usize,
    dh: usize,
    sw: usize,
    sh: usize,
    src: &[u8],
    ci: &netdxf_shadow_geometry::CadImage,
    vp: Viewport,
    bg_px: [u8; 4],
    img_alpha: u8,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPoly],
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
    let img_clip_poly: Vec<(f64, f64)> = ci
        .clip_polygon
        .iter()
        .map(|&p| {
            let sp = vp.world_to_screen(p);
            (sp.x, sp.y)
        })
        .collect();
    let has_img_clip = img_clip_poly.len() >= 3;
    let has_item_clip = !clip_polygons.is_empty();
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
                let inside = if has_item_clip && !passes_poly_clips(fx, fy, clip_polygons) {
                    false
                } else if has_img_clip {
                    let pip = point_in_poly_2d(fx, fy, &img_clip_poly);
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
                                    let val = ((f64::from(c) - 127.5) * contrast + 127.5 + bright)
                                        .clamp(0.0, 255.0);
                                    (val * inv_fade + f64::from(bg_c) * fade)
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
                                let aa = u32::from(sa);
                                let inv = 255 - aa;
                                dst[d_idx] =
                                    div255(u32::from(sr) * aa + u32::from(dst[d_idx]) * inv);
                                dst[d_idx + 1] =
                                    div255(u32::from(sg) * aa + u32::from(dst[d_idx + 1]) * inv);
                                dst[d_idx + 2] =
                                    div255(u32::from(sb) * aa + u32::from(dst[d_idx + 2]) * inv);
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
    img_alpha: u8,
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPoly],
) {
    if img_alpha == 0
        || iw == 0
        || ih == 0
        || src.len() < (iw as usize) * (ih as usize) * 4
        || item.bounds.is_empty()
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
    let has_poly = !clip_polygons.is_empty();

    for y in min_y..=max_y {
        let fy = f64::from(y) + 0.5;
        let sy = (((f64::from(y) - oy) * inv_y) as isize).clamp(0, ih as isize - 1) as usize;
        let srow = sy * (iw as usize);
        let drow = y as usize * w;
        for x in min_x..=max_x {
            if has_poly && !passes_poly_clips(f64::from(x) + 0.5, fy, clip_polygons) {
                continue;
            }
            let sx = (((f64::from(x) - ox) * inv_x) as isize).clamp(0, iw as isize - 1) as usize;
            let s_idx = (srow + sx) * 4;
            let d_idx = (drow + x as usize) * 4;
            if s_idx + 4 <= src.len() && d_idx + 4 <= pixels.len() {
                let raw_sa = src[s_idx + 3];
                let sa = if img_alpha == 255 {
                    raw_sa
                } else {
                    div255(u32::from(raw_sa) * u32::from(img_alpha))
                };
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
    clip_polygons: &[ScreenClipPoly],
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

    if rgba[3] == 255 {
        loop {
            let y_lo = (iy0 - radius).max(cy0);
            let y_hi = (iy0 + radius).min(cy1);
            let x_lo = (ix0 - radius).max(cx0);
            let x_hi = (ix0 + radius).min(cx1);
            for py in y_lo..=y_hi {
                let row = py as usize * w;
                let fy = f64::from(py) + 0.5;
                for px in x_lo..=x_hi {
                    if has_poly && !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        continue;
                    }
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
                let fy = f64::from(py) + 0.5;
                for px in x_lo..=x_hi {
                    if has_poly && !passes_poly_clips(f64::from(px) + 0.5, fy, clip_polygons) {
                        continue;
                    }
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

/// Software stroke-glyph rasterizer matching `ProGpuRenderBackend` for zero-dependency RGBA8 parity.
#[allow(clippy::too_many_arguments)]
fn draw_vector_text_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    text: &str,
    x: f64,
    y: f64,
    font_px: f64,
    angle_rad: f64,
    x_axis: (f64, f64),
    y_axis: (f64, f64),
    bold: bool,
    italic: bool,
    width_factor: f64,
    oblique_degrees: f64,
    rgba: [u8; 4],
    clip_rect: Option<(f64, f64, f64, f64)>,
    clip_polygons: &[ScreenClipPoly],
) {
    if text.is_empty() || font_px < 1.5 || rgba[3] == 0 {
        return;
    }
    let scale = font_px / 6.0;
    let adv = font_px * 0.62;
    let wf = if width_factor.is_finite() && width_factor > 0.05 {
        width_factor
    } else {
        1.0
    };
    let ob_deg = if oblique_degrees.abs() > 1e-3 {
        oblique_degrees
    } else if italic {
        12.0
    } else {
        0.0
    };
    let shear = -ob_deg.clamp(-85.0, 85.0).to_radians().tan();
    let (ax, ay) = if x_axis.0.hypot(x_axis.1) > 1e-6 && y_axis.0.hypot(y_axis.1) > 1e-6 {
        (x_axis, y_axis)
    } else {
        let (sin_a, cos_a) = angle_rad.sin_cos();
        ((cos_a, sin_a), (-sin_a, cos_a))
    };
    let sw = (font_px * if bold { 0.14 } else { 0.1 }).clamp(1.0, 3.0);
    let radius = ((sw - 1.0) * 0.5).round().clamp(0.0, 2.0) as i32;
    let mut pen_x = 0.0_f64;
    for ch in text.chars() {
        if let Some(strokes) = simple_vector_glyph(ch) {
            for &(x0, y0, x1, y1) in strokes {
                let lx0 = pen_x + f64::from(x0) * scale;
                let ly0 = -f64::from(y0) * scale;
                let lx1 = pen_x + f64::from(x1) * scale;
                let ly1 = -f64::from(y1) * scale;
                let px0 = lx0 * wf + ly0 * shear;
                let px1 = lx1 * wf + ly1 * shear;
                let sx0 = x + px0 * ax.0 + ly0 * ay.0;
                let sy0 = y + px0 * ax.1 + ly0 * ay.1;
                let sx1 = x + px1 * ax.0 + ly1 * ay.0;
                let sy1 = y + px1 * ax.1 + ly1 * ay.1;
                draw_line_clipped_rgba(
                    pixels,
                    w,
                    h,
                    sx0,
                    sy0,
                    sx1,
                    sy1,
                    rgba,
                    radius,
                    clip_rect,
                    clip_polygons,
                );
            }
        }
        pen_x += adv;
    }
}

/// Minimal 4x6 vector stroke table (y=0 baseline, y=6 cap-height) matching `ProGpuRenderBackend`.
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

impl IRenderBackend for SkiaRenderBackend {
    fn id(&self) -> &'static str {
        "skia"
    }

    fn render(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<RenderImage, String> {
        let width = (frame.viewport.width.max(1.0) as u32).min(4096);
        let height = (frame.viewport.height.max(1.0) as u32).min(4096);
        let bytes = self.rasterize_rgba8(scene, frame);
        Ok(RenderImage {
            width,
            height,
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
