#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

const BVH_LEAF_MAX: usize = 8;

#[derive(Debug, Clone, Copy)]
struct BvhNode {
    bounds: Bounds2,
    /// For leaves (`count > 0`): start index into `items`.
    /// For internal nodes (`count == 0`): index of left child (`right = left + 1`).
    first_or_left: usize,
    count: usize,
}

/// 2D AABB Bounding Volume Hierarchy (BVH) spatial index for fast hit-testing and viewport culling.
#[derive(Debug, Clone, Default)]
pub struct SpatialIndex {
    items: Vec<(Bounds2, usize)>,
    nodes: Vec<BvhNode>,
    pub refit_count: usize,
}

#[inline]
fn is_valid_bounds(b: Bounds2) -> bool {
    !b.is_empty()
        && b.min_x.is_finite()
        && b.min_y.is_finite()
        && b.max_x.is_finite()
        && b.max_y.is_finite()
}

impl SpatialIndex {
    pub fn build(occurrences: &[CadOccurrence]) -> Self {
        Self::from_bounds(
            occurrences
                .iter()
                .enumerate()
                .filter(|(_, o)| is_valid_bounds(o.bounds))
                .map(|(i, o)| (o.bounds, i)),
        )
    }

    /// Builds a 2D BVH spatial index directly from `(bounds, item_index)` pairs.
    pub fn from_bounds<I>(bounds: I) -> Self
    where
        I: IntoIterator<Item = (Bounds2, usize)>,
    {
        let mut items: Vec<(Bounds2, usize)> = bounds
            .into_iter()
            .filter(|(b, _)| is_valid_bounds(*b))
            .collect();
        let nodes = build_bvh(&mut items);
        Self {
            items,
            nodes,
            refit_count: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[inline]
    pub fn bounds(&self) -> Bounds2 {
        self.nodes.first().map_or(Bounds2::EMPTY, |n| n.bounds)
    }

    pub fn refit(&mut self, occurrences: &[CadOccurrence]) {
        self.items = occurrences
            .iter()
            .enumerate()
            .filter(|(_, o)| is_valid_bounds(o.bounds))
            .map(|(i, o)| (o.bounds, i))
            .collect();
        self.nodes = build_bvh(&mut self.items);
        self.refit_count += 1;
    }

    #[inline]
    pub fn query_bounds(&self, region: Bounds2) -> Vec<usize> {
        self.query(region)
    }

    pub fn query(&self, region: Bounds2) -> Vec<usize> {
        if self.nodes.is_empty() || !is_valid_bounds(region) {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut stack = [0usize; 64];
        let mut top = 0usize;
        if self.nodes[0].bounds.intersects(region) {
            stack[0] = 0;
            top = 1;
        }
        while top > 0 {
            top -= 1;
            let node = self.nodes[stack[top]];
            if node.count > 0 {
                let end = node.first_or_left + node.count;
                for &(b, idx) in &self.items[node.first_or_left..end] {
                    if b.intersects(region) {
                        results.push(idx);
                    }
                }
            } else {
                let left = node.first_or_left;
                let right = left + 1;
                if right < self.nodes.len()
                    && self.nodes[right].bounds.intersects(region)
                    && top < stack.len()
                {
                    stack[top] = right;
                    top += 1;
                }
                if left < self.nodes.len()
                    && self.nodes[left].bounds.intersects(region)
                    && top < stack.len()
                {
                    stack[top] = left;
                    top += 1;
                }
            }
        }
        results
    }

    pub fn query_point(&self, point: Vec3, tolerance: f64) -> Vec<usize> {
        let region = Bounds2::new(
            point.x - tolerance,
            point.y - tolerance,
            point.x + tolerance,
            point.y + tolerance,
        );
        self.query(region)
    }
}

fn build_bvh(items: &mut [(Bounds2, usize)]) -> Vec<BvhNode> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut nodes = Vec::with_capacity((items.len() / BVH_LEAF_MAX.max(1)) * 2 + 2);
    nodes.push(BvhNode {
        bounds: Bounds2::EMPTY,
        first_or_left: 0,
        count: items.len(),
    });
    subdivide(items, &mut nodes, 0, 0, items.len(), 0);
    nodes
}

fn subdivide(
    items: &mut [(Bounds2, usize)],
    nodes: &mut Vec<BvhNode>,
    node_idx: usize,
    start: usize,
    count: usize,
    depth: usize,
) {
    let mut bounds = Bounds2::EMPTY;
    let mut c_min_x = f64::INFINITY;
    let mut c_max_x = f64::NEG_INFINITY;
    let mut c_min_y = f64::INFINITY;
    let mut c_max_y = f64::NEG_INFINITY;
    for &(b, _) in &items[start..start + count] {
        bounds = bounds.union(b);
        let cx = (b.min_x + b.max_x) * 0.5;
        let cy = (b.min_y + b.max_y) * 0.5;
        c_min_x = c_min_x.min(cx);
        c_max_x = c_max_x.max(cx);
        c_min_y = c_min_y.min(cy);
        c_max_y = c_max_y.max(cy);
    }
    nodes[node_idx].bounds = bounds;
    if count <= BVH_LEAF_MAX || depth >= 28 {
        nodes[node_idx].first_or_left = start;
        nodes[node_idx].count = count;
        return;
    }

    let split_x = (c_max_x - c_min_x) >= (c_max_y - c_min_y);
    let mid = count / 2;
    let slice = &mut items[start..start + count];
    if split_x {
        slice.select_nth_unstable_by(mid, |a, b| {
            let ax = a.0.min_x + a.0.max_x;
            let bx = b.0.min_x + b.0.max_x;
            ax.total_cmp(&bx)
        });
    } else {
        slice.select_nth_unstable_by(mid, |a, b| {
            let ay = a.0.min_y + a.0.max_y;
            let by = b.0.min_y + b.0.max_y;
            ay.total_cmp(&by)
        });
    }

    let left_idx = nodes.len();
    nodes.push(BvhNode {
        bounds: Bounds2::EMPTY,
        first_or_left: start,
        count: mid,
    });
    nodes.push(BvhNode {
        bounds: Bounds2::EMPTY,
        first_or_left: start + mid,
        count: count - mid,
    });
    nodes[node_idx].first_or_left = left_idx;
    nodes[node_idx].count = 0;

    subdivide(items, nodes, left_idx, start, mid, depth + 1);
    subdivide(items, nodes, left_idx + 1, start + mid, count - mid, depth + 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_occ(i: usize, x: f64, y: f64) -> CadOccurrence {
        CadOccurrence {
            key: format!("occ-{i}"),
            entity: ObjectId::new(format!("E:{i}")),
            insert_path: Vec::new(),
            transform: Affine3::IDENTITY,
            style: CadStyle::default(),
            geometry: CadGeometry::default(),
            bounds: Bounds2::new(x, y, x + 2.0, y + 2.0),
            components: Vec::new(),
            clip_polygons: Vec::new(),
            clip_inversions: Vec::new(),
        }
    }

    #[test]
    fn bvh_spatial_index_queries_and_refits_accurately() {
        let mut occs = Vec::new();
        for i in 0..64 {
            let gx = (i % 8) as f64 * 10.0;
            let gy = (i / 8) as f64 * 10.0;
            occs.push(make_occ(i, gx, gy));
        }
        let mut index = SpatialIndex::build(&occs);
        let b = index.bounds();
        assert!((b.min_x - 0.0).abs() < 1e-9 && (b.max_x - 72.0).abs() < 1e-9);

        let mut hits = index.query(Bounds2::new(19.0, 19.0, 31.0, 31.0));
        hits.sort_unstable();
        // Cells (2,2)=18, (3,2)=19, (2,3)=26, (3,3)=27
        assert_eq!(hits, vec![18, 19, 26, 27]);

        let pt_hits = index.query_point(Vec3::xy(1.0, 1.0), 0.5);
        assert_eq!(pt_hits, vec![0]);

        occs[0].bounds = Bounds2::new(500.0, 500.0, 502.0, 502.0);
        index.refit(&occs);
        assert_eq!(index.refit_count, 1);
        assert!(index.query_point(Vec3::xy(1.0, 1.0), 0.5).is_empty());
        assert_eq!(index.query_point(Vec3::xy(501.0, 501.0), 0.5), vec![0]);
    }
}

