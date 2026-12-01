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
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
            frame.viewport.width, frame.viewport.height, frame.viewport.width, frame.viewport.height
        );
        let bg = frame.background_argb & 0x00FF_FFFF;
        let mut defs = String::new();
        let mut body = String::new();
        let mut clip_idx = 0usize;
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
            let active_clip = item.clips.first().or(item.clip.as_ref());
            let clip_attr = if let Some(clip) = active_clip {
                if clip.polygon.len() >= 3 {
                    clip_idx += 1;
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
                    format!(" clip-path=\"url(#vpclip{clip_idx})\"")
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            body.push_str(&format!(
                "  <g data-layer=\"{layer_escaped}\"{clip_attr}>\n"
            ));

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
                    let fill_argb = region.argb.unwrap_or(item.paint.argb);
                    let fill_rgb = fill_argb & 0x00FF_FFFF;
                    let fill_alpha = ((fill_argb >> 24) & 0xFF) as f64 / 255.0;
                    let fill_op = if fill_alpha < 0.995 {
                        format!(" fill-opacity=\"{fill_alpha:.3}\"")
                    } else {
                        String::new()
                    };
                    let rule = match region.fill_rule {
                        CadFillRule::EvenOdd => "evenodd",
                        CadFillRule::NonZero => "nonzero",
                    };
                    body.push_str(&format!(
                        "  <path d=\"{}\" fill=\"#{fill_rgb:06x}\"{fill_op} fill-rule=\"{rule}\" stroke=\"none\"/>\n",
                        d.trim_end()
                    ));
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
                let angle_deg = (-ct.x_axis.y).atan2(ct.x_axis.x).to_degrees();
                for run in &layout.runs {
                    if run.text.is_empty() {
                        continue;
                    }
                    let world_pt = ct.origin + ct.x_axis * run.x + ct.y_axis * run.y;
                    let s = frame.viewport.world_to_screen(world_pt);
                    let font_size = (run.style.height * ct.y_axis.length() * frame.viewport.zoom)
                        .clamp(1.0, 256.0);
                    let r_rgb = run.style.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                    let escaped = run
                        .text
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    if angle_deg.abs() > 0.05 {
                        body.push_str(&format!(
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"sans-serif\"{opacity_attr} transform=\"rotate({angle_deg:.2},{:.2},{:.2})\">{escaped}</text>\n",
                            s.x, s.y, s.x, s.y
                        ));
                    } else {
                        body.push_str(&format!(
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"sans-serif\"{opacity_attr}>{escaped}</text>\n",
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

