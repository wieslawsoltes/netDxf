use crate::{clip_dash_pattern, RenderContour};
use netdxf_shadow::Vec3;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Applies dash/gap stroke patterns to rendered polyline contours (`StrokePattern.cs`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StrokePattern {
    pub dashes: Vec<f64>,
    pub phase: f64,
}

impl StrokePattern {
    /// Splits `contour` into dashed sub-contours according to `self.dashes` and `self.phase`
    /// using an O(I + V) monotonic edge cursor.
    pub fn apply(&self, contour: &RenderContour) -> Vec<RenderContour> {
        if self.dashes.is_empty() || contour.points.len() < 2 {
            return vec![contour.clone()];
        }

        // Borrow `contour.points` directly when open or already closed; only allocate when closing.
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

        let n = pts.len();
        if n < 2 {
            return vec![contour.clone()];
        }

        // Compute cumulative arc lengths.
        let mut cum = Vec::with_capacity(n);
        cum.push(0.0);
        let mut acc = 0.0;
        for w in pts.windows(2) {
            acc += Vec3::distance(w[0], w[1]);
            cum.push(acc);
        }
        if acc <= 1e-12 {
            return vec![contour.clone()];
        }

        let intervals = clip_dash_pattern(0.0, acc, &self.dashes, self.phase, 100_000);
        if intervals.is_empty() {
            return Vec::new();
        }

        let mut out = Vec::with_capacity(intervals.len());
        // Monotonic edge cursor: intervals are sorted and non-decreasing in start/end.
        let mut edge = 0usize;
        let last_edge = n - 2;

        for iv in intervals {
            while edge < last_edge && cum[edge + 1] < iv.start {
                edge += 1;
            }
            let start_pt = interpolate_edge(&pts, &cum, edge, iv.start);
            let mut seg_pts = Vec::with_capacity(4);
            seg_pts.push(start_pt);

            let mut end_edge = edge;
            while end_edge < last_edge && cum[end_edge + 1] < iv.end {
                let next_v = pts[end_edge + 1];
                if seg_pts.last().copied() != Some(next_v) {
                    seg_pts.push(next_v);
                }
                end_edge += 1;
            }
            let end_pt = interpolate_edge(&pts, &cum, end_edge, iv.end);
            if seg_pts.last().copied() != Some(end_pt) || seg_pts.len() == 1 {
                seg_pts.push(end_pt);
            }
            edge = end_edge;
            out.push(RenderContour {
                points: seg_pts,
                closed: false,
            });
        }
        out
    }

    pub fn get_contours(&self, contours: &[RenderContour]) -> Vec<RenderContour> {
        let mut out = Vec::new();
        for c in contours {
            out.extend(self.apply(c));
        }
        out
    }
}

#[inline]
fn interpolate_edge(pts: &[Vec3], cum: &[f64], edge: usize, dist: f64) -> Vec3 {
    let d0 = cum[edge];
    let d1 = cum[edge + 1];
    let span = d1 - d0;
    if span <= 1e-12 {
        return pts[edge + 1];
    }
    let t = ((dist - d0) / span).clamp(0.0, 1.0);
    pts[edge] + (pts[edge + 1] - pts[edge]) * t
}
