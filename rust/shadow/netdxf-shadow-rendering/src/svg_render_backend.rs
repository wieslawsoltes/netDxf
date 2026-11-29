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
        svg.push_str(&format!(
            "  <rect width=\"100%\" height=\"100%\" fill=\"#{bg:06x}\"/>\n"
        ));
        for item in &scene.items {
            let rgb = item.paint.argb & 0x00FF_FFFF;
            let sw = item.paint.lineweight.max(0.5);
            let dash_attr = item
                .paint
                .pattern
                .as_ref()
                .filter(|p| !p.dashes.is_empty())
                .map(|p| {
                    let zoom = frame.viewport.zoom.abs().max(1e-6);
                    let list: Vec<String> = p
                        .dashes
                        .iter()
                        .map(|d| format!("{:.2}", (d.abs() * zoom).max(0.5)))
                        .collect();
                    format!(" stroke-dasharray=\"{}\"", list.join(","))
                })
                .unwrap_or_default();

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
                    let fill_rgb = region.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
                    let rule = match region.fill_rule {
                        CadFillRule::EvenOdd => "evenodd",
                        CadFillRule::NonZero => "nonzero",
                    };
                    svg.push_str(&format!(
                        "  <path d=\"{}\" fill=\"#{fill_rgb:06x}\" fill-rule=\"{rule}\" stroke=\"none\"/>\n",
                        d.trim_end()
                    ));
                }
            }

            for c in item.contours.iter().chain(item.strokes.iter()) {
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
                svg.push_str(&format!(
                    "  <path d=\"{d}\" fill=\"{fill}\" stroke=\"#{rgb:06x}\" stroke-width=\"{sw:.2}\"{dash_attr}/>\n"
                ));
            }

            for group in &item.stroke_groups {
                let g_rgb = group.argb.unwrap_or(item.paint.argb) & 0x00FF_FFFF;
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
                    svg.push_str(&format!(
                        "  <path d=\"{d}\" fill=\"none\" stroke=\"#{g_rgb:06x}\" stroke-width=\"{sw:.2}\"/>\n"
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
                        svg.push_str(&format!(
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"sans-serif\" transform=\"rotate({angle_deg:.2},{:.2},{:.2})\">{escaped}</text>\n",
                            s.x, s.y, s.x, s.y
                        ));
                    } else {
                        svg.push_str(&format!(
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"sans-serif\">{escaped}</text>\n",
                            s.x, s.y
                        ));
                    }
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
                    svg.push_str(&format!(
                        "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{rgb:06x}\" font-size=\"{font_size:.1}\">{escaped}</text>\n",
                        s.x, s.y
                    ));
                }
            }
        }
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

