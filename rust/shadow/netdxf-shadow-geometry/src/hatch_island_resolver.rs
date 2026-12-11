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

    /// Classifies contour nesting depth in OCS using AABB fast-reject (`Curve3::bounds`) and
    /// exact 2D point-in-polygon tests, returning the indices selected by `style`.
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
            bounds_list.push(b);
            polys.push(pts);
        }

        let max_depth = match style {
            CadHatchIslandStyle::Normal => usize::MAX,
            CadHatchIslandStyle::Outer => 1,
            CadHatchIslandStyle::Ignore => 0,
        };
        let mut selected = Vec::with_capacity(n);
        for i in 0..n {
            let Some(&probe) = polys[i].first() else {
                continue;
            };
            let bi = bounds_list[i];
            let mut depth = 0usize;
            for j in 0..n {
                if i == j {
                    continue;
                }
                let bj = bounds_list[j];
                if bj.is_empty()
                    || probe.x < bj.min_x - options.contact_tolerance
                    || probe.x > bj.max_x + options.contact_tolerance
                    || probe.y < bj.min_y - options.contact_tolerance
                    || probe.y > bj.max_y + options.contact_tolerance
                {
                    continue;
                }
                // If AABBs are identical, break ties cleanly without self-nesting.
                if !bi.is_empty()
                    && (bj.width() * bj.height() < bi.width() * bi.height() - 1e-12)
                {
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
        let mut boundaries = Vec::with_capacity(bounds_list.len());
        for (i, &b) in bounds_list.iter().enumerate() {
            let mut parent: isize = -1;
            let mut best_area = f64::INFINITY;
            let mut depth = 0usize;
            let b_area = b.width() * b.height();
            for (j, &other) in bounds_list.iter().enumerate() {
                if i != j
                    && !other.is_empty()
                    && !b.is_empty()
                    && other.min_x <= b.min_x
                    && other.min_y <= b.min_y
                    && other.max_x >= b.max_x
                    && other.max_y >= b.max_y
                {
                    let other_area = other.width() * other.height();
                    // Break ties on identical AABBs by lower index to prevent cycles.
                    let strictly_contains =
                        other_area > b_area + 1e-12 || ((other_area - b_area).abs() <= 1e-12 && j < i);
                    if strictly_contains {
                        depth += 1;
                        if other_area < best_area {
                            best_area = other_area;
                            parent = j as isize;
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

fn point_in_polygon_2d(pt: Vec3, poly: &[Vec3]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let pi = poly[i];
        let pj = poly[j];
        if ((pi.y > pt.y) != (pj.y > pt.y))
            && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

