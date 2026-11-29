use crate::skia_text_layout_engine::SkiaTextLayoutEngine;
use netdxf_shadow::Vec3;
use netdxf_shadow_geometry::CadFillRule;
use netdxf_shadow_rendering::{
    IRasterRenderBackend, IRenderBackend, RenderContour, RenderFrame, RenderImage, RenderItem,
    RenderScene,
};

/// Resolves raster images for [`SkiaRenderBackend`].
pub trait ISkiaImageResolver: Send + Sync {
    fn resolve_rgba(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)>;

    fn resolve(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.resolve_rgba(file_name)
    }
}

/// Versioned image resolver allowing cache invalidation across frames.
pub trait IVersionedSkiaImageResolver: ISkiaImageResolver {
    fn version(&self) -> u64;

    fn revision(&self) -> u64 {
        self.version()
    }
}

/// Skia render backend replacing `SkiaSharp` with Rust Skia (`skia-safe`) and a
/// deterministic pure-safe-Rust fallback rasterizer when `skia-native` is disabled.
#[derive(Default)]
pub struct SkiaRenderBackend {
    pub text_engine: SkiaTextLayoutEngine,
    image_resolver: Option<Box<dyn ISkiaImageResolver>>,
}

impl SkiaRenderBackend {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn id(&self) -> &'static str {
        "skia"
    }

    pub fn draw(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
    }

    pub fn render_pixels(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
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

    /// Renders `scene` into an SVG document string with layers, filled regions, dashed strokes, and text.
    pub fn render_svg(&self, scene: &RenderScene, frame: &RenderFrame) -> String {
        let w = frame.viewport.width.max(1.0);
        let h = frame.viewport.height.max(1.0);
        let bg = frame.background_argb & 0x00FF_FFFF;
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"100%\" height=\"100%\" fill=\"#{bg:06X}\"/>\n"
        );
        for item in &scene.items {
            let rgb = item.paint.argb & 0x00FF_FFFF;
            let sw = item.paint.lineweight.max(0.5);
            let layer = escape_xml(&item.layer);
            let dash_attr = item
                .paint
                .pattern
                .as_ref()
                .filter(|p| !p.dashes.is_empty())
                .map(|p| {
                    let list = p
                        .dashes
                        .iter()
                        .map(|d| format!("{:.2}", d.abs().max(0.5)))
                        .collect::<Vec<_>>()
                        .join(",");
                    format!(" stroke-dasharray=\"{list}\"")
                })
                .unwrap_or_default();

            svg.push_str(&format!("<g data-layer=\"{layer}\">\n"));

            // Filled regions
            for region in &item.regions {
                let fill_rgb = region.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                let fill_rule = match region.fill_rule {
                    CadFillRule::EvenOdd => "evenodd",
                    CadFillRule::NonZero => "nonzero",
                };
                let mut d = String::new();
                for c in &region.contours {
                    append_svg_path_contour(&mut d, c, frame);
                }
                if !d.is_empty() {
                    svg.push_str(&format!(
                        "  <path d=\"{d}\" fill=\"#{fill_rgb:06X}\" fill-rule=\"{fill_rule}\" stroke=\"none\"/>\n"
                    ));
                }
            }

            // Primary contours & explicit stroke contours
            for c in item.contours.iter().chain(item.strokes.iter()) {
                if c.points.len() < 2 {
                    continue;
                }
                let tag = if c.closed { "polygon" } else { "polyline" };
                let fill = if item.filled && c.closed {
                    format!("#{rgb:06X}")
                } else {
                    "none".to_string()
                };
                svg.push_str(&format!(
                    "  <{tag} fill=\"{fill}\" stroke=\"#{rgb:06X}\" stroke-width=\"{sw:.2}\"{dash_attr} points=\""
                ));
                for (i, &p) in c.points.iter().enumerate() {
                    let s = frame.viewport.world_to_screen(p);
                    if i > 0 {
                        svg.push(' ');
                    }
                    svg.push_str(&format!("{:.2},{:.2}", s.x, s.y));
                }
                svg.push_str("\"/>\n");
            }

            // Stroke groups
            for group in &item.stroke_groups {
                let g_rgb = group.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                for c in &group.contours {
                    if c.points.len() < 2 {
                        continue;
                    }
                    let tag = if c.closed { "polygon" } else { "polyline" };
                    svg.push_str(&format!(
                        "  <{tag} fill=\"none\" stroke=\"#{g_rgb:06X}\" stroke-width=\"{sw:.2}\"{dash_attr} points=\""
                    ));
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i > 0 {
                            svg.push(' ');
                        }
                        svg.push_str(&format!("{:.2},{:.2}", s.x, s.y));
                    }
                    svg.push_str("\"/>\n");
                }
            }

            // Text elements
            if let Some(ref text) = item.text {
                let origin = item.source_to_world.point(Vec3::ZERO);
                let s = frame.viewport.world_to_screen(origin);
                let font_size = (frame.viewport.zoom * 2.5).clamp(8.0, 48.0);
                svg.push_str(&format!(
                    "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{rgb:06X}\" font-size=\"{font_size:.1}\">{}</text>\n",
                    s.x,
                    s.y,
                    escape_xml(text)
                ));
            }

            svg.push_str("</g>\n");
        }
        svg.push_str("</svg>\n");
        svg
    }

    pub fn render_to_rgba(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        self.rasterize_rgba8(scene, frame)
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
        use skia_safe::{
            surfaces, AlphaType, Color, ColorType, Data, Font, ImageInfo, Paint, PaintStyle,
            PathBuilder, PathEffect, PathFillType, Rect,
        };
        let w = (frame.viewport.width.max(1.0) as i32).min(4096);
        let h = (frame.viewport.height.max(1.0) as i32).min(4096);
        let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut surface = surfaces::raster(&info, None, None)?;
        let canvas = surface.canvas();
        canvas.clear(Color::new(frame.background_argb));

        for item in &scene.items {
            // Raster image blit if resolved
            if let Some(ref image_file) = item.image {
                if let Some((iw, ih, rgba)) = self.resolve_image(image_file) {
                    let img_info = ImageInfo::new(
                        (iw as i32, ih as i32),
                        ColorType::RGBA8888,
                        AlphaType::Unpremul,
                        None,
                    );
                    let data = Data::new_copy(&rgba);
                    if let Some(sk_img) =
                        skia_safe::images::raster_from_data(&img_info, data, (iw as usize) * 4)
                    {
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
                        canvas.draw_image_rect(sk_img, None, dst, &Paint::default());
                    }
                }
            }

            // Filled regions
            for region in &item.regions {
                let mut fill_paint = Paint::default();
                fill_paint.set_anti_alias(true);
                fill_paint.set_style(PaintStyle::Fill);
                fill_paint.set_color(Color::new(region.argb.unwrap_or(item.paint.argb)));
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

            let mut stroke_paint = Paint::default();
            stroke_paint.set_anti_alias(true);
            stroke_paint.set_color(Color::new(item.paint.argb));
            stroke_paint.set_style(if item.filled {
                PaintStyle::StrokeAndFill
            } else {
                PaintStyle::Stroke
            });
            stroke_paint.set_stroke_width(item.paint.lineweight.max(0.5) as f32);
            if let Some(ref pat) = item.paint.pattern {
                if !pat.dashes.is_empty() {
                    let zoom = frame.viewport.zoom.abs().max(1e-6);
                    let mut intervals: Vec<f32> = pat
                        .dashes
                        .iter()
                        .map(|&d| (d.abs() * zoom).max(0.5) as f32)
                        .collect();
                    if intervals.len() % 2 == 1 {
                        let dup = intervals.clone();
                        intervals.extend(dup);
                    }
                    if intervals.len() >= 2 {
                        if let Some(effect) =
                            PathEffect::dash(&intervals, (pat.phase * zoom) as f32)
                        {
                            stroke_paint.set_path_effect(effect);
                        }
                    }
                }
            }

            for c in item.contours.iter().chain(item.strokes.iter()) {
                if c.points.len() < 2 {
                    continue;
                }
                let mut builder = PathBuilder::new();
                add_skia_contour(&mut builder, c, frame);
                let path = builder.detach();
                canvas.draw_path(&path, &stroke_paint);
            }

            for group in &item.stroke_groups {
                let mut gp = stroke_paint.clone();
                if let Some(argb) = group.argb {
                    gp.set_color(Color::new(argb));
                }
                for c in &group.contours {
                    if c.points.len() < 2 {
                        continue;
                    }
                    let mut builder = PathBuilder::new();
                    add_skia_contour(&mut builder, c, frame);
                    let path = builder.detach();
                    canvas.draw_path(&path, &gp);
                }
            }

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
                    let mut text_paint = Paint::default();
                    text_paint.set_anti_alias(true);
                    text_paint.set_color(Color::new(run.style.argb.unwrap_or(item.paint.argb)));
                    let mut font = Font::default();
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
            } else if let Some(ref text) = item.text {
                let mut text_paint = Paint::default();
                text_paint.set_anti_alias(true);
                text_paint.set_color(Color::new(item.paint.argb));
                let font = Font::default();
                let origin = item.source_to_world.point(Vec3::ZERO);
                let s = frame.viewport.world_to_screen(origin);
                canvas.draw_str(text, (s.x as f32, s.y as f32), &font, &text_paint);
            }
        }

        let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
        let row_bytes = (w as usize) * 4;
        if surface.read_pixels(&info, &mut pixels, row_bytes, (0, 0)) {
            Some(pixels)
        } else {
            None
        }
    }

    fn rasterize_software_rgba8(&self, scene: &RenderScene, frame: &RenderFrame) -> Vec<u8> {
        let w = (frame.viewport.width.max(1.0) as usize).min(4096);
        let h = (frame.viewport.height.max(1.0) as usize).min(4096);
        let bg = unpack_argb_to_rgba(frame.background_argb);
        let mut pixels = vec![0u8; w * h * 4];
        for chunk in pixels.chunks_exact_mut(4) {
            chunk.copy_from_slice(&bg);
        }

        for item in &scene.items {
            // Blit resolved raster image into bounds if present
            if let Some(ref image_file) = item.image {
                if let Some((iw, ih, rgba)) = self.resolve_image(image_file) {
                    blit_image_rgba(&mut pixels, w, h, iw, ih, &rgba, item, frame);
                }
            }

            // Fill closed regions jointly across all contours so islands/holes are preserved
            for region in &item.regions {
                let fill_rgba = unpack_argb_to_rgba(region.argb.unwrap_or(item.paint.argb));
                fill_contours_rgba(&mut pixels, w, h, &region.contours, frame, fill_rgba);
            }

            let stroke_rgba = unpack_argb_to_rgba(item.paint.argb);
            let radius = ((item.paint.lineweight * 0.5).floor() as i32).clamp(0, 4);

            for c in item.contours.iter().chain(item.strokes.iter()) {
                if item.filled && c.closed {
                    fill_polygon_rgba(&mut pixels, w, h, c, frame, stroke_rgba);
                }
                let styled: Vec<RenderContour> = match &item.paint.pattern {
                    Some(pat) if !pat.dashes.is_empty() => pat.apply(c),
                    _ => vec![c.clone()],
                };
                for sc in &styled {
                    stroke_contour_rgba(&mut pixels, w, h, sc, frame, stroke_rgba, radius);
                }
            }

            for group in &item.stroke_groups {
                let g_rgba = unpack_argb_to_rgba(group.argb.unwrap_or(item.paint.argb));
                for c in &group.contours {
                    stroke_contour_rgba(&mut pixels, w, h, c, frame, g_rgba, radius);
                }
            }
        }
        pixels
    }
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

fn append_svg_path_contour(d: &mut String, c: &RenderContour, frame: &RenderFrame) {
    if c.points.len() < 2 {
        return;
    }
    for (idx, &p) in c.points.iter().enumerate() {
        let s = frame.viewport.world_to_screen(p);
        if idx == 0 {
            d.push_str(&format!("M{:.2},{:.2}", s.x, s.y));
        } else {
            d.push_str(&format!(" L{:.2},{:.2}", s.x, s.y));
        }
    }
    if c.closed {
        d.push_str(" Z ");
    } else {
        d.push(' ');
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn unpack_argb_to_rgba(argb: u32) -> [u8; 4] {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    [r, g, b, a]
}

fn stroke_contour_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    c: &RenderContour,
    frame: &RenderFrame,
    rgba: [u8; 4],
    radius: i32,
) {
    for seg in c.points.windows(2) {
        let s0 = frame.viewport.world_to_screen(seg[0]);
        let s1 = frame.viewport.world_to_screen(seg[1]);
        draw_line_rgba(
            pixels,
            w,
            h,
            s0.x.round() as i32,
            s0.y.round() as i32,
            s1.x.round() as i32,
            s1.y.round() as i32,
            rgba,
            radius,
        );
    }
    if c.closed && c.points.len() >= 3 {
        let s0 = frame.viewport.world_to_screen(*c.points.last().unwrap());
        let s1 = frame.viewport.world_to_screen(c.points[0]);
        draw_line_rgba(
            pixels,
            w,
            h,
            s0.x.round() as i32,
            s0.y.round() as i32,
            s1.x.round() as i32,
            s1.y.round() as i32,
            rgba,
            radius,
        );
    }
}

#[inline]
fn blend_pixel_rgba(pixels: &mut [u8], idx: usize, rgba: [u8; 4]) {
    if idx + 4 > pixels.len() {
        return;
    }
    let a = rgba[3] as u32;
    if a == 255 {
        pixels[idx..idx + 4].copy_from_slice(&rgba);
    } else if a > 0 {
        let inv = 255 - a;
        pixels[idx] = ((rgba[0] as u32 * a + pixels[idx] as u32 * inv) / 255) as u8;
        pixels[idx + 1] = ((rgba[1] as u32 * a + pixels[idx + 1] as u32 * inv) / 255) as u8;
        pixels[idx + 2] = ((rgba[2] as u32 * a + pixels[idx + 2] as u32 * inv) / 255) as u8;
        pixels[idx + 3] = 255;
    }
}

fn fill_polygon_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    contour: &RenderContour,
    frame: &RenderFrame,
    rgba: [u8; 4],
) {
    fill_contours_rgba(pixels, w, h, std::slice::from_ref(contour), frame, rgba);
}

fn fill_contours_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    contours: &[RenderContour],
    frame: &RenderFrame,
    rgba: [u8; 4],
) {
    let loops: Vec<Vec<(f64, f64)>> = contours
        .iter()
        .filter(|c| c.points.len() >= 3)
        .map(|c| {
            c.points
                .iter()
                .map(|&p| {
                    let s = frame.viewport.world_to_screen(p);
                    (s.x, s.y)
                })
                .collect()
        })
        .collect();
    if loops.is_empty() {
        return;
    }
    let mut min_yf = f64::INFINITY;
    let mut max_yf = f64::NEG_INFINITY;
    for l in &loops {
        for &(_, y) in l {
            min_yf = min_yf.min(y);
            max_yf = max_yf.max(y);
        }
    }
    let min_y = min_yf.floor().max(0.0) as usize;
    let max_y = max_yf.ceil().min((h.saturating_sub(1)) as f64) as usize;
    if min_y > max_y {
        return;
    }

    let mut xs = Vec::new();
    for y in min_y..=max_y {
        let fy = y as f64 + 0.5;
        xs.clear();
        for screen in &loops {
            let n = screen.len();
            for i in 0..n {
                let (x0, y0) = screen[i];
                let (x1, y1) = screen[(i + 1) % n];
                if (y0 <= fy && y1 > fy) || (y1 <= fy && y0 > fy) {
                    let t = (fy - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0));
                }
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks_exact(2) {
            let x_start = pair[0].floor().max(0.0) as usize;
            let x_end = pair[1].ceil().min((w.saturating_sub(1)) as f64) as usize;
            for x in x_start..=x_end {
                let idx = (y * w + x) * 4;
                blend_pixel_rgba(pixels, idx, rgba);
            }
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
) {
    if iw == 0 || ih == 0 || src.len() < (iw as usize) * (ih as usize) * 4 || item.bounds.is_empty()
    {
        return;
    }
    let p0 = frame
        .viewport
        .world_to_screen(Vec3::xy(item.bounds.min_x, item.bounds.max_y));
    let p1 = frame
        .viewport
        .world_to_screen(Vec3::xy(item.bounds.max_x, item.bounds.min_y));
    let min_x = p0.x.min(p1.x).floor().max(0.0) as usize;
    let max_x = p0.x.max(p1.x).ceil().min(w as f64) as usize;
    let min_y = p0.y.min(p1.y).floor().max(0.0) as usize;
    let max_y = p0.y.max(p1.y).ceil().min(h as f64) as usize;
    let dst_w = max_x.saturating_sub(min_x).max(1);
    let dst_h = max_y.saturating_sub(min_y).max(1);

    for y in min_y..max_y {
        let sy = ((y - min_y) * (ih as usize) / dst_h).min((ih - 1) as usize);
        for x in min_x..max_x {
            let sx = ((x - min_x) * (iw as usize) / dst_w).min((iw - 1) as usize);
            let s_idx = (sy * (iw as usize) + sx) * 4;
            let d_idx = (y * w + x) * 4;
            if s_idx + 4 <= src.len() && d_idx + 4 <= pixels.len() {
                pixels[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_rgba(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    rgba: [u8; 4],
    radius: i32,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..=(dx + dy.abs()).min(16_384) {
        for oy in -radius..=radius {
            for ox in -radius..=radius {
                let px = x0 + ox;
                let py = y0 + oy;
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let idx = ((py as usize) * w + (px as usize)) * 4;
                    pixels[idx..idx + 4].copy_from_slice(&rgba);
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

impl IRenderBackend for SkiaRenderBackend {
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
