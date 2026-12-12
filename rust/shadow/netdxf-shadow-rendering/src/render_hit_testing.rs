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

/// Exact geometry-aware hit-testing utilities against a compiled [`RenderScene`].
pub struct RenderHitTesting;

impl RenderHitTesting {
    pub fn hit_test(scene: &RenderScene, point: Vec3, tolerance: f64) -> Vec<ObjectId> {
        let index = scene.spatial_index();
        Self::hit_test_with_index(scene, &index, point, tolerance)
    }

    /// Performs BVH-accelerated hit-testing using a pre-built [`netdxf_shadow_geometry::SpatialIndex`].
    pub fn hit_test_with_index(
        scene: &RenderScene,
        index: &netdxf_shadow_geometry::SpatialIndex,
        point: Vec3,
        tolerance: f64,
    ) -> Vec<ObjectId> {
        let tol = tolerance.max(0.0);
        let mut candidates = index.query_point(point, tol);
        if index.len() < scene.items.len() {
            for (i, item) in scene.items.iter().enumerate() {
                if item.bounds.is_empty() {
                    candidates.push(i);
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        candidates
            .into_iter()
            .filter_map(|idx| scene.items.get(idx))
            .filter(|item| Self::contains(item, point, tol))
            .map(|item| item.entity.clone())
            .collect()
    }

    pub fn contains(item: &RenderItem, point: Vec3, tolerance: f64) -> bool {
        if !point.x.is_finite() || !point.y.is_finite() || !tolerance.is_finite() {
            return false;
        }
        let tol = tolerance.max(0.0);
        let pt = Vec3::xy(point.x, point.y);
        let box2 = Bounds2::new(pt.x - tol, pt.y - tol, pt.x + tol, pt.y + tol);
        if !item.bounds.is_empty() && !item.bounds.intersects(box2) {
            return false;
        }
        // Respect item viewport / XCLIP clipping boundaries (including multi-contour & inverted clips)
        if !item.clips.is_empty() {
            for clip in &item.clips {
                if !Self::contains_clip(clip, pt) {
                    return false;
                }
            }
        } else if let Some(ref clip) = item.clip {
            if !Self::contains_clip(clip, pt) {
                return false;
            }
        }

        let tol_sq = tol * tol;

        // 1. Text hit-testing with text_clip and tolerance
        if item.cad_text.is_some() || item.text.is_some() {
            let text_clip_ok = item
                .text_clip
                .as_ref()
                .map_or(true, |tc| Self::contains_clip(tc, pt));
            if text_clip_ok {
                if let Some(ref ct) = item.cad_text {
                    if let Some(ref layout) = item.text_layout {
                        if !layout.bounds.is_empty() {
                            if Self::text_contains(ct, layout, pt, tol) {
                                return true;
                            }
                        } else if !item.bounds.is_empty() && item.bounds.intersects(box2) {
                            return true;
                        }
                    } else if !item.bounds.is_empty() && item.bounds.intersects(box2) {
                        return true;
                    }
                } else if item.contours.is_empty()
                    && item.strokes.is_empty()
                    && item.stroke_groups.is_empty()
                    && item.regions.is_empty()
                    && item.cad_image.is_none()
                    && !item.bounds.is_empty()
                    && item.bounds.intersects(box2)
                {
                    return true;
                }
            }
        }

        // 2. Raster image hit-testing with visible flag, image_clip, rotated corners, and clip_polygon
        if let Some(ref img) = item.cad_image {
            if img.visible && img.corners.len() >= 3 {
                let image_clip_ok = item
                    .image_clip
                    .as_ref()
                    .map_or(true, |ic| Self::contains_clip(ic, pt));
                if image_clip_ok && Self::polygon_contains_with_tolerance(&img.corners, pt, tol) {
                    if img.clip_polygon.len() < 3 {
                        return true;
                    }
                    let clip_tol = if img.clip_outside { 0.0 } else { tol };
                    let in_clip =
                        Self::polygon_contains_with_tolerance(&img.clip_polygon, pt, clip_tol);
                    if if img.clip_outside { !in_clip } else { in_clip } {
                        return true;
                    }
                }
            }
        } else if item.image.is_some()
            && item.contours.is_empty()
            && item.strokes.is_empty()
            && item.stroke_groups.is_empty()
            && item.regions.is_empty()
            && item.cad_text.is_none()
            && item.text.is_none()
        {
            let image_clip_ok = item
                .image_clip
                .as_ref()
                .map_or(true, |ic| Self::contains_clip(ic, pt));
            if image_clip_ok && !item.bounds.is_empty() && item.bounds.intersects(box2) {
                return true;
            }
        }

        // 3. Filled regions (respecting EvenOdd vs NonZero fill rule + boundary edge proximity)
        for region in &item.regions {
            if Self::contours_contain_rule(&region.contours, pt, region.fill_rule) {
                return true;
            }
            for c in &region.contours {
                if Self::contour_near(c, pt, tol_sq) {
                    return true;
                }
            }
        }

        // 4. `item.filled` closed contours
        if item.filled && Self::contours_contain_rule(&item.contours, pt, CadFillRule::EvenOdd) {
            return true;
        }

        // 5. Exact point-to-segment distance on contours, strokes, and stroke groups
        for c in item
            .contours
            .iter()
            .chain(item.strokes.iter())
            .chain(item.stroke_groups.iter().flat_map(|g| g.contours.iter()))
        {
            if Self::contour_near(c, pt, tol_sq) {
                return true;
            }
        }

        false
    }

    pub fn contains_clip(clip: &RenderClip, point: Vec3) -> bool {
        let pt = Vec3::xy(point.x, point.y);
        let contours = clip.contours();
        let has_poly = contours.iter().any(|c| c.points.len() >= 3);
        let inside = if has_poly {
            (clip.bounds.is_empty() || clip.bounds.contains(pt))
                && Self::contours_contain_rule(&contours, pt, CadFillRule::EvenOdd)
        } else if !clip.bounds.is_empty() {
            clip.bounds.contains(pt)
        } else {
            return true;
        };
        if clip.inverted {
            !inside
        } else {
            inside
        }
    }

    fn text_contains(
        ct: &netdxf_shadow_geometry::CadText,
        layout: &RichTextLayoutResult,
        point: Vec3,
        tolerance: f64,
    ) -> bool {
        let x = ct.x_axis;
        let y = ct.y_axis;
        let det = x.x * y.y - x.y * y.x;
        if !det.is_finite() || det.abs() <= 1e-18 {
            return false;
        }
        let p = point - ct.origin;
        let lx = (p.x * y.y - p.y * y.x) / det;
        let ly = (x.x * p.y - x.y * p.x) / det;
        let x_len = (x.x * x.x + x.y * x.y).sqrt();
        let y_len = (y.x * y.x + y.y * y.y).sqrt();
        let amount = tolerance * x_len.max(y_len) / det.abs();
        let b = layout.bounds;
        lx >= b.min_x - amount
            && lx <= b.max_x + amount
            && ly >= b.min_y - amount
            && ly <= b.max_y + amount
    }

    pub fn polygon_contains(polygon: &[Vec3], point: Vec3) -> bool {
        if polygon.len() < 3 {
            return false;
        }
        let mut winding = 0i32;
        for i in 0..polygon.len() {
            winding += crossing(polygon[i], polygon[(i + 1) % polygon.len()], point);
        }
        (winding.abs() & 1) != 0
    }

    pub fn polygon_contains_with_tolerance(polygon: &[Vec3], point: Vec3, tolerance: f64) -> bool {
        if polygon.len() < 3 {
            return false;
        }
        let tol_sq = tolerance.max(0.0) * tolerance.max(0.0);
        let mut winding = 0i32;
        for i in 0..polygon.len() {
            let a = polygon[i];
            let b = polygon[(i + 1) % polygon.len()];
            if point_to_segment_dist_sq(point, a, b) <= tol_sq {
                return true;
            }
            winding += crossing(a, b, point);
        }
        (winding.abs() & 1) != 0
    }

    fn contours_contain_rule(contours: &[RenderContour], point: Vec3, rule: CadFillRule) -> bool {
        let mut winding = 0i32;
        for c in contours {
            let n = c.points.len();
            if n < 3 {
                continue;
            }
            for i in 0..n {
                winding += crossing(c.points[i], c.points[(i + 1) % n], point);
            }
        }
        match rule {
            CadFillRule::NonZero => winding != 0,
            CadFillRule::EvenOdd => (winding.abs() & 1) != 0,
        }
    }

    fn contour_near(c: &RenderContour, pt: Vec3, tol_sq: f64) -> bool {
        if c.points.is_empty() {
            return false;
        }
        if c.points.len() == 1 {
            let dx = pt.x - c.points[0].x;
            let dy = pt.y - c.points[0].y;
            return dx * dx + dy * dy <= tol_sq;
        }
        for pair in c.points.windows(2) {
            if point_to_segment_dist_sq(pt, pair[0], pair[1]) <= tol_sq {
                return true;
            }
        }
        if c.closed
            && c.points.len() >= 3
            && point_to_segment_dist_sq(pt, *c.points.last().unwrap(), c.points[0]) <= tol_sq
        {
            return true;
        }
        false
    }
}

#[inline]
fn crossing(a: Vec3, b: Vec3, point: Vec3) -> i32 {
    let side = (b.x - a.x) * (point.y - a.y) - (point.x - a.x) * (b.y - a.y);
    if a.y <= point.y && b.y > point.y && side > 0.0 {
        1
    } else if a.y > point.y && b.y <= point.y && side < 0.0 {
        -1
    } else {
        0
    }
}

#[inline]
fn point_to_segment_dist_sq(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let apx = p.x - a.x;
    let apy = p.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-18 {
        return apx * apx + apy * apy;
    }
    let t = ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0);
    let dx = p.x - (a.x + abx * t);
    let dy = p.y - (a.y + aby * t);
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_testing_honors_inverted_clips() {
        let clip_poly = vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(10.0, 0.0),
            Vec3::xy(10.0, 10.0),
            Vec3::xy(0.0, 10.0),
        ];
        let item = RenderItem {
            key: "inv-line".into(),
            entity: ObjectId::new("E:1"),
            contours: vec![RenderContour {
                points: vec![Vec3::xy(-10.0, 5.0), Vec3::xy(20.0, 5.0)],
                closed: false,
            }],
            clips: vec![RenderClip {
                bounds: Bounds2::new(0.0, 0.0, 10.0, 10.0),
                polygon: clip_poly,
                contours: Vec::new(),
                inverted: true,
            }],
            bounds: Bounds2::new(-10.0, 5.0, 20.0, 5.0),
            ..RenderItem::default()
        };
        // Inside inverted clip hole -> rejected
        assert!(!RenderHitTesting::contains(&item, Vec3::xy(5.0, 5.0), 0.5));
        // Outside inverted clip hole -> hit
        assert!(RenderHitTesting::contains(&item, Vec3::xy(-5.0, 5.0), 0.5));
        assert!(RenderHitTesting::contains(&item, Vec3::xy(15.0, 5.0), 0.5));
    }
}
