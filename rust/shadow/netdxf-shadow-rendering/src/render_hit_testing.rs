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
        let tol = tolerance.max(0.0);
        let box2 = Bounds2::new(point.x - tol, point.y - tol, point.x + tol, point.y + tol);
        if !item.bounds.is_empty() && !item.bounds.intersects(box2) {
            return false;
        }
        // Respect item viewport / XCLIP clipping boundaries (including inverted clips)
        for clip in &item.clips {
            if !clip.inverted && !clip.bounds.is_empty() && !clip.bounds.intersects(box2) {
                return false;
            }
            if clip.polygon.len() >= 3 {
                let inside = Self::polygon_contains(&clip.polygon, point);
                if inside == clip.inverted {
                    return false;
                }
            }
        }
        if item.clips.is_empty() {
            if let Some(ref clip) = item.clip {
                if !clip.inverted && !clip.bounds.is_empty() && !clip.bounds.intersects(box2) {
                    return false;
                }
                if clip.polygon.len() >= 3 {
                    let inside = Self::polygon_contains(&clip.polygon, point);
                    if inside == clip.inverted {
                        return false;
                    }
                }
            }
        }

        let tol_sq = tol * tol;
        let has_vector_geom = !item.contours.is_empty()
            || !item.strokes.is_empty()
            || !item.stroke_groups.is_empty()
            || !item.regions.is_empty();

        if !has_vector_geom {
            // Text-only or image-only items fall back to their AABB bounds
            return !item.bounds.is_empty() && item.bounds.intersects(box2);
        }

        // 1. Filled regions (polygon containment + boundary edge proximity)
        for region in &item.regions {
            if Self::contours_contain(&region.contours, point) {
                return true;
            }
            for c in &region.contours {
                if Self::contour_near(c, point, tol_sq) {
                    return true;
                }
            }
        }

        // 2. `item.filled` closed contours
        if item.filled && Self::contours_contain(&item.contours, point) {
            return true;
        }

        // 3. Exact point-to-segment distance on contours, strokes, and stroke groups
        for c in item
            .contours
            .iter()
            .chain(item.strokes.iter())
            .chain(item.stroke_groups.iter().flat_map(|g| g.contours.iter()))
        {
            if Self::contour_near(c, point, tol_sq) {
                return true;
            }
        }

        // 4. Text attached to geometry (e.g. Tolerance / MultiLeader)
        if item.text.is_some() || item.cad_text.is_some() {
            if let Some(ref layout) = item.text_layout {
                if !layout.bounds.is_empty() {
                    if let Some(ref ct) = item.cad_text {
                        let b = layout.bounds;
                        let poly = [
                            ct.origin + ct.x_axis * b.min_x + ct.y_axis * b.min_y,
                            ct.origin + ct.x_axis * b.max_x + ct.y_axis * b.min_y,
                            ct.origin + ct.x_axis * b.max_x + ct.y_axis * b.max_y,
                            ct.origin + ct.x_axis * b.min_x + ct.y_axis * b.max_y,
                        ];
                        if Self::polygon_contains(&poly, point) {
                            return true;
                        }
                    }
                }
            }
        }

        false
    }

    pub fn contains_clip(clip: &RenderClip, point: Vec3) -> bool {
        if clip.polygon.len() < 3 {
            return true;
        }
        Self::polygon_contains(&clip.polygon, point) != clip.inverted
    }

    pub fn polygon_contains(polygon: &[Vec3], point: Vec3) -> bool {
        if polygon.len() < 3 {
            return false;
        }
        let mut inside = false;
        let mut j = polygon.len() - 1;
        for i in 0..polygon.len() {
            let pi = polygon[i];
            let pj = polygon[j];
            if ((pi.y > point.y) != (pj.y > point.y))
                && (point.x < (pj.x - pi.x) * (point.y - pi.y) / (pj.y - pi.y + 1e-18) + pi.x)
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    fn contours_contain(contours: &[RenderContour], point: Vec3) -> bool {
        let mut inside = false;
        for c in contours {
            if c.points.len() >= 3 && Self::polygon_contains(&c.points, point) {
                inside = !inside;
            }
        }
        inside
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
