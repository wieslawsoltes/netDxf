#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadFillRule, CadGradient, CadScene, CurveSampler, SamplingOptions};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SvgImageData {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

impl SvgImageData {
    pub fn content_type(&self) -> &str {
        &self.mime_type
    }

    pub fn data(&self) -> &[u8] {
        &self.bytes
    }
}

pub trait ISvgImageResolver: Send + Sync {
    fn resolve(&self, file_name: &str) -> Option<SvgImageData>;
}

/// Pure Rust SVG render backend (`SvgRenderBackend`).
#[derive(Debug, Default)]
pub struct SvgRenderBackend;

impl SvgRenderBackend {
    pub fn color(argb: u32) -> String {
        format!("#{:06x}", argb & 0x00FF_FFFF)
    }

    pub fn attribute(name: &str, value: &str) -> String {
        let escaped = value
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!("{name}=\"{escaped}\"")
    }

    pub fn id(prefix: &str, index: usize) -> String {
        format!("{prefix}-{index}")
    }

    pub fn path(d: &str, stroke_argb: u32, stroke_width: f64, fill: Option<&str>) -> String {
        let fill_str = fill.unwrap_or("none");
        format!(
            "<path d=\"{d}\" fill=\"{fill_str}\" stroke=\"{}\" stroke-width=\"{stroke_width:.2}\"/>",
            Self::color(stroke_argb)
        )
    }

    pub fn text(x: f64, y: f64, content: &str, font_size: f64, argb: u32) -> String {
        let escaped = content
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            "<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{font_size:.2}\" fill=\"{}\">{escaped}</text>",
            Self::color(argb)
        )
    }

    pub fn image(x: f64, y: f64, width: f64, height: f64, href: &str) -> String {
        format!(
            "<image x=\"{x:.2}\" y=\"{y:.2}\" width=\"{width:.2}\" height=\"{height:.2}\" {}/>",
            Self::attribute("href", href)
        )
    }

    pub fn gradient(id: &str, start_argb: u32, end_argb: u32) -> String {
        format!(
            "<linearGradient id=\"{id}\"><stop offset=\"0%\" stop-color=\"{}\"/><stop offset=\"100%\" stop-color=\"{}\"/></linearGradient>",
            Self::color(start_argb),
            Self::color(end_argb)
        )
    }

    pub fn render_svg_string(&self, scene: &RenderScene, frame: &RenderFrame) -> String {
        self.render_svg_string_with_resolver(scene, frame, None)
    }

    pub fn render_svg_string_with_resolver(
        &self,
        scene: &RenderScene,
        frame: &RenderFrame,
        image_resolver: Option<&dyn ISvgImageResolver>,
    ) -> String {
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
            frame.viewport.width, frame.viewport.height, frame.viewport.width, frame.viewport.height
        );
        let bg = frame.background_argb & 0x00FF_FFFF;
        let bg_r = (((frame.background_argb >> 16) & 0xFF) as f64) / 255.0;
        let bg_g = (((frame.background_argb >> 8) & 0xFF) as f64) / 255.0;
        let bg_b = ((frame.background_argb & 0xFF) as f64) / 255.0;
        let mut defs = String::new();
        let mut body = String::new();
        let mut clip_idx = 0usize;
        let mut grad_idx = 0usize;
        let mut filter_idx = 0usize;
        for item in &scene.items {
            let rgb = item.paint.argb & 0x00FF_FFFF;
            let alpha = ((item.paint.argb >> 24) & 0xFF) as f64 / 255.0;
            let opacity_attr = if alpha < 0.995 {
                format!(" opacity=\"{alpha:.3}\"")
            } else {
                String::new()
            };
            let sw = (item.paint.lineweight * 96.0 / 25.4).max(1.0);

            let layer_escaped = item
                .layer
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let mut active_clips: Vec<&RenderClip> = item
                .clips
                .iter()
                .filter(|c| c.polygon.len() >= 3)
                .collect();
            if active_clips.is_empty() {
                if let Some(ref c) = item.clip {
                    if c.polygon.len() >= 3 {
                        active_clips.push(c);
                    }
                }
            }
            let mut open_clip_groups = 0usize;
            for clip in &active_clips {
                clip_idx += 1;
                if clip.inverted {
                    let mut d = format!(
                        "M0,0 L{:.2},0 L{:.2},{:.2} L0,{:.2} Z ",
                        frame.viewport.width,
                        frame.viewport.width,
                        frame.viewport.height,
                        frame.viewport.height
                    );
                    for (i, &p) in clip.polygon.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            d.push_str(&format!("M{:.2},{:.2}", s.x, s.y));
                        } else {
                            d.push_str(&format!(" L{:.2},{:.2}", s.x, s.y));
                        }
                    }
                    d.push_str(" Z");
                    defs.push_str(&format!(
                        "    <clipPath id=\"vpclip{clip_idx}\"><path d=\"{d}\" clip-rule=\"evenodd\"/></clipPath>\n"
                    ));
                } else {
                    let mut pts = String::new();
                    for (i, &p) in clip.polygon.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i > 0 {
                            pts.push(' ');
                        }
                        pts.push_str(&format!("{:.2},{:.2}", s.x, s.y));
                    }
                    defs.push_str(&format!(
                        "    <clipPath id=\"vpclip{clip_idx}\"><polygon points=\"{pts}\"/></clipPath>\n"
                    ));
                }
                body.push_str(&format!("  <g clip-path=\"url(#vpclip{clip_idx})\">\n"));
                open_clip_groups += 1;
            }
            body.push_str(&format!("  <g data-layer=\"{layer_escaped}\">\n"));

            // Raster image / OLE preview quad with affine matrix transform, optional inverted clip,
            // <feColorMatrix> brightness/contrast/fade filter, and optional ISvgImageResolver data URI
            if let Some(ref img) = item.cad_image {
                if img.visible && img.corners.len() >= 4 && !img.file_name.is_empty() {
                    let s0 = frame.viewport.world_to_screen(img.corners[0]);
                    let s1 = frame.viewport.world_to_screen(img.corners[1]);
                    let s2 = frame.viewport.world_to_screen(img.corners[2]);
                    let s3 = frame.viewport.world_to_screen(img.corners[3]);
                    // Map unit image rect (0,0)-(1,1) where (0,0) = top-left (corner[3]),
                    // +X = corner[1]-corner[0], +Y = corner[0]-corner[3].
                    let m11 = s1.x - s0.x;
                    let m12 = s1.y - s0.y;
                    let m21 = s0.x - s3.x;
                    let m22 = s0.y - s3.y;
                    let tx = s3.x;
                    let ty = s3.y;

                    let resolved_href = image_resolver
                        .and_then(|r| r.resolve(&img.file_name))
                        .filter(|d| !d.bytes.is_empty() && !d.mime_type.is_empty())
                        .map(|d| format!("data:{};base64,{}", d.mime_type, encode_base64(&d.bytes)));
                    let href_str = resolved_href.as_deref().unwrap_or(&img.file_name);

                    let filter_attr = if img.brightness != 50 || img.contrast != 50 || img.fade != 0
                    {
                        filter_idx += 1;
                        let fid = format!("imgflt{filter_idx}");
                        let contrast = (f64::from(img.contrast.clamp(0, 100)) / 50.0).clamp(0.0, 2.0);
                        let fade = f64::from(img.fade.clamp(0, 100)) / 100.0;
                        let bright = (f64::from(img.brightness.clamp(0, 100)) - 50.0) / 100.0;
                        let gain = contrast * (1.0 - fade);
                        let offset = (0.5 * (1.0 - contrast) + bright) * (1.0 - fade);
                        let mr = offset + fade * bg_r;
                        let mg = offset + fade * bg_g;
                        let mb = offset + fade * bg_b;
                        defs.push_str(&format!(
                            "    <filter id=\"{fid}\" color-interpolation-filters=\"sRGB\"><feColorMatrix type=\"matrix\" values=\"{gain:.4} 0 0 0 {mr:.4} 0 {gain:.4} 0 0 {mg:.4} 0 0 {gain:.4} 0 {mb:.4} 0 0 0 1 0\"/></filter>\n"
                        ));
                        format!(" filter=\"url(#{fid})\"")
                    } else {
                        String::new()
                    };

                    let img_clip_attr = if img.clip_polygon.len() >= 3 {
                        clip_idx += 1;
                        if img.clip_outside {
                            let mut d = format!(
                                "M{:.2},{:.2} L{:.2},{:.2} L{:.2},{:.2} L{:.2},{:.2} Z ",
                                s0.x, s0.y, s1.x, s1.y, s2.x, s2.y, s3.x, s3.y
                            );
                            for (i, &p) in img.clip_polygon.iter().enumerate() {
                                let sp = frame.viewport.world_to_screen(p);
                                if i == 0 {
                                    d.push_str(&format!("M{:.2},{:.2}", sp.x, sp.y));
                                } else {
                                    d.push_str(&format!(" L{:.2},{:.2}", sp.x, sp.y));
                                }
                            }
                            d.push_str(" Z");
                            defs.push_str(&format!(
                                "    <clipPath id=\"imgclip{clip_idx}\"><path d=\"{d}\" clip-rule=\"evenodd\"/></clipPath>\n"
                            ));
                        } else {
                            let mut pts = String::new();
                            for (i, &p) in img.clip_polygon.iter().enumerate() {
                                let sp = frame.viewport.world_to_screen(p);
                                if i > 0 {
                                    pts.push(' ');
                                }
                                pts.push_str(&format!("{:.2},{:.2}", sp.x, sp.y));
                            }
                            defs.push_str(&format!(
                                "    <clipPath id=\"imgclip{clip_idx}\"><polygon points=\"{pts}\"/></clipPath>\n"
                            ));
                        }
                        format!(" clip-path=\"url(#imgclip{clip_idx})\"")
                    } else {
                        String::new()
                    };
                    body.push_str(&format!(
                        "  <g{img_clip_attr}><image x=\"0\" y=\"0\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" {} transform=\"matrix({m11:.4} {m12:.4} {m21:.4} {m22:.4} {tx:.2} {ty:.2})\"{filter_attr}/></g>\n",
                        Self::attribute("href", href_str)
                    ));
                }
            }

            for region in &item.regions {
                let mut d = String::new();
                for c in &region.contours {
                    if c.points.is_empty() {
                        continue;
                    }
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            d.push_str(&format!("M{:.2},{:.2}", s.x, s.y));
                        } else {
                            d.push_str(&format!(" L{:.2},{:.2}", s.x, s.y));
                        }
                    }
                    d.push_str(" Z ");
                }
                if !d.is_empty() {
                    let rule = match region.fill_rule {
                        CadFillRule::EvenOdd => "evenodd",
                        CadFillRule::NonZero => "nonzero",
                    };
                    if let Some(ref grad) = region.gradient {
                        grad_idx += 1;
                        let gid = format!("cadgrad{grad_idx}");
                        let item_a = ((item.paint.argb >> 24) & 0xFF) as u8;
                        let plan = GradientPlan::from_cad_gradient(
                            grad,
                            if item_a == 0 { 255 } else { item_a },
                        );
                        let origin = frame.viewport.world_to_screen(grad.frame.translation);
                        let sc = frame.viewport.zoom;
                        let a = grad.frame.x.x * sc;
                        let b = -grad.frame.x.y * sc;
                        let c = grad.frame.y.x * sc;
                        let d_m = -grad.frame.y.y * sc;
                        let mut stops = String::new();
                        for (&col, &pos) in plan.colors.iter().zip(plan.positions.iter()) {
                            let ca = ((col >> 24) & 0xFF) as f64 / 255.0;
                            let op = if ca < 0.995 {
                                format!(" stop-opacity=\"{ca:.3}\"")
                            } else {
                                String::new()
                            };
                            stops.push_str(&format!(
                                "<stop offset=\"{:.2}%\" stop-color=\"#{:06x}\"{op}/>",
                                pos * 100.0,
                                col & 0x00FF_FFFF
                            ));
                        }
                        if plan.radial {
                            defs.push_str(&format!(
                                "    <radialGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" cx=\"{:.4}\" cy=\"{:.4}\" r=\"{:.4}\" gradientTransform=\"matrix({a:.4} {b:.4} {c:.4} {d_m:.4} {:.4} {:.4})\">{stops}</radialGradient>\n",
                                plan.start.x, plan.start.y, plan.radius.max(1e-6), origin.x, origin.y
                            ));
                        } else {
                            defs.push_str(&format!(
                                "    <linearGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.4}\" y1=\"{:.4}\" x2=\"{:.4}\" y2=\"{:.4}\" gradientTransform=\"matrix({a:.4} {b:.4} {c:.4} {d_m:.4} {:.4} {:.4})\">{stops}</linearGradient>\n",
                                plan.start.x, plan.start.y, plan.end.x, plan.end.y, origin.x, origin.y
                            ));
                        }
                        body.push_str(&format!(
                            "  <path d=\"{}\" fill=\"url(#{gid})\" fill-rule=\"{rule}\" stroke=\"none\"/>\n",
                            d.trim_end()
                        ));
                    } else {
                        let fill_argb = region.argb.unwrap_or(item.paint.argb);
                        let fill_rgb = fill_argb & 0x00FF_FFFF;
                        let fill_alpha = ((fill_argb >> 24) & 0xFF) as f64 / 255.0;
                        let fill_op = if fill_alpha < 0.995 {
                            format!(" fill-opacity=\"{fill_alpha:.3}\"")
                        } else {
                            String::new()
                        };
                        body.push_str(&format!(
                            "  <path d=\"{}\" fill=\"#{fill_rgb:06x}\"{fill_op} fill-rule=\"{rule}\" stroke=\"none\"/>\n",
                            d.trim_end()
                        ));
                    }
                }
            }

            let raw_contours: Vec<RenderContour> = item
                .contours
                .iter()
                .chain(item.strokes.iter())
                .cloned()
                .collect();
            let simple_dash_attr = item
                .paint
                .pattern
                .as_ref()
                .filter(|p| {
                    !p.dashes.is_empty()
                        && !item.filled
                        && p.dashes[0] > 0.0
                        && p.dashes.iter().all(|&d| d.abs() > 1e-6)
                        && (p.dashes.iter().all(|&d| d > 0.0)
                            || p.dashes.windows(2).all(|w| (w[0] > 0.0) != (w[1] > 0.0)))
                })
                .map(|p| {
                    let zoom = frame.viewport.zoom.abs().max(1e-6);
                    let list: Vec<String> = p
                        .dashes
                        .iter()
                        .map(|d| format!("{:.2}", (d.abs() * zoom).max(0.5)))
                        .collect();
                    format!(" stroke-dasharray=\"{}\"", list.join(","))
                });
            let (draw_contours, dash_attr) = if let Some(attr) = simple_dash_attr {
                (raw_contours, attr)
            } else if let Some(ref pat) = item.paint.pattern {
                if !pat.dashes.is_empty() && !item.filled {
                    (pat.get_contours(&raw_contours), String::new())
                } else {
                    (raw_contours, String::new())
                }
            } else {
                (raw_contours, String::new())
            };

            for c in &draw_contours {
                if c.points.is_empty() {
                    continue;
                }
                let mut d = String::new();
                for (i, &p) in c.points.iter().enumerate() {
                    let s = frame.viewport.world_to_screen(p);
                    if i == 0 {
                        d.push_str(&format!("M{:.2},{:.2}", s.x, s.y));
                    } else {
                        d.push_str(&format!(" L{:.2},{:.2}", s.x, s.y));
                    }
                }
                if c.closed {
                    d.push_str(" Z");
                }
                let fill = if item.filled && c.closed {
                    format!("#{rgb:06x}")
                } else {
                    "none".to_string()
                };
                body.push_str(&format!(
                    "  <path d=\"{d}\" fill=\"{fill}\" stroke=\"#{rgb:06x}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\"{dash_attr}{opacity_attr}/>\n"
                ));
            }

            for group in &item.stroke_groups {
                let g_argb = group.argb.unwrap_or(item.paint.argb);
                let g_rgb = g_argb & 0x00FF_FFFF;
                for c in &group.contours {
                    if c.points.is_empty() {
                        continue;
                    }
                    let mut d = String::new();
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            d.push_str(&format!("M{:.2},{:.2}", s.x, s.y));
                        } else {
                            d.push_str(&format!(" L{:.2},{:.2}", s.x, s.y));
                        }
                    }
                    if c.closed {
                        d.push_str(" Z");
                    }
                    body.push_str(&format!(
                        "  <path d=\"{d}\" fill=\"none\" stroke=\"#{g_rgb:06x}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\"{opacity_attr}/>\n"
                    ));
                }
            }

            if let (Some(ct), Some(layout)) = (&item.cad_text, &item.text_layout) {
                let x_len = ct.x_axis.length().max(1e-6);
                let y_len = ct.y_axis.length().max(1e-6);
                let ux_x = ct.x_axis.x / x_len;
                let ux_y = -ct.x_axis.y / x_len;
                let uy_x = -ct.y_axis.x / y_len;
                let uy_y = ct.y_axis.y / y_len;
                let x_to_y = x_len / y_len;
                for run in &layout.runs {
                    if run.text.is_empty() {
                        continue;
                    }
                    let world_pt = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
                    let s = frame.viewport.world_to_screen(world_pt);
                    let font_size = (run.style.height * y_len * frame.viewport.zoom)
                        .clamp(1.0, 256.0);
                    let r_rgb = run.style.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                    let escaped = run
                        .text
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    let fam = if run.style.font_family.is_empty() {
                        "sans-serif"
                    } else {
                        run.style.font_family.as_str()
                    };
                    let fam_esc = fam
                        .replace('&', "&amp;")
                        .replace('"', "&quot;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    let weight_attr = if run.style.bold { " font-weight=\"bold\"" } else { "" };
                    let style_attr = if run.style.italic { " font-style=\"italic\"" } else { "" };
                    let wf = if run.style.width_factor.is_finite() && run.style.width_factor > 0.05 {
                        run.style.width_factor
                    } else {
                        1.0
                    };
                    let shear = -run.style.oblique_degrees.clamp(-85.0, 85.0).to_radians().tan();
                    let sx = wf * x_to_y;
                    let m11 = sx * ux_x;
                    let m12 = sx * ux_y;
                    let m21 = shear * ux_x + uy_x;
                    let m22 = shear * ux_y + uy_y;
                    let is_id = (m11 - 1.0).abs() <= 1e-3
                        && m12.abs() <= 1e-3
                        && m21.abs() <= 1e-3
                        && (m22 - 1.0).abs() <= 1e-3;
                    if is_id {
                        body.push_str(&format!(
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"{fam_esc}\"{weight_attr}{style_attr}{opacity_attr}>{escaped}</text>\n",
                            s.x, s.y
                        ));
                    } else {
                        body.push_str(&format!(
                            "  <text x=\"0\" y=\"0\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"{fam_esc}\"{weight_attr}{style_attr}{opacity_attr} transform=\"matrix({m11:.4} {m12:.4} {m21:.4} {m22:.4} {:.2} {:.2})\">{escaped}</text>\n",
                            s.x, s.y
                        ));
                    }
                }
                for rule in &layout.rules {
                    let wa = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
                    let wb = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
                    let sa = frame.viewport.world_to_screen(wa);
                    let sb = frame.viewport.world_to_screen(wb);
                    let r_rgb = rule.color.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                    let rw = (rule.thickness * ct.y_axis.length() * frame.viewport.zoom).clamp(0.7, 6.0);
                    body.push_str(&format!(
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{r_rgb:06x}\" stroke-width=\"{rw:.2}\"{opacity_attr}/>\n",
                        sa.x, sa.y, sb.x, sb.y
                    ));
                }
            } else if let Some(ref text) = item.text {
                if !text.is_empty() {
                    let origin = if !item.bounds.is_empty() {
                        Vec3::xy(item.bounds.min_x, item.bounds.min_y)
                    } else {
                        item.source_to_world.point(Vec3::ZERO)
                    };
                    let s = frame.viewport.world_to_screen(origin);
                    let font_size = (frame.viewport.zoom * 2.5).clamp(2.0, 48.0);
                    let escaped = text
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    body.push_str(&format!(
                        "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{rgb:06x}\" font-size=\"{font_size:.1}\"{opacity_attr}>{escaped}</text>\n",
                        s.x, s.y
                    ));
                }
            }

            body.push_str("  </g>\n");
            for _ in 0..open_clip_groups {
                body.push_str("  </g>\n");
            }
        }
        if !defs.is_empty() {
            svg.push_str("  <defs>\n");
            svg.push_str(&defs);
            svg.push_str("  </defs>\n");
        }
        svg.push_str(&format!(
            "  <rect width=\"100%\" height=\"100%\" fill=\"#{bg:06x}\"/>\n"
        ));
        svg.push_str(&body);
        svg.push_str("</svg>\n");
        svg
    }
}

impl IRenderBackend for SvgRenderBackend {
    fn render(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<RenderImage, String> {
        let svg = self.render_svg_string(scene, frame);
        Ok(RenderImage {
            width: frame.viewport.width.max(1.0) as u32,
            height: frame.viewport.height.max(1.0) as u32,
            format: "image/svg+xml".into(),
            bytes: svg.into_bytes(),
        })
    }
}

/// SVG render backend bound to an [`ISvgImageResolver`] for embedding raster images as data URIs.
pub struct ResolvedSvgRenderBackend {
    resolver: std::sync::Arc<dyn ISvgImageResolver>,
}

impl ResolvedSvgRenderBackend {
    pub fn new(resolver: std::sync::Arc<dyn ISvgImageResolver>) -> Self {
        Self { resolver }
    }

    pub fn render_svg_string(&self, scene: &RenderScene, frame: &RenderFrame) -> String {
        SvgRenderBackend.render_svg_string_with_resolver(scene, frame, Some(self.resolver.as_ref()))
    }
}

impl IRenderBackend for ResolvedSvgRenderBackend {
    fn render(&self, scene: &RenderScene, frame: &RenderFrame) -> Result<RenderImage, String> {
        let svg = self.render_svg_string(scene, frame);
        Ok(RenderImage {
            width: frame.viewport.width.max(1.0) as u32,
            height: frame.viewport.height.max(1.0) as u32,
            format: "image/svg+xml".into(),
            bytes: svg.into_bytes(),
        })
    }
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

