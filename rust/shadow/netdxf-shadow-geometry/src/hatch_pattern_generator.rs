#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadPatternLine {
    pub origin: Vec3,
    pub angle: f64,
    pub delta: Vec3,
    pub dashes: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HatchPatternOptions {
    pub boundary_tolerance: f64,
    pub maximum_rows: usize,
    pub maximum_segments: usize,
    pub maximum_boundary_points: usize,
    pub maximum_edge_visits: usize,
}

impl Default for HatchPatternOptions {
    fn default() -> Self {
        Self {
            boundary_tolerance: 0.01,
            maximum_rows: 10_000,
            maximum_segments: 100_000,
            maximum_boundary_points: 262_144,
            maximum_edge_visits: 1_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DashInterval {
    pub start: f64,
    pub end: f64,
}

impl DashInterval {
    pub fn is_dot(&self) -> bool {
        (self.end - self.start).abs() <= 1e-9
    }
}

pub struct DashPattern;

impl DashPattern {
    pub fn clip(dashes: &[f64], start: f64, end: f64) -> Vec<DashInterval> {
        Self::intervals(dashes, start, end)
    }

    /// Generates origin-anchored dash intervals clipped to `[start, end]`, matching DXF
    /// signed dash definitions (`> 0` = dash, `< 0` = gap, `0` = dot).
    pub fn intervals_anchored(
        dashes: &[f64],
        anchor: f64,
        start: f64,
        end: f64,
    ) -> Vec<DashInterval> {
        if end <= start {
            return Vec::new();
        }
        if dashes.is_empty() {
            return vec![DashInterval { start, end }];
        }
        let period: f64 = dashes.iter().map(|d| d.abs()).sum();
        if period <= 1e-12 {
            return vec![DashInterval { start, end }];
        }
        let k0 = ((start - anchor) / period).floor();
        let mut pos = anchor + k0 * period;
        let mut out = Vec::new();
        let mut guard = 0usize;
        while pos < end && guard < 10_000 {
            guard += 1;
            for &d in dashes {
                let len = d.abs();
                let seg_end = pos + len;
                if d >= 0.0 && seg_end >= start && pos <= end {
                    let s = pos.max(start);
                    let e = seg_end.min(end);
                    if e >= s {
                        out.push(DashInterval { start: s, end: e });
                    }
                }
                pos = seg_end;
                if pos >= end {
                    break;
                }
            }
        }
        out
    }

    pub fn intervals(dashes: &[f64], start: f64, end: f64) -> Vec<DashInterval> {
        Self::intervals_anchored(dashes, start, start, end)
    }
}

pub struct HatchPatternGenerator;

impl HatchPatternGenerator {
    pub fn generate(
        bounds: Bounds2,
        pattern: &CadPatternLine,
        options: &HatchPatternOptions,
    ) -> Vec<(Vec3, Vec3)> {
        Self::generate_line_rows(bounds, pattern, options)
    }

    pub fn generate_line_rows(
        bounds: Bounds2,
        pattern: &CadPatternLine,
        options: &HatchPatternOptions,
    ) -> Vec<(Vec3, Vec3)> {
        if bounds.is_empty() {
            return Vec::new();
        }
        let (stagger_step, spacing) = if pattern.delta.y < 0.0 {
            (-pattern.delta.x, -pattern.delta.y)
        } else {
            (pattern.delta.x, pattern.delta.y)
        };
        if !spacing.is_finite() || spacing <= 1e-9 {
            return Vec::new();
        }
        let rad = pattern.angle.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let dir = Vec3::xy(cos_a, sin_a);
        let normal = Vec3::xy(-sin_a, cos_a);
        let origin = Vec3::xy(pattern.origin.x, pattern.origin.y);

        let corners = [
            Vec3::xy(bounds.min_x, bounds.min_y),
            Vec3::xy(bounds.max_x, bounds.min_y),
            Vec3::xy(bounds.max_x, bounds.max_y),
            Vec3::xy(bounds.min_x, bounds.max_y),
        ];
        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for c in corners {
            let rel = c - origin;
            let u = Vec3::dot(rel, dir);
            let v = Vec3::dot(rel, normal);
            u_min = u_min.min(u);
            u_max = u_max.max(u);
            v_min = v_min.min(v);
            v_max = v_max.max(v);
        }

        let row_start_f = (v_min / spacing).floor();
        let row_end_f = (v_max / spacing).ceil();
        if !row_start_f.is_finite()
            || !row_end_f.is_finite()
            || row_start_f < (i64::MIN as f64 * 0.5)
            || row_end_f > (i64::MAX as f64 * 0.5)
            || (row_end_f - row_start_f) > options.maximum_rows as f64
        {
            return Vec::new();
        }
        let row_start = row_start_f as i64;
        let row_end = row_end_f as i64;
        let mut out = Vec::new();
        for (rows, row_idx) in (row_start..=row_end).enumerate() {
            if rows >= options.maximum_rows || out.len() >= options.maximum_segments {
                break;
            }
            let v = row_idx as f64 * spacing;
            let stagger = row_idx as f64 * stagger_step;
            let base = origin + normal * v;
            if pattern.dashes.is_empty() {
                out.push((base + dir * u_min, base + dir * u_max));
            } else {
                for iv in DashPattern::intervals_anchored(&pattern.dashes, stagger, u_min, u_max) {
                    if out.len() >= options.maximum_segments {
                        break;
                    }
                    out.push((base + dir * iv.start, base + dir * iv.end));
                }
            }
        }
        out
    }

    /// Generates pattern hatch segments clipped accurately against closed 2D OCS boundary loops
    /// using scanline intersection in the pattern's rotated `(u, v)` coordinate frame, preserving
    /// even-odd islands/holes!
    pub fn generate_clipped(
        loops: &[Vec<Vec3>],
        pattern: &CadPatternLine,
        elevation: f64,
        options: &HatchPatternOptions,
    ) -> Vec<(Vec3, Vec3)> {
        if loops.is_empty() {
            return Vec::new();
        }
        let (stagger_step, spacing) = if pattern.delta.y < 0.0 {
            (-pattern.delta.x, -pattern.delta.y)
        } else {
            (pattern.delta.x, pattern.delta.y)
        };
        if !spacing.is_finite() || spacing <= 1e-9 {
            return Vec::new();
        }
        let rad = pattern.angle.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let dir = Vec3::xy(cos_a, sin_a);
        let normal = Vec3::xy(-sin_a, cos_a);
        let origin = Vec3::xy(pattern.origin.x, pattern.origin.y);

        // Transform all non-horizontal boundary edges into pattern-aligned (u, v) space
        // and sort by v_min for active-edge sweep-line scanline intersection.
        #[derive(Clone, Copy)]
        struct SweepEdge {
            v_min: f64,
            v_max: f64,
            u_at_min: f64,
            inv_slope: f64,
        }
        let mut edges_uv: Vec<SweepEdge> = Vec::new();
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for lp in loops {
            if lp.len() < 3 {
                continue;
            }
            let n = lp.len();
            for i in 0..n {
                let a = lp[i];
                let b = lp[(i + 1) % n];
                let ra = Vec3::xy(a.x - origin.x, a.y - origin.y);
                let rb = Vec3::xy(b.x - origin.x, b.y - origin.y);
                let ua = ra.x * cos_a + ra.y * sin_a;
                let va = -ra.x * sin_a + ra.y * cos_a;
                let ub = rb.x * cos_a + rb.y * sin_a;
                let vb = -rb.x * sin_a + rb.y * cos_a;
                v_min = v_min.min(va).min(vb);
                v_max = v_max.max(va).max(vb);
                let dv = vb - va;
                if dv.abs() > 1e-12 {
                    let (e_v_min, e_v_max, u_at_min, u_at_max) = if va < vb {
                        (va, vb, ua, ub)
                    } else {
                        (vb, va, ub, ua)
                    };
                    edges_uv.push(SweepEdge {
                        v_min: e_v_min,
                        v_max: e_v_max,
                        u_at_min,
                        inv_slope: (u_at_max - u_at_min) / (e_v_max - e_v_min),
                    });
                }
            }
        }
        if edges_uv.is_empty() || !v_min.is_finite() || !v_max.is_finite() {
            return Vec::new();
        }
        edges_uv.sort_by(|a, b| a.v_min.total_cmp(&b.v_min));

        let row_start_f = (v_min / spacing).floor();
        let row_end_f = (v_max / spacing).ceil();
        if !row_start_f.is_finite()
            || !row_end_f.is_finite()
            || row_start_f < (i64::MIN as f64 * 0.5)
            || row_end_f > (i64::MAX as f64 * 0.5)
        {
            return Vec::new();
        }
        let span_f = row_end_f - row_start_f + 1.0;
        if !span_f.is_finite() || span_f <= 0.0 {
            return Vec::new();
        }
        let row_start = row_start_f as i64;
        let row_end = row_end_f as i64;
        // Respect caller's `options.maximum_rows` without silent decimation below the budget.
        let max_rows = options.maximum_rows.max(1);
        let row_step_f = if span_f > max_rows as f64 {
            (span_f / (max_rows as f64)).ceil().max(1.0)
        } else {
            1.0
        };
        if !row_step_f.is_finite() || row_step_f > (i64::MAX as f64 * 0.5) {
            return Vec::new();
        }
        let row_step: i64 = (row_step_f as i64).max(1);

        let mut out = Vec::new();
        let mut crossings: Vec<f64> = Vec::new();
        let mut active: Vec<SweepEdge> = Vec::new();
        let mut next_edge = 0usize;
        let mut row_idx = row_start;
        while row_idx <= row_end {
            if out.len() >= options.maximum_segments {
                break;
            }
            let v = row_idx as f64 * spacing;
            while next_edge < edges_uv.len() && edges_uv[next_edge].v_min <= v {
                let e = edges_uv[next_edge];
                next_edge += 1;
                if v < e.v_max {
                    active.push(e);
                }
            }
            active.retain(|e| v < e.v_max);
            crossings.clear();
            for e in &active {
                crossings.push(e.u_at_min + (v - e.v_min) * e.inv_slope);
            }
            if crossings.len() >= 2 {
                crossings.sort_by(|a, b| a.total_cmp(b));
                let stagger = row_idx as f64 * stagger_step;
                let base = Vec3::new(
                    origin.x + normal.x * v,
                    origin.y + normal.y * v,
                    elevation,
                );
                for pair in crossings.chunks_exact(2) {
                    let u_start = pair[0];
                    let u_end = pair[1];
                    if u_end - u_start <= 1e-9 {
                        continue;
                    }
                    if pattern.dashes.is_empty() {
                        out.push((
                            Vec3::new(base.x + dir.x * u_start, base.y + dir.y * u_start, elevation),
                            Vec3::new(base.x + dir.x * u_end, base.y + dir.y * u_end, elevation),
                        ));
                    } else {
                        for iv in DashPattern::intervals_anchored(
                            &pattern.dashes,
                            stagger,
                            u_start,
                            u_end,
                        ) {
                            if out.len() >= options.maximum_segments {
                                break;
                            }
                            out.push((
                                Vec3::new(
                                    base.x + dir.x * iv.start,
                                    base.y + dir.y * iv.start,
                                    elevation,
                                ),
                                Vec3::new(
                                    base.x + dir.x * iv.end,
                                    base.y + dir.y * iv.end,
                                    elevation,
                                ),
                            ));
                        }
                    }
                    if out.len() >= options.maximum_segments {
                        break;
                    }
                }
            }
            let Some(next_row) = row_idx.checked_add(row_step) else {
                break;
            };
            row_idx = next_row;
        }
        out
    }
}
