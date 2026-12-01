use crate::RenderContour;
use netdxf_shadow::Vec3;

/// Clips sampled polylines and filled polygons to a viewport `[back, front]` depth interval
/// (`ViewportClipping.cs`).
pub struct ViewportClipping;

impl ViewportClipping {
    pub fn clip_lines(source: &[RenderContour], back: f64, front: f64) -> Vec<RenderContour> {
        if back == f64::NEG_INFINITY && front == f64::INFINITY {
            return source.to_vec();
        }
        let mut output = Vec::new();
        for contour in source {
            if contour.points.iter().all(|p| p.z >= back && p.z <= front) {
                output.push(contour.clone());
                continue;
            }
            let mut run: Vec<Vec3> = Vec::new();
            let count = contour.points.len();
            if count < 2 {
                continue;
            }
            let seg_count = if contour.closed { count } else { count - 1 };
            for i in 0..seg_count {
                let a = contour.points[i];
                let b = contour.points[(i + 1) % count];
                let mut low = 0.0f64;
                let mut high = 1.0f64;
                let dz = b.z - a.z;
                if dz == 0.0 {
                    if a.z < back || a.z > front {
                        flush_run(&mut run, &mut output);
                        continue;
                    }
                } else {
                    let t0 = (back - a.z) / dz;
                    let t1 = (front - a.z) / dz;
                    low = 0.0f64.max(t0.min(t1));
                    high = 1.0f64.min(t0.max(t1));
                    if low > high {
                        flush_run(&mut run, &mut output);
                        continue;
                    }
                }
                let start = a * (1.0 - low) + b * low;
                let end = a * (1.0 - high) + b * high;
                if run.last().copied().is_some_and(|last| last != start) {
                    flush_run(&mut run, &mut output);
                }
                if run.is_empty() {
                    run.push(start);
                }
                run.push(end);
                if high < 1.0 {
                    flush_run(&mut run, &mut output);
                }
            }
            flush_run(&mut run, &mut output);
        }
        output
    }

    pub fn clip_polygons(contours: &[RenderContour], back: f64, front: f64) -> Vec<RenderContour> {
        let mut output = Vec::new();
        for contour in contours {
            let pts = Self::clip_polygon(&contour.points, back, front);
            if pts.len() >= 3 {
                output.push(RenderContour {
                    points: pts,
                    closed: true,
                });
            }
        }
        output
    }

    pub fn clip_polygon(polygon: &[Vec3], back: f64, front: f64) -> Vec<Vec3> {
        if polygon.is_empty() {
            return Vec::new();
        }
        let mut pts = polygon.to_vec();
        if back.is_finite() {
            pts = clip_plane(&pts, back, true);
        }
        if front.is_finite() {
            pts = clip_plane(&pts, front, false);
        }
        pts
    }
}

fn flush_run(run: &mut Vec<Vec3>, output: &mut Vec<RenderContour>) {
    if run.len() > 1 {
        output.push(RenderContour {
            points: std::mem::take(run),
            closed: false,
        });
    } else {
        run.clear();
    }
}

fn clip_plane(input: &[Vec3], plane: f64, minimum: bool) -> Vec<Vec3> {
    if input.is_empty()
        || input
            .iter()
            .all(|p| if minimum { p.z >= plane } else { p.z <= plane })
    {
        return input.to_vec();
    }
    let mut output = Vec::with_capacity(input.len() + 2);
    let mut previous = *input.last().unwrap();
    let mut was_inside = if minimum {
        previous.z >= plane
    } else {
        previous.z <= plane
    };
    for &point in input {
        let inside = if minimum {
            point.z >= plane
        } else {
            point.z <= plane
        };
        if inside != was_inside {
            let dz = point.z - previous.z;
            let t = if dz.abs() > 1e-15 {
                (plane - previous.z) / dz
            } else {
                0.0
            };
            let mut inter = previous * (1.0 - t) + point * t;
            inter.z = plane;
            output.push(inter);
        }
        if inside {
            output.push(point);
        }
        previous = point;
        was_inside = inside;
    }
    output
}
