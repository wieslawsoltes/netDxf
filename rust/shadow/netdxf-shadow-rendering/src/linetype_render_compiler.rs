#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
use netdxf_shadow_geometry::{
    CadLineSpacing, CadLinetypeDecoration, CadLinetypeDecorationKind, CadLinetypeRotation,
    CadOccurrence, CadText,
};
use std::borrow::Cow;
use std::f64::consts::TAU;

pub trait ILinetypeDecorationProvider: Send + Sync {
    fn resolve_decoration(&self, name: &str) -> Option<Vec<RenderContour>>;

    fn revision(&self) -> i64 {
        0
    }

    fn try_project(&self, name: &str) -> Option<Vec<RenderContour>> {
        self.resolve_decoration(name)
    }
}

/// Expands complex linetype text and shape decorations along sampled contours into
/// presentation-only [`RenderItem`]s (`LinetypeRenderCompiler.cs`).
pub struct LinetypeRenderCompiler;

impl LinetypeRenderCompiler {
    /// Expands all text and shape decorations in `occ.style.linetype` along `contours`.
    #[allow(clippy::too_many_arguments)]
    pub fn expand_items(
        occ: &CadOccurrence,
        contours: &[RenderContour],
        base_paint: &RenderPaint,
        clips: &[RenderClip],
        options: &LinetypePlanOptions,
        text_engine: &dyn ITextLayoutEngine,
        provider: Option<&dyn ILinetypeDecorationProvider>,
        max_items: usize,
    ) -> Vec<RenderItem> {
        if max_items == 0 || contours.is_empty() || occ.geometry.filled {
            return Vec::new();
        }
        let Some(ref lt) = occ.style.linetype else {
            return Vec::new();
        };
        if lt.elements.is_empty() {
            return Vec::new();
        }
        let decorated_indices: Vec<usize> = lt
            .elements
            .iter()
            .enumerate()
            .filter_map(|(idx, el)| el.decoration.as_ref().map(|_| idx))
            .collect();
        if decorated_indices.is_empty() {
            return Vec::new();
        }

        let scale = if lt.scale.is_finite() && lt.scale.abs() > 1e-9 {
            lt.scale.abs()
        } else {
            1.0
        };
        let pattern: Vec<f64> = lt.elements.iter().map(|e| e.length * scale).collect();
        let normal = if lt.normal.length() > 1e-12 {
            lt.normal.normalized()
        } else {
            Vec3::UNIT_Z
        };
        let first_clip = clips.first().cloned();
        let plain_paint = RenderPaint {
            argb: base_paint.argb,
            lineweight: base_paint.lineweight,
            pattern: None,
            gradient: None,
        };

        let mut out = Vec::new();
        let limit = options.maximum_placements.min(max_items);

        for (c_idx, contour) in contours.iter().enumerate() {
            if out.len() >= limit || contour.points.len() < 2 {
                continue;
            }
            let pts: Cow<'_, [Vec3]> =
                if contour.closed && contour.points.first() != contour.points.last() {
                    let mut owned = Vec::with_capacity(contour.points.len() + 1);
                    owned.extend_from_slice(&contour.points);
                    if let Some(&first) = contour.points.first() {
                        owned.push(first);
                    }
                    Cow::Owned(owned)
                } else {
                    Cow::Borrowed(&contour.points)
                };
            if pts.len() < 2 {
                continue;
            }
            let mut cum = Vec::with_capacity(pts.len());
            cum.push(0.0);
            let mut total_len = 0.0;
            for w in pts.windows(2) {
                total_len += Vec3::distance(w[0], w[1]);
                cum.push(total_len);
            }
            if total_len <= 1e-12 {
                continue;
            }

            let events = LinetypeFitting::events(
                total_len,
                &pattern,
                &decorated_indices,
                occ.style.alignment,
                contour.closed,
                limit - out.len(),
            );
            if events.is_empty() {
                continue;
            }

            let mut edge = 0usize;
            let last_edge = pts.len() - 2;
            for (ordinal, ev) in events.iter().enumerate() {
                if out.len() >= limit {
                    break;
                }
                let Some(ref dec) = lt.elements[ev.element].decoration else {
                    continue;
                };
                while edge < last_edge && cum[edge + 1] < ev.distance {
                    edge += 1;
                }
                let d0 = cum[edge];
                let d1 = cum[edge + 1];
                let seg = pts[edge + 1] - pts[edge];
                let seg_len = d1 - d0;
                let t = if seg_len > 1e-12 {
                    ((ev.distance - d0) / seg_len).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pos = pts[edge] + seg * t;
                let tangent = if seg.length() > 1e-12 {
                    seg.normalized()
                } else {
                    Vec3::UNIT_X
                };
                let raw_bi = Vec3::cross(normal, tangent);
                let binormal = if raw_bi.length() > 1e-12 {
                    raw_bi.normalized()
                } else {
                    Vec3::xy(-tangent.y, tangent.x).normalized()
                };

                let (x_axis, y_axis) = decoration_axes(dec, tangent, binormal);
                let origin =
                    pos + x_axis * (dec.offset.x * scale) + y_axis * (dec.offset.y * scale);
                let dec_scale = (if dec.scale.is_finite() && dec.scale.abs() > 1e-9 {
                    dec.scale.abs()
                } else {
                    1.0
                }) * scale;
                let key = format!("{}/linetype[{c_idx}:{}:{ordinal}]", occ.key, ev.element);

                match dec.kind {
                    CadLinetypeDecorationKind::Text => {
                        if dec.content.is_empty() {
                            continue;
                        }
                        if let Some(shape_contours) = provider
                            .and_then(|p| p.try_project(&dec.content))
                            .filter(|c| !c.is_empty())
                        {
                            let (world_contours, bounds) = transform_decoration_contours(
                                &shape_contours,
                                origin,
                                x_axis,
                                y_axis,
                                dec_scale,
                            );
                            if !world_contours.is_empty() {
                                out.push(RenderItem {
                                    key,
                                    entity: occ.entity.clone(),
                                    layer: occ.style.layer.clone(),
                                    insert_path: occ.insert_path.clone(),
                                    source_to_world: occ.transform,
                                    paint: plain_paint.clone(),
                                    contours: world_contours,
                                    is_presentation_only: true,
                                    bounds,
                                    clip: first_clip.clone(),
                                    clips: clips.to_vec(),
                                    ..Default::default()
                                });
                            }
                            continue;
                        }

                        let height = if dec.style_height > 1e-9 {
                            dec.style_height * dec_scale
                        } else {
                            dec_scale
                        };
                        let width_factor = if dec.width_factor.is_finite() && dec.width_factor > 1e-3 {
                            dec.width_factor
                        } else {
                            1.0
                        };
                        let cad_text = CadText {
                            content: dec.content.clone(),
                            origin,
                            x_axis,
                            y_axis,
                            height,
                            width: 0.0,
                            width_factor,
                            oblique_angle: dec.oblique_angle,
                            font: if dec.resource.is_empty() {
                                "Arial".into()
                            } else {
                                dec.resource.clone()
                            },
                            font_family: if dec.font_family.is_empty() {
                                "Arial".into()
                            } else {
                                dec.font_family.clone()
                            },
                            alignment: "BaselineLeft".into(),
                            is_mtext: false,
                            multiline: false,
                            line_spacing: CadLineSpacing::default(),
                            ..CadText::default()
                        };
                        let doc = RichText::parse_with_mode(
                            &cad_text.content,
                            RichTextStyle {
                                font: cad_text.font.clone(),
                                font_family: cad_text.font_family.clone(),
                                height: cad_text.height,
                                width_factor: cad_text.width_factor,
                                oblique_degrees: cad_text.oblique_angle,
                                ..Default::default()
                            },
                            &RichTextParseOptions::default(),
                            false,
                        );
                        let layout = RichTextLayout::layout_aligned_with_options(
                            &doc,
                            text_engine,
                            1.0,
                            false,
                            0.0,
                            &cad_text.alignment,
                        );
                        let mut tb = Bounds2::EMPTY;
                        if !layout.bounds.is_empty() {
                            let b = layout.bounds;
                            for x in [b.min_x, b.max_x] {
                                for y in [b.min_y, b.max_y] {
                                    tb = tb.include(origin + x_axis * x + y_axis * y);
                                }
                            }
                        } else {
                            tb = tb.include(origin);
                        }
                        out.push(RenderItem {
                            key,
                            entity: occ.entity.clone(),
                            layer: occ.style.layer.clone(),
                            insert_path: occ.insert_path.clone(),
                            source_to_world: occ.transform,
                            paint: plain_paint.clone(),
                            is_presentation_only: true,
                            text: Some(cad_text.content.clone()),
                            cad_text: Some(cad_text),
                            text_layout: Some(layout),
                            bounds: tb,
                            clip: first_clip.clone(),
                            clips: clips.to_vec(),
                            ..Default::default()
                        });
                    }
                    CadLinetypeDecorationKind::Shape => {
                        let resolved = provider
                            .and_then(|p| {
                                p.try_project(&dec.content).or_else(|| {
                                    if dec.shape_number > 0 {
                                        p.try_project(&format!(
                                            "{}:{}",
                                            dec.resource, dec.shape_number
                                        ))
                                    } else {
                                        None
                                    }
                                })
                            })
                            .or_else(|| builtin_linetype_shape(&dec.content, dec.shape_number));
                        if let Some(shape_contours) = resolved {
                            let (world_contours, bounds) = transform_decoration_contours(
                                &shape_contours,
                                origin,
                                x_axis,
                                y_axis,
                                dec_scale,
                            );
                            if !world_contours.is_empty() {
                                out.push(RenderItem {
                                    key,
                                    entity: occ.entity.clone(),
                                    layer: occ.style.layer.clone(),
                                    insert_path: occ.insert_path.clone(),
                                    source_to_world: occ.transform,
                                    paint: plain_paint.clone(),
                                    contours: world_contours,
                                    is_presentation_only: true,
                                    bounds,
                                    clip: first_clip.clone(),
                                    clips: clips.to_vec(),
                                    ..Default::default()
                                });
                            }
                        }
                    }
                }
            }
        }

        out
    }
}

fn decoration_axes(
    dec: &CadLinetypeDecoration,
    tangent: Vec3,
    binormal: Vec3,
) -> (Vec3, Vec3) {
    let rad = dec.angle.to_radians();
    let (s, c) = rad.sin_cos();
    match dec.rotation {
        CadLinetypeRotation::Absolute => {
            (Vec3::xy(c, s), Vec3::xy(-s, c))
        }
        CadLinetypeRotation::Relative => {
            let x = tangent * c + binormal * s;
            let y = binormal * c - tangent * s;
            (x, y)
        }
        CadLinetypeRotation::Upright => {
            let mut x = tangent * c + binormal * s;
            let mut y = binormal * c - tangent * s;
            if x.x < -1e-6 || (x.x.abs() <= 1e-6 && x.y < -1e-6) {
                x = -x;
                y = -y;
            }
            (x, y)
        }
    }
}

fn transform_decoration_contours(
    local: &[RenderContour],
    origin: Vec3,
    x_axis: Vec3,
    y_axis: Vec3,
    scale: f64,
) -> (Vec<RenderContour>, Bounds2) {
    let mut bounds = Bounds2::EMPTY;
    let mut result = Vec::with_capacity(local.len());
    for c in local {
        if c.points.is_empty() {
            continue;
        }
        let mut pts = Vec::with_capacity(c.points.len());
        for &p in &c.points {
            let wp = origin + x_axis * (p.x * scale) + y_axis * (p.y * scale);
            bounds = bounds.include(wp);
            pts.push(wp);
        }
        result.push(RenderContour {
            points: pts,
            closed: c.closed,
        });
    }
    (result, bounds)
}

/// Standard `ltypeshp.shx` geometric fallback shapes for common built-in complex linetype symbols
/// when no external SHX decoration provider is registered.
fn builtin_linetype_shape(name: &str, shape_number: i16) -> Option<Vec<RenderContour>> {
    let upper = name.trim().to_ascii_uppercase();
    match (upper.as_str(), shape_number) {
        ("BOX", _) | (_, 132) => Some(vec![RenderContour {
            points: vec![
                Vec3::xy(0.0, -0.5),
                Vec3::xy(1.0, -0.5),
                Vec3::xy(1.0, 0.5),
                Vec3::xy(0.0, 0.5),
            ],
            closed: true,
        }]),
        ("CIRC1", _) | (_, 130) => {
            let mut pts = Vec::with_capacity(16);
            for i in 0..16 {
                let a = (i as f64 / 16.0) * TAU;
                pts.push(Vec3::xy(0.5 + 0.5 * a.cos(), 0.5 * a.sin()));
            }
            Some(vec![RenderContour {
                points: pts,
                closed: true,
            }])
        }
        ("TRACK1", _) | (_, 135) => Some(vec![RenderContour {
            points: vec![Vec3::xy(0.0, -0.5), Vec3::xy(0.0, 0.5)],
            closed: false,
        }]),
        ("ZIG", _) | (_, 131) => Some(vec![RenderContour {
            points: vec![
                Vec3::xy(0.0, 0.0),
                Vec3::xy(0.25, 0.5),
                Vec3::xy(0.75, -0.5),
                Vec3::xy(1.0, 0.0),
            ],
            closed: false,
        }]),
        ("BAT", _) | (_, 134) => {
            let mut pts = Vec::with_capacity(12);
            for i in 0..=10 {
                let a = std::f64::consts::PI * (1.0 - i as f64 / 10.0);
                pts.push(Vec3::xy(0.5 + 0.5 * a.cos(), 0.5 * a.sin()));
            }
            Some(vec![RenderContour {
                points: pts,
                closed: false,
            }])
        }
        _ => None,
    }
}


