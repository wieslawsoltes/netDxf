use crate::{
    PaperViewportProjection, RenderContour, RenderItem, RenderRegion, RenderStrokeGroup,
    StrokePattern, ViewportClipping,
};
use netdxf_shadow::{Affine3, Bounds2};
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

        let mut projected_image = source.cad_image.clone();
        if let Some(ref mut img) = projected_image {
            for corner in &mut img.corners {
                *corner = matrix.point(*corner);
                bounds = bounds.include(*corner);
            }
            for pt in &mut img.clip_polygon {
                *pt = matrix.point(*pt);
            }
        }

        bounds = Self::intersection(bounds, view.clip.bounds);
        if bounds.is_empty() && source.text.is_none() && source.image.is_none() && projected_image.is_none() {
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
        out.cad_image = projected_image;
        if let Some(ct) = &mut out.cad_text {
            let p0 = matrix.point(ct.origin);
            let px = matrix.point(ct.origin + ct.x_axis) - p0;
            let py = matrix.point(ct.origin + ct.y_axis) - p0;
            ct.origin = p0;
            ct.x_axis = px;
            ct.y_axis = py;
            if bounds.is_empty() && !view.clip.bounds.is_empty() {
                if p0.x >= view.clip.bounds.min_x - ct.height * view.scale * 4.0
                    && p0.x <= view.clip.bounds.max_x + ct.height * view.scale * 4.0
                    && p0.y >= view.clip.bounds.min_y - ct.height * view.scale * 4.0
                    && p0.y <= view.clip.bounds.max_y + ct.height * view.scale * 4.0
                {
                    bounds = Bounds2::EMPTY.include(p0);
                } else {
                    return None;
                }
            }
        }
        // Chain transformed source clips (e.g. XCLIP boundaries) with the viewport boundary clip(s)
        let vp_clip_count = if view.clip_contours.is_empty() {
            1
        } else {
            view.clip_contours.len()
        };
        let mut chained_clips = Vec::with_capacity(source.clips.len() + vp_clip_count);
        for clip in &source.clips {
            if clip.polygon.len() >= 3 {
                let mut cb = Bounds2::EMPTY;
                let poly: Vec<_> = clip
                    .polygon
                    .iter()
                    .map(|&p| {
                        let tp = matrix.point(p);
                        cb = cb.include(tp);
                        tp
                    })
                    .collect();
                chained_clips.push(crate::RenderClip {
                    bounds: cb,
                    polygon: poly,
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
