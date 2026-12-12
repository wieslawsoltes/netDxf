#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CadHatchIslandStyle {
    #[default]
    Normal,
    Outer,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HatchIslandOptions {
    pub boundary_tolerance: f64,
    pub contact_tolerance: f64,
    pub maximum_boundaries: usize,
    pub maximum_contours: usize,
    pub maximum_boundary_points: usize,
    pub maximum_segment_comparisons: usize,
    pub maximum_containment_edge_visits: usize,
}

impl Default for HatchIslandOptions {
    fn default() -> Self {
        Self {
            boundary_tolerance: 0.01,
            contact_tolerance: 1e-9,
            maximum_boundaries: 16_384,
            maximum_contours: 16_384,
            maximum_boundary_points: 262_144,
            maximum_segment_comparisons: 1_000_000,
            maximum_containment_edge_visits: 1_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HatchBoundaryInfo {
    pub source_index: usize,
    pub parent_index: isize,
    pub depth: usize,
    pub bounds: Bounds2,
}

#[derive(Debug, Clone, Default)]
pub struct HatchBoundaryTopology {
    pub boundaries: Vec<HatchBoundaryInfo>,
    pub loops: Vec<HatchBoundaryInfo>,
    pub sampled_point_count: usize,
    pub segment_comparisons: usize,
    pub containment_edge_visits: usize,
}

impl HatchBoundaryTopology {
    pub fn select(&self, style: CadHatchIslandStyle) -> Vec<HatchBoundaryInfo> {
        self.boundaries
            .iter()
            .copied()
            .filter(|b| match style {
                CadHatchIslandStyle::Normal => true,
                CadHatchIslandStyle::Outer => b.depth <= 1,
                CadHatchIslandStyle::Ignore => b.depth == 0,
            })
            .collect()
    }
}

pub struct HatchIslandResolver;

impl HatchIslandResolver {
    pub fn analyze(bounds_list: &[Bounds2], options: &HatchIslandOptions) -> HatchBoundaryTopology {
        Self::resolve(bounds_list, options)
    }

    pub fn select(
        topology: &HatchBoundaryTopology,
        style: CadHatchIslandStyle,
    ) -> Vec<HatchBoundaryInfo> {
        topology.select(style)
    }

    /// Classifies contour nesting depth in OCS using a BVH [`SpatialIndex`], signed shoelace
    /// polygon area ordering, and interior-point probing so concave, L-shaped, and slender
    /// diagonal loops classify accurately.
    pub fn select_contours(
        contours: &[CadContour],
        style: CadHatchIslandStyle,
        options: &HatchIslandOptions,
    ) -> Vec<usize> {
        let n = contours.len().min(options.maximum_boundaries.max(1));
        if n <= 1 || style == CadHatchIslandStyle::Normal {
            return (0..n).collect();
        }
        let sample_opts = SamplingOptions {
            tolerance: options.boundary_tolerance.max(0.01),
            ..Default::default()
        };
        let mut bounds_list = Vec::with_capacity(n);
        let mut polys: Vec<Vec<Vec3>> = Vec::with_capacity(n);
        let mut areas: Vec<f64> = Vec::with_capacity(n);
        for c in contours.iter().take(n) {
            let mut b = Bounds2::EMPTY;
            let mut pts = Vec::new();
            for cv in &c.curves {
                b = b.union(cv.bounds());
                for (i, p) in CurveSampler::sample(cv, &sample_opts).into_iter().enumerate() {
                    if i == 0 && !pts.is_empty() {
                        continue;
                    }
                    pts.push(p);
                }
            }
            // Remove duplicate closing vertex if equal to start vertex
            if pts.len() >= 2 {
                let first = pts[0];
                let last = *pts.last().unwrap();
                if (first.x - last.x).abs() <= 1e-12 && (first.y - last.y).abs() <= 1e-12 {
                    pts.pop();
                }
            }
            let area = signed_polygon_area_2d(&pts).abs();
            bounds_list.push(b);
            polys.push(pts);
            areas.push(area);
        }

        let spatial = SpatialIndex::from_bounds(
            bounds_list
                .iter()
                .enumerate()
                .filter(|(_, b)| !b.is_empty())
                .map(|(i, &b)| (b, i)),
        );
        let probe_tol = options.contact_tolerance.max(1e-9);

        let max_depth = match style {
            CadHatchIslandStyle::Normal => usize::MAX,
            CadHatchIslandStyle::Outer => 1,
            CadHatchIslandStyle::Ignore => 0,
        };
        let mut selected = Vec::with_capacity(n);
        for i in 0..n {
            let Some(probe) = interior_probe_point(&polys[i]) else {
                continue;
            };
            if !probe.x.is_finite() || !probe.y.is_finite() {
                continue;
            }
            let area_i = areas[i];
            if !area_i.is_finite() {
                continue;
            }
            let mut depth = 0usize;
            let candidates = spatial.query_point(probe, probe_tol);
            for j in candidates {
                if i == j {
                    continue;
                }
                let area_j = areas[j];
                if !area_j.is_finite() {
                    continue;
                }
                // Only strictly larger-area loops can contain loop `i` (break identical-area ties by lower index).
                if area_j < area_i - 1e-9 || ((area_j - area_i).abs() <= 1e-9 && j >= i) {
                    continue;
                }
                if point_in_polygon_2d(probe, &polys[j]) {
                    depth += 1;
                }
            }
            if depth <= max_depth {
                selected.push(i);
            }
        }
        if selected.is_empty() {
            (0..n).collect()
        } else {
            selected
        }
    }

    pub fn resolve(bounds_list: &[Bounds2], _options: &HatchIslandOptions) -> HatchBoundaryTopology {
        let spatial = SpatialIndex::from_bounds(
            bounds_list
                .iter()
                .enumerate()
                .filter(|(_, b)| !b.is_empty())
                .map(|(i, &b)| (b, i)),
        );
        let mut boundaries = Vec::with_capacity(bounds_list.len());
        for (i, &b) in bounds_list.iter().enumerate() {
            let mut parent: isize = -1;
            let mut best_area = f64::INFINITY;
            let mut depth = 0usize;
            if !b.is_empty() {
                let b_area = b.width() * b.height();
                for j in spatial.query_bounds(b) {
                    if i == j {
                        continue;
                    }
                    let other = bounds_list[j];
                    if !other.is_empty()
                        && other.min_x <= b.min_x
                        && other.min_y <= b.min_y
                        && other.max_x >= b.max_x
                        && other.max_y >= b.max_y
                    {
                        let other_area = other.width() * other.height();
                        // Break ties on identical AABBs by lower index to prevent cycles.
                        let strictly_contains = other_area > b_area + 1e-12
                            || ((other_area - b_area).abs() <= 1e-12 && j < i);
                        if strictly_contains {
                            depth += 1;
                            if other_area < best_area {
                                best_area = other_area;
                                parent = j as isize;
                            }
                        }
                    }
                }
            }
            boundaries.push(HatchBoundaryInfo {
                source_index: i,
                parent_index: parent,
                depth,
                bounds: b,
            });
        }
        HatchBoundaryTopology {
            loops: boundaries.clone(),
            boundaries,
            ..Default::default()
        }
    }
}

/// Computes the signed 2D shoelace area of a polygon (`> 0` CCW, `< 0` CW).
pub(crate) fn signed_polygon_area_2d(poly: &[Vec3]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if !a.x.is_finite() || !a.y.is_finite() || !b.x.is_finite() || !b.y.is_finite() {
            continue;
        }
        sum += a.x * b.y - b.x * a.y;
    }
    0.5 * sum
}

/// Finds a point strictly inside a simple 2D polygon using horizontal scanline-slab
/// intersection midpoints, falling back to the area centroid and finally the first finite vertex
/// for degenerate polygons.
pub(crate) fn interior_probe_point(poly: &[Vec3]) -> Option<Vec3> {
    if poly.is_empty() {
        return None;
    }
    let first_finite = poly.iter().copied().find(|p| p.x.is_finite() && p.y.is_finite());
    if poly.len() < 3 {
        return first_finite;
    }

    // Collect distinct sorted Y coordinates of finite vertices.
    let mut ys: Vec<f64> = poly
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| p.y)
        .collect();
    if ys.len() < 2 {
        return first_finite;
    }
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
    if ys.len() < 2 {
        return first_finite;
    }

    // Check slabs between consecutive distinct Y values; pick the widest interior horizontal chord
    // so even slender diagonal or concave L-shaped polygons yield a well-centered interior point.
    let mut best_pt: Option<Vec3> = None;
    let mut best_span = 0.0f64;
    let mut crossings = Vec::new();
    let n = poly.len();
    // Sample up to 16 slabs spread across the polygon's vertical span (always including the middle).
    let slab_count = ys.len() - 1;
    let step = (slab_count / 16).max(1);
    let mut slab_indices: Vec<usize> = (0..slab_count).step_by(step).collect();
    let mid_slab = slab_count / 2;
    if !slab_indices.contains(&mid_slab) {
        slab_indices.push(mid_slab);
    }

    for s in slab_indices {
        let y_mid = 0.5 * (ys[s] + ys[s + 1]);
        crossings.clear();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            if !a.x.is_finite() || !a.y.is_finite() || !b.x.is_finite() || !b.y.is_finite() {
                continue;
            }
            if (a.y > y_mid) != (b.y > y_mid) {
                let t = (y_mid - a.y) / (b.y - a.y);
                let x_hit = a.x + t * (b.x - a.x);
                if x_hit.is_finite() {
                    crossings.push(x_hit);
                }
            }
        }
        if crossings.len() >= 2 {
            crossings.sort_by(|a, b| a.total_cmp(b));
            for pair in crossings.chunks_exact(2) {
                let span = pair[1] - pair[0];
                if span > best_span {
                    let cand = Vec3::xy(0.5 * (pair[0] + pair[1]), y_mid);
                    if cand.x.is_finite() && cand.y.is_finite() && point_in_polygon_2d(cand, poly) {
                        best_span = span;
                        best_pt = Some(cand);
                    }
                }
            }
        }
    }

    if let Some(pt) = best_pt {
        return Some(pt);
    }

    // Fallback: area centroid if inside polygon, otherwise first finite vertex.
    let area2 = signed_polygon_area_2d(poly) * 2.0;
    if area2.is_finite() && area2.abs() > 1e-12 {
        let mut cx = 0.0;
        let mut cy = 0.0;
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            if !a.x.is_finite() || !a.y.is_finite() || !b.x.is_finite() || !b.y.is_finite() {
                continue;
            }
            let cross = a.x * b.y - b.x * a.y;
            cx += (a.x + b.x) * cross;
            cy += (a.y + b.y) * cross;
        }
        let inv = 1.0 / (3.0 * area2);
        let centroid = Vec3::xy(cx * inv, cy * inv);
        if centroid.x.is_finite() && centroid.y.is_finite() && point_in_polygon_2d(centroid, poly) {
            return Some(centroid);
        }
    }
    first_finite
}

fn point_in_polygon_2d(pt: Vec3, poly: &[Vec3]) -> bool {
    if poly.len() < 3 || !pt.x.is_finite() || !pt.y.is_finite() {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let pi = poly[i];
        let pj = poly[j];
        if pi.x.is_finite()
            && pi.y.is_finite()
            && pj.x.is_finite()
            && pj.y.is_finite()
            && ((pi.y > pt.y) != (pj.y > pt.y))
            && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed_poly(pts: &[(f64, f64)]) -> CadContour {
        let mut curves = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            curves.push(Curve3::Line(LineCurve {
                a: Vec3::xy(a.0, a.1),
                b: Vec3::xy(b.0, b.1),
            }));
        }
        CadContour {
            curves,
            closed: true,
            restart_linetype_at_curves: false,
        }
    }

    #[test]
    fn l_shaped_loop_and_notch_box_classify_accurately_with_shoelace_area_and_interior_probe() {
        // Large L-shaped outer loop (area = 100*100 - 60*60 = 6400)
        // A box sitting inside the L's concave notch (area = 40*40 = 1600) is NOT inside the L!
        // A small hole inside the vertical leg of the L (area = 10*10 = 100) IS inside the L (depth 1).
        // A tiny island inside that hole (area = 4*4 = 16) is depth 2.
        let l_shape = closed_poly(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 40.0),
            (40.0, 40.0),
            (40.0, 100.0),
            (0.0, 100.0),
        ]);
        let notch_box = closed_poly(&[(50.0, 50.0), (90.0, 50.0), (90.0, 90.0), (50.0, 90.0)]);
        let leg_hole = closed_poly(&[(10.0, 50.0), (30.0, 50.0), (30.0, 90.0), (10.0, 90.0)]);
        let leg_island = closed_poly(&[(16.0, 65.0), (24.0, 65.0), (24.0, 75.0), (16.0, 75.0)]);

        let contours = vec![l_shape, notch_box, leg_hole, leg_island];
        let opts = HatchIslandOptions::default();

        // Ignore style (depth == 0): keeps L-shape (0) and notch box (1), rejects hole (2) & island (3)
        let ignored = HatchIslandResolver::select_contours(&contours, CadHatchIslandStyle::Ignore, &opts);
        assert_eq!(ignored, vec![0, 1]);

        // Outer style (depth <= 1): keeps L-shape (0), notch box (1), and hole (2), rejects island (3)
        let outer = HatchIslandResolver::select_contours(&contours, CadHatchIslandStyle::Outer, &opts);
        assert_eq!(outer, vec![0, 1, 2]);
    }

    #[test]
    fn slender_diagonal_bar_with_large_aabb_does_not_falsely_contain_nearby_square() {
        // Slender diagonal strip from (0,0) to (100,100) with width ~2 -> huge AABB (10000), tiny polygon area (~200).
        // Square at (10, 70)..(30, 90) -> smaller AABB (400) but LARGER polygon area (400), outside the strip.
        // Tiny square at (50, 50) inside the diagonal strip -> actually contained (depth 1).
        let diagonal = closed_poly(&[(0.0, 1.0), (1.0, 0.0), (101.0, 100.0), (100.0, 101.0)]);
        let nearby_square = closed_poly(&[(10.0, 70.0), (30.0, 70.0), (30.0, 90.0), (10.0, 90.0)]);
        let inside_tiny = closed_poly(&[(50.2, 50.2), (50.8, 50.2), (50.8, 50.8), (50.2, 50.8)]);

        let contours = vec![diagonal, nearby_square, inside_tiny];
        let opts = HatchIslandOptions::default();
        let ignored = HatchIslandResolver::select_contours(&contours, CadHatchIslandStyle::Ignore, &opts);
        assert_eq!(ignored, vec![0, 1]);
    }
}

