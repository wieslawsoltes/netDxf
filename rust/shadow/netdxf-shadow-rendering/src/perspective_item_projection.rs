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

pub trait ITextOutlineProvider: Send + Sync {
    fn text_outlines(&self, text: &str, font: &str, height: f64) -> Vec<RenderContour>;

    fn outline(&self, text: &str, font: &str, height: f64) -> Vec<RenderContour> {
        self.text_outlines(text, font, height)
    }
}

/// Homogeneous-space perspective clipper and projector for paper-space viewports
/// (`PerspectiveItemProjection.cs`). Clips geometry against all 6 frustum planes BEFORE
/// dividing by W so vertices behind the eye never fold across the viewport.
pub struct PerspectiveItemProjection;

impl PerspectiveItemProjection {
    pub fn project(
        source: &RenderItem,
        view: &PaperViewportProjection,
        back: f64,
        front: f64,
        ps_lt_scale: bool,
    ) -> Option<RenderItem> {
        let camera = view.perspective?;
        let eye_dist = camera.eye_distance().max(1e-6);
        let near_frac = camera.near_distance_fraction();
        let max_depth = eye_dist * (1.0 - near_frac);
        let front_eff = front.min(max_depth);
        if back > front_eff {
            return None;
        }
        let matrix = view.model_to_paper;
        let clip = view.clip.bounds;
        let (cx, cy) = if let Some(pp) = view.principal_point {
            (pp.x, pp.y)
        } else {
            ((clip.min_x + clip.max_x) * 0.5, (clip.min_y + clip.max_y) * 0.5)
        };

        // Plane signed distance (>= 0 is inside frustum) in target-plane scaled space where
        // w = 1 - q.z / eye_dist > 0.
        let plane_dist = |q: Vec3, plane: usize| -> f64 {
            let w = 1.0 - q.z / eye_dist;
            match plane {
                0 => q.z - back,
                1 => front_eff - q.z,
                2 => (q.x - cx) - (clip.min_x - cx) * w,
                3 => (clip.max_x - cx) * w - (q.x - cx),
                4 => (q.y - cy) - (clip.min_y - cy) * w,
                _ => (clip.max_y - cy) * w - (q.y - cy),
            }
        };

        let intersect = |a: Vec3, b: Vec3, da: f64, db: f64| -> Vec3 {
            let scale = da.abs().max(db.abs());
            if scale <= 0.0 || !scale.is_finite() {
                return a;
            }
            let u = da / scale;
            let v = db / scale;
            let t = (u / (u - v)).clamp(0.0, 1.0);
            a * (1.0 - t) + b * t
        };

        let divide = |q: Vec3| -> Vec3 {
            let w = (1.0 - q.z / eye_dist).max(1e-6);
            Vec3::new(cx + (q.x - cx) / w, cy + (q.y - cy) / w, 0.0)
        };

        let first_plane = if back.is_infinite() && back.is_sign_negative() {
            1
        } else {
            0
        };

        let clip_segment = |mut a: Vec3, mut b: Vec3| -> Option<(Vec3, Vec3)> {
            for plane in first_plane..6 {
                let da = plane_dist(a, plane);
                let db = plane_dist(b, plane);
                if !da.is_finite() || !db.is_finite() {
                    return None;
                }
                if da < 0.0 && db < 0.0 {
                    return None;
                }
                if da >= 0.0 && db >= 0.0 {
                    continue;
                }
                let p = intersect(a, b, da, db);
                if da < 0.0 {
                    a = p;
                } else {
                    b = p;
                }
            }
            Some((divide(a), divide(b)))
        };

        let clip_polygon = |pts: &[Vec3]| -> Vec<Vec3> {
            let mut verts: Vec<Vec3> = pts.iter().map(|&p| matrix.point(p)).collect();
            if verts.len() > 1 && verts[0] == *verts.last().unwrap() {
                verts.pop();
            }
            for plane in first_plane..6 {
                if verts.is_empty() {
                    break;
                }
                let mut next = Vec::with_capacity(verts.len() + 2);
                let mut a = *verts.last().unwrap();
                let mut da = plane_dist(a, plane);
                for &b in &verts {
                    let db = plane_dist(b, plane);
                    if (da < 0.0) != (db < 0.0) {
                        next.push(intersect(a, b, da, db));
                    }
                    if db >= 0.0 {
                        next.push(b);
                    }
                    a = b;
                    da = db;
                }
                verts = next;
            }
            if verts.len() < 3 {
                return Vec::new();
            }
            verts.into_iter().map(divide).collect()
        };

        let clip_lines = |input: &[RenderContour]| -> Vec<RenderContour> {
            let mut out = Vec::new();
            for c in input {
                let n = c.points.len();
                if n == 0 {
                    continue;
                }
                let segs = if n == 1 {
                    1
                } else {
                    n - 1 + usize::from(c.closed && c.points[0] != c.points[n - 1])
                };
                for i in 0..segs {
                    let a = matrix.point(c.points[i]);
                    let b = matrix.point(c.points[(i + 1) % n]);
                    if let Some((pa, pb)) = clip_segment(a, b) {
                        out.push(RenderContour {
                            points: vec![pa, pb],
                            closed: false,
                        });
                    }
                }
            }
            out
        };

        let clip_polygons = |input: &[RenderContour]| -> Vec<RenderContour> {
            let mut out = Vec::new();
            for c in input {
                let poly = clip_polygon(&c.points);
                if poly.len() >= 3 {
                    out.push(RenderContour {
                        points: poly,
                        closed: true,
                    });
                }
            }
            out
        };

        // Resolve linetype dashes in model/target space BEFORE homogeneous clipping & division.
        let dash_factor = if ps_lt_scale {
            1.0 / view.scale.max(1e-9)
        } else {
            1.0
        };
        let dashed_model = match source.paint.pattern.as_ref() {
            Some(pat) if !pat.dashes.is_empty() => {
                let scaled = StrokePattern {
                    dashes: pat.dashes.iter().map(|&d| d * dash_factor).collect(),
                    phase: pat.phase * dash_factor,
                };
                scaled.get_contours(&source.contours)
            }
            _ => source.contours.clone(),
        };

        let contours = if source.filled {
            Vec::new()
        } else {
            clip_lines(&dashed_model)
        };
        let mut regions = Vec::with_capacity(source.regions.len() + usize::from(source.filled));
        for region in &source.regions {
            let loops = clip_polygons(&region.contours);
            if !loops.is_empty() {
                regions.push(RenderRegion {
                    contours: loops,
                    fill_rule: region.fill_rule,
                    argb: region.argb,
                    gradient: region.gradient.as_ref().map(|g| {
                        let o = matrix.point(g.frame.translation);
                        let w = (1.0 - o.z / eye_dist).max(1e-6);
                        let mut tg = g.clone();
                        tg.frame = Affine3 {
                            x: matrix.direction(g.frame.x) * (1.0 / w),
                            y: matrix.direction(g.frame.y) * (1.0 / w),
                            z: Vec3::UNIT_Z,
                            translation: divide(o),
                        };
                        tg
                    }),
                    is_background_mask: region.is_background_mask,
                });
            }
        }
        if source.filled {
            let loops = clip_polygons(&source.contours);
            if !loops.is_empty() {
                regions.push(RenderRegion {
                    contours: loops,
                    fill_rule: CadFillRule::EvenOdd,
                    argb: Some(source.paint.argb),
                    gradient: None,
                    is_background_mask: false,
                });
            }
        }
        let strokes = clip_lines(&source.strokes);
        let stroke_groups: Vec<RenderStrokeGroup> = source
            .stroke_groups
            .iter()
            .map(|sg| RenderStrokeGroup {
                contours: clip_lines(&sg.contours),
                argb: sg.argb,
            })
            .collect();

        let mut bounds = Bounds2::EMPTY;
        for c in contours
            .iter()
            .chain(strokes.iter())
            .chain(regions.iter().flat_map(|r| r.contours.iter()))
            .chain(stroke_groups.iter().flat_map(|sg| sg.contours.iter()))
        {
            for &p in &c.points {
                bounds = bounds.include(p);
            }
        }

        let mut projected_text = source.cad_text.clone();
        let mut text_clip = None;
        if let Some(ref mut ct) = projected_text {
            let o = matrix.point(ct.origin);
            let w = 1.0 - o.z / eye_dist;
            if o.z < back || o.z > front_eff || w <= 1e-6 {
                projected_text = None;
            } else {
                let p0 = divide(o);
                let px = matrix.direction(ct.x_axis) * (1.0 / w);
                let py = matrix.direction(ct.y_axis) * (1.0 / w);
                ct.origin = p0;
                ct.x_axis = Vec3::xy(px.x, px.y);
                ct.y_axis = Vec3::xy(py.x, py.y);
                bounds = bounds.include(p0);
                if let Some(ref lay) = source.text_layout {
                    if !lay.bounds.is_empty() {
                        let b = lay.bounds;
                        let quad = [
                            source.cad_text.as_ref().unwrap().origin
                                + source.cad_text.as_ref().unwrap().x_axis * b.min_x
                                + source.cad_text.as_ref().unwrap().y_axis * b.min_y,
                            source.cad_text.as_ref().unwrap().origin
                                + source.cad_text.as_ref().unwrap().x_axis * b.max_x
                                + source.cad_text.as_ref().unwrap().y_axis * b.min_y,
                            source.cad_text.as_ref().unwrap().origin
                                + source.cad_text.as_ref().unwrap().x_axis * b.max_x
                                + source.cad_text.as_ref().unwrap().y_axis * b.max_y,
                            source.cad_text.as_ref().unwrap().origin
                                + source.cad_text.as_ref().unwrap().x_axis * b.min_x
                                + source.cad_text.as_ref().unwrap().y_axis * b.max_y,
                        ];
                        let foot = clip_polygon(&quad);
                        if foot.len() >= 3 {
                            let mut fb = Bounds2::EMPTY;
                            for &p in &foot {
                                fb = fb.include(p);
                            }
                            bounds = bounds.union(fb);
                            text_clip = Some(RenderClip {
                                bounds: fb,
                                polygon: foot.clone(),
                                contours: vec![RenderContour {
                                    points: foot,
                                    closed: true,
                                }],
                                inverted: false,
                            });
                        }
                    }
                }
            }
        }

        let mut projected_image = source.cad_image.clone();
        let mut image_clip = None;
        if let Some(ref mut img) = projected_image {
            if !img.visible || img.corners.len() < 3 {
                projected_image = None;
            } else {
                let all_corners_in_front = img.corners.iter().all(|&c| {
                    let q = matrix.point(c);
                    q.x.is_finite()
                        && q.y.is_finite()
                        && q.z.is_finite()
                        && (1.0 - q.z / eye_dist) > 1e-4
                });
                let foot = if all_corners_in_front {
                    clip_polygon(&img.corners)
                } else {
                    Vec::new()
                };
                if all_corners_in_front && foot.len() >= 3 {
                    let discard = if img.clip_polygon.len() >= 3 {
                        let clipped_poly = clip_polygon(&img.clip_polygon);
                        if !img.clip_outside && clipped_poly.len() < 3 {
                            true
                        } else {
                            img.clip_polygon = clipped_poly;
                            false
                        }
                    } else {
                        if !img.clip_polygon.is_empty() {
                            img.clip_polygon.clear();
                        }
                        false
                    };
                    if discard {
                        projected_image = None;
                    } else {
                        let mut fb = Bounds2::EMPTY;
                        for &p in &foot {
                            fb = fb.include(p);
                        }
                        bounds = bounds.union(fb);
                        for c in &mut img.corners {
                            *c = divide(matrix.point(*c));
                        }
                        image_clip = Some(RenderClip {
                            bounds: fb,
                            polygon: foot.clone(),
                            contours: vec![RenderContour {
                                points: foot,
                                closed: true,
                            }],
                            inverted: false,
                        });
                    }
                } else {
                    projected_image = None;
                }
            }
        }

        if bounds.is_empty() && projected_text.is_none() && projected_image.is_none() {
            return None;
        }

        let vp_key = view
            .viewport_entity
            .as_ref()
            .map(|id| id.as_str())
            .unwrap_or("vp");
        let mut out = source.clone();
        out.key = format!("{vp_key}/viewport/{}", source.key);
        out.pattern_to_world = Affine3::IDENTITY;
        out.paint.pattern = None;
        out.contours = contours;
        out.strokes = strokes;
        out.regions = regions;
        out.stroke_groups = stroke_groups;
        out.filled = false;
        out.cad_text = projected_text;
        if out.cad_text.is_none() && source.cad_text.is_some() {
            out.text = None;
        }
        out.text_clip = text_clip;
        out.cad_image = projected_image;
        if out.cad_image.is_none() && source.cad_image.is_some() {
            out.image = None;
        }
        out.image_clip = image_clip;
        let vp_clip_count = if view.clip_contours.is_empty() {
            1
        } else {
            view.clip_contours.len()
        };
        let mut chained_clips = Vec::with_capacity(source.clips.len() + vp_clip_count);
        for clip in &source.clips {
            let src_contours = clip.contours();
            let mut projected_contours = Vec::with_capacity(src_contours.len());
            let mut cb = Bounds2::EMPTY;
            for c in src_contours {
                if c.points.len() >= 3 {
                    let poly = clip_polygon(&c.points);
                    if poly.len() >= 3 {
                        for &p in &poly {
                            cb = cb.include(p);
                        }
                        projected_contours.push(RenderContour {
                            points: poly,
                            closed: true,
                        });
                    }
                }
            }
            if !projected_contours.is_empty() && !cb.is_empty() {
                let first_poly = projected_contours[0].points.clone();
                chained_clips.push(RenderClip {
                    bounds: cb,
                    polygon: first_poly,
                    contours: projected_contours,
                    inverted: clip.inverted,
                });
            } else if !clip.inverted && clip.has_polygon_geometry() {
                return None;
            }
        }
        if view.clip_contours.is_empty() {
            chained_clips.push(view.clip.clone());
        } else {
            chained_clips.extend(view.clip_contours.iter().cloned());
        }
        out.clip = Some(view.clip.clone());
        out.clips = chained_clips;
        out.bounds = bounds;
        out.projection = Some("Perspective".to_string());
        Some(out)
    }
}

