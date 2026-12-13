use crate::{
    PaperViewportProjection, RenderClip, RenderContour, RenderItem, RenderRegion,
    RenderStrokeGroup, StrokePattern, ViewportClipping,
};
use netdxf_shadow::{Affine3, Bounds2, Vec3};
use netdxf_shadow_geometry::CadFillRule;

/// Transports sampled model-space [`RenderItem`]s into an immutable paper-space viewport view
/// (`PaperItemProjection.cs`).
pub struct PaperItemProjection;

impl PaperItemProjection {
    pub fn project(
        source: &RenderItem,
        view: &PaperViewportProjection,
        back: f64,
        front: f64,
    ) -> Option<RenderItem> {
        Self::project_with_psltscale(source, view, back, front, false)
    }

    pub fn project_with_psltscale(
        source: &RenderItem,
        view: &PaperViewportProjection,
        back: f64,
        front: f64,
        ps_lt_scale: bool,
    ) -> Option<RenderItem> {
        let matrix = view.model_to_paper;
        // When $PSLTSCALE == 1, linetype dash lengths remain in paper-space units rather than
        // scaling by viewport magnification; when $PSLTSCALE == 0, they scale by view.scale.
        let dash_factor = if ps_lt_scale { 1.0 } else { view.scale.max(1e-9) };
        let scaled_dashes: Vec<f64> = source
            .paint
            .pattern
            .as_ref()
            .map(|p| p.dashes.iter().map(|&d| d * dash_factor).collect())
            .unwrap_or_default();

        let transformed_raw = transform_contours(&source.contours, matrix);
        // Resolve dash pattern BEFORE depth clipping so clipped leading segments do not shift phase.
        let dashed = if scaled_dashes.is_empty() {
            transformed_raw.clone()
        } else {
            let pattern = StrokePattern {
                dashes: scaled_dashes,
                phase: 0.0,
            };
            pattern.get_contours(&transformed_raw)
        };
        let contours = ViewportClipping::clip_lines(&dashed, back, front);

        let mut regions = Vec::with_capacity(source.regions.len() + usize::from(source.filled));
        for region in &source.regions {
            let loops =
                ViewportClipping::clip_polygons(&transform_contours(&region.contours, matrix), back, front);
            if !loops.is_empty() {
                regions.push(RenderRegion {
                    contours: loops,
                    fill_rule: region.fill_rule,
                    argb: region.argb,
                    gradient: region.gradient.as_ref().map(|g| {
                        let mut tg = g.clone();
                        tg.frame = matrix * g.frame;
                        tg
                    }),
                    is_background_mask: region.is_background_mask,
                });
            }
        }
        if source.filled {
            let loops = ViewportClipping::clip_polygons(&transformed_raw, back, front);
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

        let strokes = ViewportClipping::clip_lines(&transform_contours(&source.strokes, matrix), back, front);
        let stroke_groups: Vec<RenderStrokeGroup> = source
            .stroke_groups
            .iter()
            .map(|sg| RenderStrokeGroup {
                contours: ViewportClipping::clip_lines(&transform_contours(&sg.contours, matrix), back, front),
                argb: sg.argb,
            })
            .collect();

        let mut bounds = Bounds2::EMPTY;
        include_contours(&mut bounds, &contours);
        include_contours(&mut bounds, &strokes);
        for region in &regions {
            include_contours(&mut bounds, &region.contours);
        }
        for sg in &stroke_groups {
            include_contours(&mut bounds, &sg.contours);
        }

        let mut projected_text = None;
        let mut text_clip = None;
        if let Some(ref orig_ct) = source.cad_text {
            let mut candidate = orig_ct.clone();
            candidate.origin = matrix.point(orig_ct.origin);
            candidate.x_axis = matrix.direction(orig_ct.x_axis);
            candidate.y_axis = matrix.direction(orig_ct.y_axis);
            let local_box = source
                .text_layout
                .as_ref()
                .map(|l| l.bounds)
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| {
                    let h = orig_ct.height.max(1e-3);
                    let w = if orig_ct.width > 1e-6 {
                        orig_ct.width
                    } else {
                        let chars = orig_ct.content.chars().count().max(1) as f64;
                        chars * h * 0.6 * orig_ct.width_factor.max(0.1)
                    };
                    Bounds2::new(0.0, -h * 0.25, w, h)
                });
            let footprint = [
                candidate.origin
                    + candidate.x_axis * local_box.min_x
                    + candidate.y_axis * local_box.min_y,
                candidate.origin
                    + candidate.x_axis * local_box.max_x
                    + candidate.y_axis * local_box.min_y,
                candidate.origin
                    + candidate.x_axis * local_box.max_x
                    + candidate.y_axis * local_box.max_y,
                candidate.origin
                    + candidate.x_axis * local_box.min_x
                    + candidate.y_axis * local_box.max_y,
            ];
            let clipped = ViewportClipping::clip_polygon(&footprint, back, front);
            if clipped.len() >= 3 {
                let mut tb = Bounds2::EMPTY;
                for &pt in &clipped {
                    tb = tb.include(pt);
                    bounds = bounds.include(pt);
                }
                if clipped.as_slice() != footprint.as_slice() {
                    text_clip = Some(RenderClip {
                        bounds: tb,
                        polygon: clipped.clone(),
                        contours: vec![RenderContour {
                            points: clipped,
                            closed: true,
                        }],
                        inverted: false,
                    });
                }
                projected_text = Some(candidate);
            }
        } else if source.text.is_some() && !source.bounds.is_empty() {
            let b = source.bounds;
            let footprint = [
                matrix.point(Vec3::xy(b.min_x, b.min_y)),
                matrix.point(Vec3::xy(b.max_x, b.min_y)),
                matrix.point(Vec3::xy(b.max_x, b.max_y)),
                matrix.point(Vec3::xy(b.min_x, b.max_y)),
            ];
            let clipped = ViewportClipping::clip_polygon(&footprint, back, front);
            for &pt in &clipped {
                bounds = bounds.include(pt);
            }
        }

        let mut projected_image = None;
        let mut image_clip = None;
        if let Some(ref orig_img) = source.cad_image {
            if orig_img.visible && orig_img.corners.len() >= 3 {
                let mut candidate = orig_img.clone();
                for corner in &mut candidate.corners {
                    *corner = matrix.point(*corner);
                }
                for pt in &mut candidate.clip_polygon {
                    *pt = matrix.point(*pt);
                }
                let clipped = ViewportClipping::clip_polygon(&candidate.corners, back, front);
                if clipped.len() >= 3 {
                    let mut ib = Bounds2::EMPTY;
                    for &pt in &clipped {
                        ib = ib.include(pt);
                        bounds = bounds.include(pt);
                    }
                    if clipped != candidate.corners {
                        image_clip = Some(RenderClip {
                            bounds: ib,
                            polygon: clipped.clone(),
                            contours: vec![RenderContour {
                                points: clipped,
                                closed: true,
                            }],
                            inverted: false,
                        });
                    }
                    projected_image = Some(candidate);
                }
            }
        }

        bounds = Self::intersection(bounds, view.clip.bounds);
        if bounds.is_empty() {
            return None;
        }

        let vp_key = view
            .viewport_entity
            .as_ref()
            .map(|id| id.as_str())
            .unwrap_or("vp");
        let mut out = source.clone();
        out.key = format!("{vp_key}/viewport/{}", source.key);
        out.source_to_world = matrix * source.source_to_world;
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
        // Chain transformed source clips (e.g. XCLIP boundaries) with the viewport boundary clip(s)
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
                    let poly: Vec<_> = c
                        .points
                        .iter()
                        .map(|&p| {
                            let tp = matrix.point(p);
                            cb = cb.include(tp);
                            tp
                        })
                        .collect();
                    projected_contours.push(RenderContour {
                        points: poly,
                        closed: true,
                    });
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
        Some(out)
    }

    pub fn intersection(a: Bounds2, b: Bounds2) -> Bounds2 {
        if a.is_empty() || b.is_empty() {
            return Bounds2::EMPTY;
        }
        let min_x = a.min_x.max(b.min_x);
        let min_y = a.min_y.max(b.min_y);
        let max_x = a.max_x.min(b.max_x);
        let max_y = a.max_y.min(b.max_y);
        if min_x > max_x || min_y > max_y {
            Bounds2::EMPTY
        } else {
            Bounds2 {
                min_x,
                min_y,
                max_x,
                max_y,
            }
        }
    }
}

fn transform_contours(source: &[RenderContour], matrix: Affine3) -> Vec<RenderContour> {
    source
        .iter()
        .map(|c| RenderContour {
            points: c.points.iter().map(|&p| matrix.point(p)).collect(),
            closed: c.closed,
        })
        .collect()
}

fn include_contours(bounds: &mut Bounds2, contours: &[RenderContour]) {
    for c in contours {
        for &p in &c.points {
            *bounds = bounds.include(p);
        }
    }
}
