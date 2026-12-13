#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadFillRule, CadGradient, CadScene, CurveSampler, SamplingOptions};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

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
        let escaped = escape_xml_text(value, true);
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
        let escaped = escape_xml_text(content, false);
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
        let mut svg = String::with_capacity(4096);
        let _ = writeln!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
            frame.viewport.width, frame.viewport.height, frame.viewport.width, frame.viewport.height
        );
        let bg_argb = if frame.background_argb != 0 {
            frame.background_argb
        } else {
            frame.background
        };
        let bg = bg_argb & 0x00FF_FFFF;
        let bg_r = (((bg_argb >> 16) & 0xFF) as f64) / 255.0;
        let bg_g = (((bg_argb >> 8) & 0xFF) as f64) / 255.0;
        let bg_b = ((bg_argb & 0xFF) as f64) / 255.0;

        let selection: HashSet<&str> = frame.selection.iter().map(String::as_str).collect();
        let selection_argb = if frame.selection_color != 0 {
            frame.selection_color
        } else {
            0xFF38_BDF8
        };

        let cull_bounds = if frame.viewport.width > 0.0
            && frame.viewport.height > 0.0
            && frame.viewport.zoom.is_finite()
            && frame.viewport.zoom > 0.0
        {
            let wb = frame.viewport.world_bounds();
            let pad = (16.0 / frame.viewport.zoom).max(1e-3);
            Some(Bounds2::new(
                wb.min_x - pad,
                wb.min_y - pad,
                wb.max_x + pad,
                wb.max_y + pad,
            ))
        } else {
            None
        };

        let mut defs = String::new();
        let mut body = String::with_capacity(scene.items.len() * 128);
        let mut clip_cache: HashMap<String, String> = HashMap::new();
        let mut grad_idx = 0usize;
        let mut filter_idx = 0usize;
        let mut path_buf = String::with_capacity(256);

        fn ensure_svg_clip(
            defs: &mut String,
            clip_cache: &mut HashMap<String, String>,
            viewport: &Viewport,
            clip: &RenderClip,
            prefix: &str,
        ) -> Option<String> {
            let contours: Vec<RenderContour> = clip
                .contours()
                .into_iter()
                .filter(|c| c.points.len() >= 3)
                .collect();
            if contours.is_empty() {
                return None;
            }
            let use_evenodd_path = clip.inverted || contours.len() > 1;
            let total_pts: usize = contours.iter().map(|c| c.points.len()).sum();
            let mut key = String::with_capacity(total_pts * 16 + 48);
            if use_evenodd_path {
                key.push_str(if clip.inverted { "I|" } else { "M|" });
                if clip.inverted {
                    let _ = write!(
                        key,
                        "M0,0 L{:.2},0 L{:.2},{:.2} L0,{:.2} Z ",
                        viewport.width, viewport.width, viewport.height, viewport.height
                    );
                }
                for (ci, c) in contours.iter().enumerate() {
                    if ci > 0 {
                        key.push(' ');
                    }
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = viewport.world_to_screen(p);
                        if i == 0 {
                            let _ = write!(key, "M{:.2},{:.2}", s.x, s.y);
                        } else {
                            let _ = write!(key, " L{:.2},{:.2}", s.x, s.y);
                        }
                    }
                    key.push_str(" Z");
                }
            } else if let Some(first) = contours.first() {
                key.push_str("N|");
                for (i, &p) in first.points.iter().enumerate() {
                    let s = viewport.world_to_screen(p);
                    if i > 0 {
                        key.push(' ');
                    }
                    let _ = write!(key, "{:.2},{:.2}", s.x, s.y);
                }
            }
            let payload = key.get(2..)?;
            if payload.is_empty() {
                return None;
            }
            if let Some(existing_id) = clip_cache.get(&key) {
                return Some(existing_id.clone());
            }
            let next_num = clip_cache.len() + 1;
            let id = format!("{prefix}{next_num}");
            if use_evenodd_path {
                let _ = writeln!(
                    defs,
                    "    <clipPath id=\"{id}\"><path d=\"{payload}\" clip-rule=\"evenodd\"/></clipPath>"
                );
            } else {
                let _ = writeln!(
                    defs,
                    "    <clipPath id=\"{id}\"><polygon points=\"{payload}\"/></clipPath>"
                );
            }
            clip_cache.insert(key, id.clone());
            Some(id)
        }

        for item in &scene.items {
            if let Some(cb) = cull_bounds {
                if !item.bounds.is_empty() && !item.bounds.intersects(cb) {
                    continue;
                }
            }

            let selected = !selection.is_empty() && selection.contains(item.key.as_str());
            let effective_argb = if selected {
                selection_argb
            } else {
                item.paint.argb
            };
            let rgb = effective_argb & 0x00FF_FFFF;
            let alpha = ((effective_argb >> 24) & 0xFF) as f64 / 255.0;
            let opacity_attr = if alpha < 0.995 {
                format!(" opacity=\"{alpha:.3}\"")
            } else {
                String::new()
            };
            let sw = (item.paint.lineweight * 96.0 / 25.4).max(1.0);

            let layer_escaped = escape_xml_text(&item.layer, true);
            let mut active_clips: Vec<&RenderClip> = item
                .clips
                .iter()
                .filter(|c| c.has_polygon_geometry())
                .collect();
            if active_clips.is_empty() {
                if let Some(ref c) = item.clip {
                    if c.has_polygon_geometry() {
                        active_clips.push(c);
                    }
                }
            }
            let mut open_clip_groups = 0usize;
            for clip in &active_clips {
                if let Some(cid) =
                    ensure_svg_clip(&mut defs, &mut clip_cache, &frame.viewport, clip, "vpclip")
                {
                    let _ = writeln!(body, "  <g clip-path=\"url(#{cid})\">");
                    open_clip_groups += 1;
                }
            }
            let _ = writeln!(body, "  <g data-layer=\"{layer_escaped}\">");

            // Raster image / OLE preview quad with affine matrix transform, optional inverted clip,
            // item.image_clip, <feColorMatrix> brightness/contrast/fade filter, and data URI resolver
            if let Some(ref img) = item.cad_image {
                if img.visible && img.corners.len() >= 4 && !img.file_name.is_empty() {
                    let outer_img_clip = item
                        .image_clip
                        .as_ref()
                        .filter(|c| c.has_polygon_geometry())
                        .and_then(|c| {
                            ensure_svg_clip(
                                &mut defs,
                                &mut clip_cache,
                                &frame.viewport,
                                c,
                                "vpimgclip",
                            )
                        });
                    if let Some(ref ocid) = outer_img_clip {
                        let _ = writeln!(body, "  <g clip-path=\"url(#{ocid})\">");
                    }
                    let s0 = frame.viewport.world_to_screen(img.corners[0]);
                    let s1 = frame.viewport.world_to_screen(img.corners[1]);
                    let s2 = frame.viewport.world_to_screen(img.corners[2]);
                    let s3 = frame.viewport.world_to_screen(img.corners[3]);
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
                        let _ = writeln!(
                            defs,
                            "    <filter id=\"{fid}\" color-interpolation-filters=\"sRGB\"><feColorMatrix type=\"matrix\" values=\"{gain:.4} 0 0 0 {mr:.4} 0 {gain:.4} 0 0 {mg:.4} 0 0 {gain:.4} 0 {mb:.4} 0 0 0 1 0\"/></filter>"
                        );
                        format!(" filter=\"url(#{fid})\"")
                    } else {
                        String::new()
                    };

                    let img_clip_attr = if img.clip_polygon.len() >= 3 {
                        let ic_key = if img.clip_outside {
                            let mut k = String::with_capacity(img.clip_polygon.len() * 16 + 64);
                            let _ = write!(
                                k,
                                "IO|M{:.2},{:.2} L{:.2},{:.2} L{:.2},{:.2} L{:.2},{:.2} Z ",
                                s0.x, s0.y, s1.x, s1.y, s2.x, s2.y, s3.x, s3.y
                            );
                            for (i, &p) in img.clip_polygon.iter().enumerate() {
                                let sp = frame.viewport.world_to_screen(p);
                                if i == 0 {
                                    let _ = write!(k, "M{:.2},{:.2}", sp.x, sp.y);
                                } else {
                                    let _ = write!(k, " L{:.2},{:.2}", sp.x, sp.y);
                                }
                            }
                            k.push_str(" Z");
                            k
                        } else {
                            let mut k = String::with_capacity(img.clip_polygon.len() * 16 + 8);
                            k.push_str("IN|");
                            for (i, &p) in img.clip_polygon.iter().enumerate() {
                                let sp = frame.viewport.world_to_screen(p);
                                if i > 0 {
                                    k.push(' ');
                                }
                                let _ = write!(k, "{:.2},{:.2}", sp.x, sp.y);
                            }
                            k
                        };
                        let cid = if let Some(existing) = clip_cache.get(&ic_key) {
                            existing.clone()
                        } else {
                            let next_num = clip_cache.len() + 1;
                            let id = format!("imgclip{next_num}");
                            if img.clip_outside {
                                let d = &ic_key[3..];
                                let _ = writeln!(
                                    defs,
                                    "    <clipPath id=\"{id}\"><path d=\"{d}\" clip-rule=\"evenodd\"/></clipPath>"
                                );
                            } else {
                                let pts = &ic_key[3..];
                                let _ = writeln!(
                                    defs,
                                    "    <clipPath id=\"{id}\"><polygon points=\"{pts}\"/></clipPath>"
                                );
                            }
                            clip_cache.insert(ic_key, id.clone());
                            id
                        };
                        format!(" clip-path=\"url(#{cid})\"")
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        body,
                        "  <g{img_clip_attr}><image x=\"0\" y=\"0\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" {} transform=\"matrix({m11:.4} {m12:.4} {m21:.4} {m22:.4} {tx:.2} {ty:.2})\"{filter_attr}/></g>",
                        Self::attribute("href", href_str)
                    );
                    if outer_img_clip.is_some() {
                        body.push_str("  </g>\n");
                    }
                }
            }

            for region in &item.regions {
                path_buf.clear();
                for c in &region.contours {
                    if c.points.is_empty() {
                        continue;
                    }
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            let _ = write!(path_buf, "M{:.2},{:.2}", s.x, s.y);
                        } else {
                            let _ = write!(path_buf, " L{:.2},{:.2}", s.x, s.y);
                        }
                    }
                    path_buf.push_str(" Z ");
                }
                if !path_buf.is_empty() {
                    let rule = match region.fill_rule {
                        CadFillRule::EvenOdd => "evenodd",
                        CadFillRule::NonZero => "nonzero",
                    };
                    if !selected {
                        if let Some(ref grad) = region.gradient {
                            grad_idx += 1;
                            let gid = format!("cadgrad{grad_idx}");
                            let item_a = ((effective_argb >> 24) & 0xFF) as u8;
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
                                if ca < 0.995 {
                                    let _ = write!(
                                        stops,
                                        "<stop offset=\"{:.2}%\" stop-color=\"#{:06x}\" stop-opacity=\"{ca:.3}\"/>",
                                        pos * 100.0,
                                        col & 0x00FF_FFFF
                                    );
                                } else {
                                    let _ = write!(
                                        stops,
                                        "<stop offset=\"{:.2}%\" stop-color=\"#{:06x}\"/>",
                                        pos * 100.0,
                                        col & 0x00FF_FFFF
                                    );
                                }
                            }
                            if plan.radial {
                                let _ = writeln!(
                                    defs,
                                    "    <radialGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" cx=\"{:.4}\" cy=\"{:.4}\" r=\"{:.4}\" gradientTransform=\"matrix({a:.4} {b:.4} {c:.4} {d_m:.4} {:.4} {:.4})\">{stops}</radialGradient>",
                                    plan.start.x, plan.start.y, plan.radius.max(1e-6), origin.x, origin.y
                                );
                            } else {
                                let _ = writeln!(
                                    defs,
                                    "    <linearGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.4}\" y1=\"{:.4}\" x2=\"{:.4}\" y2=\"{:.4}\" gradientTransform=\"matrix({a:.4} {b:.4} {c:.4} {d_m:.4} {:.4} {:.4})\">{stops}</linearGradient>",
                                    plan.start.x, plan.start.y, plan.end.x, plan.end.y, origin.x, origin.y
                                );
                            }
                            let _ = writeln!(
                                body,
                                "  <path d=\"{}\" fill=\"url(#{gid})\" fill-rule=\"{rule}\" stroke=\"none\"/>",
                                path_buf.trim_end()
                            );
                            continue;
                        }
                    }
                    let fill_argb = if region.is_background_mask {
                        bg_argb
                    } else if selected {
                        selection_argb
                    } else {
                        region.argb.unwrap_or(effective_argb)
                    };
                    let fill_rgb = fill_argb & 0x00FF_FFFF;
                    let fill_alpha = ((fill_argb >> 24) & 0xFF) as f64 / 255.0;
                    if fill_alpha < 0.995 {
                        let _ = writeln!(
                            body,
                            "  <path d=\"{}\" fill=\"#{fill_rgb:06x}\" fill-opacity=\"{fill_alpha:.3}\" fill-rule=\"{rule}\" stroke=\"none\"/>",
                            path_buf.trim_end()
                        );
                    } else {
                        let _ = writeln!(
                            body,
                            "  <path d=\"{}\" fill=\"#{fill_rgb:06x}\" fill-rule=\"{rule}\" stroke=\"none\"/>",
                            path_buf.trim_end()
                        );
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
                    p.dashes.len() >= 2
                        && p.dashes.len() % 2 == 0
                        && !item.filled
                        && p.phase.is_finite()
                        && p.dashes.iter().enumerate().all(|(i, &d)| {
                            d.is_finite() && if i % 2 == 0 { d > 1e-6 } else { d < -1e-6 }
                        })
                })
                .map(|p| {
                    let zoom = frame.viewport.zoom.abs().max(1e-6);
                    let mut attr = String::from(" stroke-dasharray=\"");
                    for (di, &d) in p.dashes.iter().enumerate() {
                        if di > 0 {
                            attr.push(',');
                        }
                        let _ = write!(attr, "{:.2}", (d.abs() * zoom).max(0.5));
                    }
                    attr.push('"');
                    if p.phase.abs() > 1e-9 {
                        let _ = write!(attr, " stroke-dashoffset=\"{:.2}\"", -p.phase * zoom);
                    }
                    attr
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

            let dot_r = (sw * 0.5).max(0.5);
            for c in &draw_contours {
                if c.points.is_empty() {
                    continue;
                }
                if c.points.len() == 1
                    || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
                {
                    let s = frame.viewport.world_to_screen(c.points[0]);
                    let _ = writeln!(
                        body,
                        "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{dot_r:.2}\" fill=\"#{rgb:06x}\"{opacity_attr}/>",
                        s.x, s.y
                    );
                    continue;
                }
                path_buf.clear();
                for (i, &p) in c.points.iter().enumerate() {
                    let s = frame.viewport.world_to_screen(p);
                    if i == 0 {
                        let _ = write!(path_buf, "M{:.2},{:.2}", s.x, s.y);
                    } else {
                        let _ = write!(path_buf, " L{:.2},{:.2}", s.x, s.y);
                    }
                }
                if c.closed {
                    path_buf.push_str(" Z");
                }
                if item.filled && c.closed {
                    let _ = writeln!(
                        body,
                        "  <path d=\"{path_buf}\" fill=\"#{rgb:06x}\" stroke=\"#{rgb:06x}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\"{dash_attr}{opacity_attr}/>"
                    );
                } else {
                    let _ = writeln!(
                        body,
                        "  <path d=\"{path_buf}\" fill=\"none\" stroke=\"#{rgb:06x}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\"{dash_attr}{opacity_attr}/>"
                    );
                }
            }

            for group in &item.stroke_groups {
                let g_argb = if selected {
                    selection_argb
                } else {
                    group.argb.unwrap_or(effective_argb)
                };
                let g_rgb = g_argb & 0x00FF_FFFF;
                for c in &group.contours {
                    if c.points.is_empty() {
                        continue;
                    }
                    if c.points.len() == 1
                        || (c.points.len() == 2 && Vec3::distance(c.points[0], c.points[1]) <= 1e-9)
                    {
                        let s = frame.viewport.world_to_screen(c.points[0]);
                        let _ = writeln!(
                            body,
                            "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{dot_r:.2}\" fill=\"#{g_rgb:06x}\"{opacity_attr}/>",
                            s.x, s.y
                        );
                        continue;
                    }
                    path_buf.clear();
                    for (i, &p) in c.points.iter().enumerate() {
                        let s = frame.viewport.world_to_screen(p);
                        if i == 0 {
                            let _ = write!(path_buf, "M{:.2},{:.2}", s.x, s.y);
                        } else {
                            let _ = write!(path_buf, " L{:.2},{:.2}", s.x, s.y);
                        }
                    }
                    if c.closed {
                        path_buf.push_str(" Z");
                    }
                    let _ = writeln!(
                        body,
                        "  <path d=\"{path_buf}\" fill=\"none\" stroke=\"#{g_rgb:06x}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\"{opacity_attr}/>"
                    );
                }
            }

            let outer_text_clip = item
                .text_clip
                .as_ref()
                .filter(|c| c.has_polygon_geometry())
                .and_then(|c| {
                    ensure_svg_clip(&mut defs, &mut clip_cache, &frame.viewport, c, "vptxtclip")
                });
            if let Some(ref tcid) = outer_text_clip {
                let _ = writeln!(body, "  <g clip-path=\"url(#{tcid})\">");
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
                    let r_rgb = if selected {
                        rgb
                    } else {
                        run.style.argb.unwrap_or(effective_argb) & 0x00FF_FFFF
                    };
                    let escaped = escape_xml_text(&run.text, false);
                    let fam = if run.style.font_family.is_empty() {
                        "sans-serif"
                    } else {
                        run.style.font_family.as_str()
                    };
                    let fam_esc = escape_xml_text(fam, true);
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
                        let _ = writeln!(
                            body,
                            "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"{fam_esc}\"{weight_attr}{style_attr}{opacity_attr}>{escaped}</text>",
                            s.x, s.y
                        );
                    } else {
                        let _ = writeln!(
                            body,
                            "  <text x=\"0\" y=\"0\" fill=\"#{r_rgb:06x}\" font-size=\"{font_size:.2}\" font-family=\"{fam_esc}\"{weight_attr}{style_attr}{opacity_attr} transform=\"matrix({m11:.4} {m12:.4} {m21:.4} {m22:.4} {:.2} {:.2})\">{escaped}</text>",
                            s.x, s.y
                        );
                    }
                }
                for rule in &layout.rules {
                    let wa = ct.origin + ct.x_axis * rule.x1 + ct.y_axis * rule.y1;
                    let wb = ct.origin + ct.x_axis * rule.x2 + ct.y_axis * rule.y2;
                    let sa = frame.viewport.world_to_screen(wa);
                    let sb = frame.viewport.world_to_screen(wb);
                    let r_rgb = if selected {
                        rgb
                    } else {
                        rule.color.unwrap_or(effective_argb) & 0x00FF_FFFF
                    };
                    let rw = (rule.thickness * ct.y_axis.length() * frame.viewport.zoom).clamp(0.7, 6.0);
                    let _ = writeln!(
                        body,
                        "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{r_rgb:06x}\" stroke-width=\"{rw:.2}\"{opacity_attr}/>",
                        sa.x, sa.y, sb.x, sb.y
                    );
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
                    let escaped = escape_xml_text(text, false);
                    let _ = writeln!(
                        body,
                        "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"#{rgb:06x}\" font-size=\"{font_size:.1}\"{opacity_attr}>{escaped}</text>",
                        s.x, s.y
                    );
                }
            }
            if outer_text_clip.is_some() {
                body.push_str("  </g>\n");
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
        let _ = writeln!(svg, "  <rect width=\"100%\" height=\"100%\" fill=\"#{bg:06x}\"/>");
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

fn escape_xml_text(input: &str, escape_quotes: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if (code < 0x20 && code != 0x09 && code != 0x0A && code != 0x0D)
            || code == 0xFFFE
            || code == 0xFFFF
        {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if escape_quotes => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_deduplicates_clips_and_emits_dots_and_selection() {
        let clip = RenderClip {
            bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
            polygon: vec![
                Vec3::xy(0.0, 0.0),
                Vec3::xy(100.0, 0.0),
                Vec3::xy(100.0, 100.0),
                Vec3::xy(0.0, 100.0),
            ],
            contours: Vec::new(),
            inverted: false,
        };
        let mut items = Vec::new();
        for i in 0..5 {
            items.push(RenderItem {
                key: format!("k{i}"),
                entity: ObjectId::new(format!("E:{i}")),
                paint: RenderPaint { argb: 0xFFFF_0000, lineweight: 0.25, ..Default::default() },
                contours: vec![RenderContour {
                    points: vec![Vec3::xy(10.0 + i as f64, 10.0), Vec3::xy(10.0 + i as f64, 10.0)],
                    closed: false,
                }],
                clips: vec![clip.clone()],
                bounds: Bounds2::new(10.0 + i as f64, 10.0, 10.0 + i as f64, 10.0),
                ..Default::default()
            });
        }
        let scene = RenderScene {
            document_id: "svg-test".into(),
            revision: 1,
            layout: "Model".into(),
            items,
            diagnostics: Vec::new(),
            bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
            scene_generation: 0,
        };
        let frame = RenderFrame {
            viewport: Viewport { width: 200.0, height: 200.0, center: Vec3::xy(50.0, 50.0), zoom: 1.0, rotation: 0.0 },
            background_argb: 0xFF10_1418,
            selection_color: 0xFF00_FF00,
            selection: vec!["k0".into()],
            ..Default::default()
        };
        let svg = SvgRenderBackend.render_svg_string(&scene, &frame);
        assert_eq!(svg.matches("<clipPath ").count(), 1, "identical clipPaths must be deduplicated");
        assert_eq!(svg.matches("<circle ").count(), 5, "zero-length contours must render as dot circles");
        assert!(svg.contains("#00ff00"), "selected item must use selection_color");
    }
}

