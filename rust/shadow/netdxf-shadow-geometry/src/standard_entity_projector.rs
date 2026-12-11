#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowReader, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

/// Standard entity projector handling core DXF shadow entities (Line, Circle, Arc, Ellipse,
/// Polyline2D/3D, Spline, Hatch, Solid, Trace, Face3D, Text, MText, Attribute, Leader,
/// PolyfaceMesh, Mesh, Point, Ray, XLine, Image).
#[derive(Debug, Default)]
pub struct StandardEntityProjector;

impl StandardEntityProjector {
    pub fn bulge(start: Vec3, end: Vec3, bulge_factor: f64) -> Curve3 {
        if bulge_factor.abs() < 1e-9 {
            return Curve3::Line(crate::curves::LineCurve { a: start, b: end });
        }
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let chord = (dx * dx + dy * dy).sqrt();
        if chord <= 1e-12 {
            return Curve3::Line(crate::curves::LineCurve { a: start, b: end });
        }
        let theta = 4.0 * bulge_factor.atan();
        let half = theta * 0.5;
        let radius = (chord * 0.5) / half.sin().abs();
        let mid_x = 0.5 * (start.x + end.x);
        let mid_y = 0.5 * (start.y + end.y);
        let dir_x = dx / chord;
        let dir_y = dy / chord;
        let perp_x = -dir_y;
        let perp_y = dir_x;
        let sag_offset = radius * half.cos() * bulge_factor.signum();
        let center = Vec3::new(
            mid_x + perp_x * sag_offset,
            mid_y + perp_y * sag_offset,
            0.5 * (start.z + end.z),
        );
        let start_angle = (start.y - center.y).atan2(start.x - center.x);
        Curve3::Ellipse(crate::curves::EllipseCurve {
            center,
            u: Vec3::new(radius, 0.0, 0.0),
            v: Vec3::new(0.0, radius, 0.0),
            start_angle,
            sweep: theta,
        })
    }

    fn entity_ocs_basis(reader: &ShadowReader<'_>) -> Affine3 {
        let raw_n = reader.field("Normal").vector(Vec3::UNIT_Z);
        let n = if raw_n.length() > 1e-12 {
            raw_n.normalized()
        } else {
            Vec3::UNIT_Z
        };
        Affine3::object_coordinates(n)
    }

    fn convex_hull_ocs_2d(points: &[Vec3]) -> Vec<Vec3> {
        let mut pts: Vec<Vec3> = Vec::with_capacity(points.len());
        for &p in points {
            if !pts
                .iter()
                .any(|&q| (q.x - p.x).abs() <= 1e-9 && (q.y - p.y).abs() <= 1e-9)
            {
                pts.push(p);
            }
        }
        if pts.len() < 3 {
            return pts;
        }
        pts.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
        let cross = |o: Vec3, a: Vec3, b: Vec3| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
        let mut hull: Vec<Vec3> = Vec::with_capacity(pts.len() * 2);
        for &p in &pts {
            while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        let lower = hull.len();
        for &p in pts.iter().rev().skip(1) {
            while hull.len() > lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
        hull.reverse(); // Clockwise winding to match analytic ribbon strips
        hull
    }

    fn build_polyline_width_regions(
        curves: &[Curve3],
        widths: &[(f64, f64)],
        basis: Affine3,
        closed: bool,
    ) -> Vec<CadRegion> {
        let mut regions = Vec::new();
        let opts = SamplingOptions {
            tolerance: 0.05,
            ..Default::default()
        };
        // Track each segment's OCS start/end left-right edge endpoints for convex-hull bevel corner joins
        type SegCap = ((Vec3, Vec3), (Vec3, Vec3));
        let mut seg_caps_ocs: Vec<Option<SegCap>> = vec![None; curves.len()];
        for (idx, curve) in curves.iter().enumerate() {
            let (sw, ew) = widths.get(idx).copied().unwrap_or((0.0, 0.0));
            if sw <= 1e-9 && ew <= 1e-9 {
                continue;
            }
            let pts = CurveSampler::sample(curve, &opts);
            if pts.len() < 2 {
                continue;
            }
            let total_len: f64 = pts.windows(2).map(|w| Vec3::distance(w[0], w[1])).sum();
            if total_len <= 1e-12 {
                continue;
            }
            let mut left_ocs = Vec::with_capacity(pts.len());
            let mut right_ocs = Vec::with_capacity(pts.len());
            let mut accum = 0.0;
            for i in 0..pts.len() {
                if i > 0 {
                    accum += Vec3::distance(pts[i - 1], pts[i]);
                }
                let t = (accum / total_len).clamp(0.0, 1.0);
                let hw = 0.5 * (sw + (ew - sw) * t);
                let tan = if i == 0 {
                    pts[1] - pts[0]
                } else if i + 1 == pts.len() {
                    pts[i] - pts[i - 1]
                } else {
                    pts[i + 1] - pts[i - 1]
                };
                let tlen = (tan.x * tan.x + tan.y * tan.y).sqrt();
                let (nx, ny) = if tlen > 1e-12 {
                    (-tan.y / tlen, tan.x / tlen)
                } else {
                    (0.0, 1.0)
                };
                let p = pts[i];
                left_ocs.push(Vec3::new(p.x + nx * hw, p.y + ny * hw, p.z));
                right_ocs.push(Vec3::new(p.x - nx * hw, p.y - ny * hw, p.z));
            }
            if let (Some(&l0), Some(&r0), Some(&l1), Some(&r1)) = (
                left_ocs.first(),
                right_ocs.first(),
                left_ocs.last(),
                right_ocs.last(),
            ) {
                seg_caps_ocs[idx] = Some(((l0, r0), (l1, r1)));
            }
            let mut ring: Vec<Vec3> = left_ocs.into_iter().map(|p| basis.point(p)).collect();
            for p in right_ocs.into_iter().rev() {
                ring.push(basis.point(p));
            }
            if ring.len() >= 3 {
                let mut r_curves = Vec::with_capacity(ring.len());
                for i in 0..ring.len() {
                    r_curves.push(Curve3::Line(LineCurve {
                        a: ring[i],
                        b: ring[(i + 1) % ring.len()],
                    }));
                }
                regions.push(CadRegion {
                    contours: vec![CadContour {
                        curves: r_curves,
                        closed: true,
                        restart_linetype_at_curves: false,
                    }],
                    fill_rule: CadFillRule::NonZero,
                    argb: None,
                    gradient: None,
                });
            }
        }
        // Emit convex-hull bevel corner joins between adjacent wide segments (and closed seam)
        let join_count = if closed {
            curves.len()
        } else {
            curves.len().saturating_sub(1)
        };
        for i in 0..join_count {
            let next = (i + 1) % curves.len();
            if let (Some((_, (el, er))), Some(((sl, sr), _))) = (seg_caps_ocs[i], seg_caps_ocs[next]) {
                if Vec3::distance(el, sl) > 1e-6 || Vec3::distance(er, sr) > 1e-6 {
                    let hull = Self::convex_hull_ocs_2d(&[el, er, sl, sr]);
                    if hull.len() >= 3 {
                        let world_hull: Vec<Vec3> =
                            hull.into_iter().map(|p| basis.point(p)).collect();
                        let mut j_curves = Vec::with_capacity(world_hull.len());
                        for k in 0..world_hull.len() {
                            j_curves.push(Curve3::Line(LineCurve {
                                a: world_hull[k],
                                b: world_hull[(k + 1) % world_hull.len()],
                            }));
                        }
                        regions.push(CadRegion {
                            contours: vec![CadContour {
                                curves: j_curves,
                                closed: true,
                                restart_linetype_at_curves: false,
                            }],
                            fill_rule: CadFillRule::NonZero,
                            argb: None,
                            gradient: None,
                        });
                    }
                }
            }
        }
        regions
    }

    fn project_hatch_boundary(
        bp: &ShadowReader<'_>,
        elevation: f64,
    ) -> CadContour {
        let mut curves = Vec::new();
        for edge in bp.field("Edges").items() {
            let kind_field = edge.field("Kind");
            let kind = kind_field.text();
            match kind {
                "Line" => {
                    let s = edge.field("Start").vector(Vec3::ZERO);
                    let e = edge.field("End").vector(Vec3::ZERO);
                    curves.push(Curve3::Line(LineCurve {
                        a: Vec3::new(s.x, s.y, elevation),
                        b: Vec3::new(e.x, e.y, elevation),
                    }));
                }
                "Arc" => {
                    let c = edge.field("Center").vector(Vec3::ZERO);
                    let r = edge.field("Radius").number(0.0);
                    if r <= 1e-12 {
                        continue;
                    }
                    let ccw = edge.field("IsCounterClockwise").boolean(true);
                    let s_deg = edge.field("StartAngle").number(0.0);
                    let e_deg = edge.field("EndAngle").number(360.0);
                    let (start_angle, sweep) = if ccw {
                        let mut sw = (e_deg - s_deg).rem_euclid(360.0);
                        if sw <= 1e-6 {
                            sw = 360.0;
                        }
                        (s_deg.to_radians(), sw.to_radians())
                    } else {
                        let start_ccw = (360.0 - s_deg).rem_euclid(360.0);
                        let end_ccw = (360.0 - e_deg).rem_euclid(360.0);
                        let mut sw = (start_ccw - end_ccw).rem_euclid(360.0);
                        if sw <= 1e-6 {
                            sw = 360.0;
                        }
                        (start_ccw.to_radians(), -sw.to_radians())
                    };
                    curves.push(Curve3::Ellipse(EllipseCurve {
                        center: Vec3::new(c.x, c.y, elevation),
                        u: Vec3::xy(r, 0.0),
                        v: Vec3::xy(0.0, r),
                        start_angle,
                        sweep,
                    }));
                }
                "Ellipse" => {
                    let c = edge.field("Center").vector(Vec3::ZERO);
                    let maj = edge.field("EndMajorAxis").vector(Vec3::UNIT_X);
                    let ratio = edge.field("MinorRatio").number(1.0).abs().max(1e-9);
                    let ccw = edge.field("IsCounterClockwise").boolean(true);
                    let s_deg = edge.field("StartAngle").number(0.0);
                    let e_deg = edge.field("EndAngle").number(360.0);
                    let u = Vec3::xy(maj.x, maj.y);
                    let v = Vec3::xy(-maj.y * ratio, maj.x * ratio);
                    let to_param = |deg: f64| -> f64 {
                        let a = deg.to_radians();
                        let (sa, ca) = a.sin_cos();
                        sa.atan2(ratio * ca).rem_euclid(TAU)
                    };
                    let (start_angle, sweep) = if ccw {
                        let full = (e_deg - s_deg).abs() >= 360.0 - 1e-6;
                        if full {
                            (0.0, TAU)
                        } else {
                            let s_rad = to_param(s_deg);
                            let e_rad = to_param(e_deg);
                            let mut sw = (e_rad - s_rad).rem_euclid(TAU);
                            if sw <= 1e-6 {
                                sw = TAU;
                            }
                            (s_rad, sw)
                        }
                    } else {
                        let full = (e_deg - s_deg).abs() >= 360.0 - 1e-6;
                        if full {
                            (0.0, -TAU)
                        } else {
                            let s_rad = to_param((360.0 - s_deg).rem_euclid(360.0));
                            let e_rad = to_param((360.0 - e_deg).rem_euclid(360.0));
                            let mut sw = (s_rad - e_rad).rem_euclid(TAU);
                            if sw <= 1e-6 {
                                sw = TAU;
                            }
                            (s_rad, -sw)
                        }
                    };
                    curves.push(Curve3::Ellipse(EllipseCurve {
                        center: Vec3::new(c.x, c.y, elevation),
                        u,
                        v,
                        start_angle,
                        sweep,
                    }));
                }
                "Spline" => {
                    let degree = edge.field("Degree").number(3.0).max(1.0) as usize;
                    let cps: Vec<Vec3> = edge
                        .field("ControlPoints")
                        .items()
                        .iter()
                        .map(|r| {
                            let p = r.vector(Vec3::ZERO);
                            Vec3::new(p.x, p.y, elevation)
                        })
                        .collect();
                    let weights: Vec<f64> = edge
                        .field("Weights")
                        .items()
                        .iter()
                        .map(|r| r.number(1.0))
                        .collect();
                    let knots: Vec<f64> = edge
                        .field("Knots")
                        .items()
                        .iter()
                        .map(|r| r.number(0.0))
                        .collect();
                    if cps.len() >= 2 {
                        curves.push(Curve3::Nurbs(NurbsCurve {
                            degree: degree.min(cps.len() - 1),
                            control_points: cps,
                            knots,
                            weights,
                        }));
                    }
                }
                "Polyline" => {
                    let verts = edge.field("Vertexes").items();
                    let closed = edge.field("IsClosed").boolean(true);
                    if verts.len() >= 2 {
                        let segs = if closed { verts.len() } else { verts.len() - 1 };
                        for i in 0..segs {
                            let a_r = &verts[i];
                            let b_r = &verts[(i + 1) % verts.len()];
                            let p0 = a_r.field("Position").vector(Vec3::ZERO);
                            let p1 = b_r.field("Position").vector(Vec3::ZERO);
                            let bulge = a_r.field("Bulge").number(0.0);
                            curves.push(Self::bulge(
                                Vec3::new(p0.x, p0.y, elevation),
                                Vec3::new(p1.x, p1.y, elevation),
                                bulge,
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        CadContour {
            curves,
            closed: true,
            restart_linetype_at_curves: false,
        }
    }
}

impl IEntityProjector for StandardEntityProjector {
    fn project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        let reader = snapshot.read(entity_id.clone());
        let entity_type = reader.type_name();
        match entity_type {
            "Line" => {
                let start = reader.field("StartPoint").vector(Vec3::ZERO);
                let end = reader.field("EndPoint").vector(Vec3::ZERO);
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: start, b: end })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Circle" => {
                let center = reader.field("Center").vector(Vec3::ZERO);
                let radius = reader.field("Radius").number(0.0);
                if radius <= 0.0 {
                    return None;
                }
                let basis = Self::entity_ocs_basis(&reader);
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center,
                            u: basis.x * radius,
                            v: basis.y * radius,
                            start_angle: 0.0,
                            sweep: TAU,
                        })],
                        closed: true,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Arc" => {
                let center = reader.field("Center").vector(Vec3::ZERO);
                let radius = reader.field("Radius").number(0.0);
                if radius <= 0.0 {
                    return None;
                }
                let basis = Self::entity_ocs_basis(&reader);
                let start_deg = reader.field("StartAngle").number(0.0);
                let end_deg = reader.field("EndAngle").number(360.0);
                let mut sweep_deg = (end_deg - start_deg).rem_euclid(360.0);
                if sweep_deg <= 1e-9 {
                    sweep_deg = 360.0;
                }
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center,
                            u: basis.x * radius,
                            v: basis.y * radius,
                            start_angle: start_deg.to_radians(),
                            sweep: sweep_deg.to_radians(),
                        })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Ellipse" => {
                let center = reader.field("Center").vector(Vec3::ZERO);
                let major = reader.field("MajorAxis").number(0.0) * 0.5;
                let minor = reader.field("MinorAxis").number(0.0) * 0.5;
                if major <= 0.0 || minor <= 0.0 {
                    return None;
                }
                let basis = Self::entity_ocs_basis(&reader);
                let rot = reader.field("Rotation").number(0.0).to_radians();
                let (s, c) = rot.sin_cos();
                let start_deg = reader.field("StartAngle").number(0.0);
                let end_deg = reader.field("EndAngle").number(360.0);
                let mut sweep_deg = (end_deg - start_deg).rem_euclid(360.0);
                if sweep_deg <= 1e-6 {
                    sweep_deg = 360.0;
                }
                let is_full = reader
                    .field("IsFullEllipse")
                    .boolean((sweep_deg - 360.0).abs() < 1e-5);
                let (start_param, sweep_param) = if is_full {
                    (0.0, TAU)
                } else {
                    let s_rad = start_deg.to_radians();
                    let e_rad = end_deg.to_radians();
                    let sp = (major * s_rad.sin()).atan2(minor * s_rad.cos()).rem_euclid(TAU);
                    let mut ep = (major * e_rad.sin()).atan2(minor * e_rad.cos()).rem_euclid(TAU);
                    if ep <= sp + 1e-9 {
                        ep += TAU;
                    }
                    (sp, ep - sp)
                };
                let u_local = basis.x * (major * c) + basis.y * (major * s);
                let v_local = basis.x * (-minor * s) + basis.y * (minor * c);
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center,
                            u: u_local,
                            v: v_local,
                            start_angle: start_param,
                            sweep: sweep_param,
                        })],
                        closed: is_full,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Polyline2D" => {
                let items = reader.field("Vertexes").items();
                let closed = reader.field("IsClosed").boolean(false);
                let elev = reader.field("Elevation").number(0.0);
                if items.len() < 2 {
                    return None;
                }
                let basis = Self::entity_ocs_basis(&reader);
                let mut ocs_curves = Vec::new();
                let mut widths = Vec::new();
                let mut has_width = false;
                let seg_count = if closed { items.len() } else { items.len() - 1 };
                for i in 0..seg_count {
                    let a_r = &items[i];
                    let b_r = &items[(i + 1) % items.len()];
                    let p0 = a_r.field("Position").vector(Vec3::ZERO);
                    let p1 = b_r.field("Position").vector(Vec3::ZERO);
                    let a = Vec3::new(p0.x, p0.y, elev);
                    let b = Vec3::new(p1.x, p1.y, elev);
                    let bulge = a_r.field("Bulge").number(0.0);
                    let sw = a_r.field("StartWidth").number(0.0).max(0.0);
                    let ew = a_r.field("EndWidth").number(0.0).max(0.0);
                    if sw > 1e-6 || ew > 1e-6 {
                        has_width = true;
                    }
                    widths.push((sw, ew));
                    ocs_curves.push(Self::bulge(a, b, bulge));
                }

                let regions = if has_width {
                    Self::build_polyline_width_regions(&ocs_curves, &widths, basis, closed)
                } else {
                    Vec::new()
                };
                let world_curves: Vec<Curve3> = ocs_curves
                    .into_iter()
                    .map(|c| c.transform(basis))
                    .collect();
                let lt_gen = if reader.field("LinetypeGeneration").exists() {
                    reader.field("LinetypeGeneration").boolean(false)
                } else {
                    snapshot.document().field("PlineGen").boolean(false)
                };
                let restart_lt = !lt_gen;
                Some(CadGeometry {
                    contours: if regions.is_empty() {
                        vec![CadContour {
                            curves: world_curves,
                            closed,
                            restart_linetype_at_curves: restart_lt,
                        }]
                    } else {
                        // Keep narrow/zero-width segments stroked while wide segments render as regions
                        let mut narrow = Vec::new();
                        for (idx, c) in world_curves.into_iter().enumerate() {
                            let (sw, ew) = widths.get(idx).copied().unwrap_or((0.0, 0.0));
                            if sw <= 1e-6 && ew <= 1e-6 {
                                narrow.push(CadContour {
                                    curves: vec![c],
                                    closed: false,
                                    restart_linetype_at_curves: restart_lt,
                                });
                            }
                        }
                        narrow
                    },
                    regions,
                    ..Default::default()
                })
            }
            "Polyline3D" => {
                let items = reader.field("Vertexes").items();
                let closed = reader.field("IsClosed").boolean(false);
                if items.len() < 2 {
                    return None;
                }
                let mut curves = Vec::new();
                let seg_count = if closed { items.len() } else { items.len() - 1 };
                for i in 0..seg_count {
                    let a = items[i].vector(Vec3::ZERO);
                    let b = items[(i + 1) % items.len()].vector(Vec3::ZERO);
                    curves.push(Curve3::Line(LineCurve { a, b }));
                }
                Some(CadGeometry {
                    contours: vec![CadContour { curves, closed, restart_linetype_at_curves: false }],
                    ..Default::default()
                })
            }
            "Solid" | "Trace" => {
                // DXF SOLID/TRACE vertices are in OCS and use Z-order: 1st -> 2nd -> 4th -> 3rd -> 1st.
                let basis = Self::entity_ocs_basis(&reader);
                let v0 = basis.point(reader.field("FirstVertex").vector(Vec3::ZERO));
                let v1 = basis.point(reader.field("SecondVertex").vector(Vec3::ZERO));
                let v2 = basis.point(reader.field("ThirdVertex").vector(Vec3::ZERO));
                let v3 = basis.point(reader.field("FourthVertex").vector(Vec3::ZERO));
                let curves = vec![
                    Curve3::Line(LineCurve { a: v0, b: v1 }),
                    Curve3::Line(LineCurve { a: v1, b: v3 }),
                    Curve3::Line(LineCurve { a: v3, b: v2 }),
                    Curve3::Line(LineCurve { a: v2, b: v0 }),
                ];
                let contour = CadContour {
                    curves,
                    closed: true,
                    restart_linetype_at_curves: false,
                };
                Some(CadGeometry {
                    regions: vec![CadRegion {
                        contours: vec![contour],
                        fill_rule: CadFillRule::EvenOdd,
                        argb: None,
                        gradient: None,
                    }],
                    filled: true,
                    ..Default::default()
                })
            }
            "Face3D" => {
                let v0 = reader.field("FirstVertex").vector(Vec3::ZERO);
                let v1 = reader.field("SecondVertex").vector(Vec3::ZERO);
                let v2 = reader.field("ThirdVertex").vector(Vec3::ZERO);
                let v3 = reader.field("FourthVertex").vector(Vec3::ZERO);
                let edge_flags = reader.field("EdgeFlags").number(0.0) as i16;
                let edges = [
                    (v0, v1, (edge_flags & 1) == 0),
                    (v1, v2, (edge_flags & 2) == 0),
                    (v2, v3, (edge_flags & 4) == 0),
                    (v3, v0, (edge_flags & 8) == 0),
                ];
                let mut contours = Vec::new();
                for (a, b, vis) in edges {
                    if vis && Vec3::distance(a, b) > 1e-12 {
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve { a, b })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                }
                if contours.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    ..Default::default()
                })
            }
            "Spline" | "Helix" => {
                let mut cps: Vec<Vec3> = reader
                    .field("ControlPoints")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                let mut weights: Vec<f64> = reader
                    .field("Weights")
                    .items()
                    .iter()
                    .map(|r| r.number(1.0))
                    .collect();
                let knots: Vec<f64> = reader
                    .field("Knots")
                    .items()
                    .iter()
                    .map(|r| r.number(0.0))
                    .collect();
                let degree = reader.field("Degree").number(3.0).max(1.0) as usize;
                let closed = reader.field("IsClosed").boolean(false);
                let periodic = reader.field("IsClosedPeriodic").boolean(false);

                if cps.len() >= 2 {
                    let deg = degree.min(cps.len() - 1);
                    if periodic && knots.len() >= cps.len() + deg + 1 + deg {
                        for k in 0..deg {
                            cps.push(cps[k]);
                            if let Some(&w) = weights.get(k) {
                                weights.push(w);
                            }
                        }
                    }
                    let nurbs = Curve3::Nurbs(NurbsCurve {
                        degree: deg,
                        control_points: cps,
                        knots,
                        weights,
                    });
                    return Some(CadGeometry {
                        contours: vec![CadContour {
                            curves: vec![nurbs],
                            closed: closed || periodic,
                            restart_linetype_at_curves: false,
                        }],
                        ..Default::default()
                    });
                }
                if entity_type == "Helix" {
                    let base_pt = reader.field("AxisBasePoint").vector(Vec3::ZERO);
                    let start_pt = reader.field("StartPoint").vector(Vec3::UNIT_X);
                    let axis_v = reader.field("AxisVector").vector(Vec3::UNIT_Z);
                    let axis = if axis_v.length() > 1e-12 {
                        axis_v.normalized()
                    } else {
                        Vec3::UNIT_Z
                    };
                    let turns = reader.field("Turns").number(1.0).abs().max(0.05);
                    let turn_h = reader.field("TurnHeight").number(0.0);
                    let total_h = reader.field("Height").number(turns * turn_h);
                    let handed = if reader.field("Handedness").text().eq_ignore_ascii_case("Clockwise") {
                        -1.0
                    } else {
                        1.0
                    };
                    let radial0 = start_pt - base_pt;
                    let r0_vec = radial0 - axis * Vec3::dot(radial0, axis);
                    let base_r = r0_vec.length().max(reader.field("BaseRadius").number(1.0).abs());
                    let top_r = reader.field("TopRadius").number(base_r).abs();
                    let u_dir = if r0_vec.length() > 1e-12 {
                        r0_vec.normalized()
                    } else {
                        Affine3::object_coordinates(axis).x
                    };
                    let v_dir = Vec3::cross(axis, u_dir).normalized();
                    let steps = ((turns * 36.0).ceil() as usize).clamp(16, 2048);
                    let mut pts = Vec::with_capacity(steps + 1);
                    for i in 0..=steps {
                        let t = i as f64 / steps as f64;
                        let ang = handed * t * turns * TAU;
                        let r = base_r + (top_r - base_r) * t;
                        let (sa, ca) = ang.sin_cos();
                        pts.push(base_pt + (u_dir * ca + v_dir * sa) * r + axis * (total_h * t));
                    }
                    let curves: Vec<Curve3> = pts
                        .windows(2)
                        .map(|w| Curve3::Line(LineCurve { a: w[0], b: w[1] }))
                        .collect();
                    return Some(CadGeometry {
                        contours: vec![CadContour {
                            curves,
                            closed: false,
                            restart_linetype_at_curves: false,
                        }],
                        ..Default::default()
                    });
                }
                let fits: Vec<Vec3> = reader
                    .field("FitPoints")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                if fits.len() < 2 {
                    return None;
                }
                if let Some(nurbs) = interpolate_cubic_spline(&fits, closed) {
                    return Some(CadGeometry {
                        contours: vec![CadContour {
                            curves: vec![Curve3::Nurbs(nurbs)],
                            closed,
                            restart_linetype_at_curves: false,
                        }],
                        ..Default::default()
                    });
                }
                let mut curves = Vec::new();
                for w in fits.windows(2) {
                    curves.push(Curve3::Line(LineCurve { a: w[0], b: w[1] }));
                }
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Hatch" => {
                let elevation = reader.field("Elevation").number(0.0);
                let basis = Self::entity_ocs_basis(&reader);
                let is_solid = reader.field("IsSolid").boolean(true);
                let bpaths = reader.field("BoundaryPaths").items();
                if bpaths.is_empty() {
                    return None;
                }
                let mut ocs_contours = Vec::with_capacity(bpaths.len());
                for bp in &bpaths {
                    let c = Self::project_hatch_boundary(bp, elevation);
                    if !c.curves.is_empty() {
                        ocs_contours.push(c);
                    }
                }
                if ocs_contours.is_empty() {
                    return None;
                }

                if is_solid {
                    // Apply HatchStyle island filtering (Normal / Outer / Ignore)
                    let style_field = reader.field("Style");
                    let selected_indices =
                        Self::select_hatch_island_loops(&ocs_contours, style_field.text());
                    let world_contours: Vec<CadContour> = selected_indices
                        .into_iter()
                        .map(|idx| CadContour {
                            curves: ocs_contours[idx]
                                .curves
                                .iter()
                                .map(|cv| cv.transform(basis))
                                .collect(),
                            closed: true,
                            restart_linetype_at_curves: false,
                        })
                        .collect();
                    let gradient = if reader.field("Gradient").exists() {
                        let gr = reader.field("Gradient");
                        let c1 = gr.field("Color1").number(0xFF00_00FFu32 as f64) as u32;
                        let c2 = gr.field("Color2").number(0xFFFF_FF00u32 as f64) as u32;
                        let gtype = gr.field("Type").text().to_string();
                        let angle = gr.field("Angle").number(0.0).to_radians();
                        let centered = gr.field("Centered").boolean(true);
                        let raw_shift = if gr.field("Shift").exists() {
                            gr.field("Shift").number(if centered { 0.0 } else { 1.0 })
                        } else if centered {
                            0.0
                        } else {
                            1.0
                        };
                        // Normalize gradient unit square to rotated OCS boundary bounding box
                        let sample_opts = SamplingOptions {
                            tolerance: 0.25,
                            ..Default::default()
                        };
                        let rot_inv = Affine3::rotate_z(-angle);
                        let mut g_bounds = Bounds2::EMPTY;
                        for c in &ocs_contours {
                            for cv in &c.curves {
                                for p in CurveSampler::sample(cv, &sample_opts) {
                                    g_bounds = g_bounds.include(rot_inv.point(p));
                                }
                            }
                        }
                        let g_frame = if !g_bounds.is_empty()
                            && g_bounds.width() > 1e-9
                            && g_bounds.height() > 1e-9
                        {
                            basis
                                * Affine3::rotate_z(angle)
                                * Affine3::move_by(Vec3::new(g_bounds.min_x, g_bounds.min_y, elevation))
                                * Affine3::scale(Vec3::new(g_bounds.width(), g_bounds.height(), 1.0))
                        } else {
                            basis * Affine3::rotate_z(angle)
                        };
                        Some(CadGradient {
                            kind: if gtype.is_empty() {
                                "Linear".to_string()
                            } else {
                                gtype
                            },
                            color1: c1,
                            color2: c2,
                            frame: g_frame,
                            shift: raw_shift.clamp(0.0, 1.0),
                        })
                    } else {
                        None
                    };
                    return Some(CadGeometry {
                        regions: vec![CadRegion {
                            contours: world_contours,
                            fill_rule: CadFillRule::EvenOdd,
                            argb: None,
                            gradient,
                        }],
                        filled: true,
                        ..Default::default()
                    });
                }

                // Pattern fill: sample selected boundary loops in OCS and clip pattern lines
                let style_field = reader.field("Style");
                let selected_indices =
                    Self::select_hatch_island_loops(&ocs_contours, style_field.text());
                let sample_opts = SamplingOptions {
                    tolerance: 0.05,
                    ..Default::default()
                };
                let mut sampled_loops: Vec<Vec<Vec3>> = Vec::with_capacity(selected_indices.len());
                let mut ocs_bounds = Bounds2::EMPTY;
                for &idx in &selected_indices {
                    let c = &ocs_contours[idx];
                    let mut pts = Vec::new();
                    for cv in &c.curves {
                        let spts = CurveSampler::sample(cv, &sample_opts);
                        for (i, p) in spts.into_iter().enumerate() {
                            if i == 0 && !pts.is_empty() {
                                continue;
                            }
                            ocs_bounds = ocs_bounds.include(p);
                            pts.push(p);
                        }
                    }
                    if pts.len() >= 3 {
                        sampled_loops.push(pts);
                    }
                }

                // Transform PAT-local pattern line definitions into OCS using PatternOrigin,
                // PatternAngle, PatternScale, and IsDouble (matching C# StandardEntityProjector.Appearance.cs:138-152).
                let pat_scale = reader.field("PatternScale").number(1.0).abs().max(1e-6);
                let pat_angle = reader.field("PatternAngle").number(0.0);
                let pat_origin = reader.field("PatternOrigin").vector(Vec3::ZERO);
                let pat_is_double = reader.field("IsDouble").boolean(false);
                let pat_is_user_defined = reader
                    .field("PatternType")
                    .text()
                    .eq_ignore_ascii_case("UserDefined");
                let (sin_pa, cos_pa) = pat_angle.to_radians().sin_cos();

                let mut pattern_lines: Vec<CadPatternLine> = Vec::new();
                for pl in reader.field("PatternLines").items() {
                    let local_angle = pl.field("Angle").number(0.0);
                    let local_origin = pl.field("Origin").vector(Vec3::ZERO);
                    let local_delta = pl.field("Delta").vector(Vec3::xy(0.0, 1.0));
                    let dashes: Vec<f64> = pl
                        .field("Dashes")
                        .items()
                        .iter()
                        .map(|d| d.number(0.0) * pat_scale)
                        .collect();
                    let world_origin = Vec3::xy(
                        pat_origin.x + (cos_pa * local_origin.x - sin_pa * local_origin.y) * pat_scale,
                        pat_origin.y + (sin_pa * local_origin.x + cos_pa * local_origin.y) * pat_scale,
                    );
                    let line_def = CadPatternLine {
                        origin: world_origin,
                        angle: pat_angle + local_angle,
                        delta: Vec3::xy(local_delta.x * pat_scale, local_delta.y * pat_scale),
                        dashes,
                    };
                    pattern_lines.push(line_def.clone());
                    if pat_is_double && pat_is_user_defined {
                        let mut dbl = line_def;
                        dbl.angle += 90.0;
                        pattern_lines.push(dbl);
                    }
                }

                // Synthesize fallback line definition for USER-defined / ANSI31 hatches with no inline defs
                if pattern_lines.is_empty() {
                    let angle = reader.field("PatternAngle").number(45.0);
                    let spacing =
                        (3.175 * pat_scale).max(ocs_bounds.width().max(ocs_bounds.height()) * 0.015);
                    pattern_lines.push(CadPatternLine {
                        origin: pat_origin,
                        angle,
                        delta: Vec3::xy(0.0, spacing),
                        dashes: Vec::new(),
                    });
                    if pat_is_double {
                        pattern_lines.push(CadPatternLine {
                            origin: pat_origin,
                            angle: angle + 90.0,
                            delta: Vec3::xy(0.0, spacing),
                            dashes: Vec::new(),
                        });
                    }
                }

                let h_opts = HatchPatternOptions::default();
                let mut stroke_contours = Vec::new();
                for pl in &pattern_lines {
                    let segs = HatchPatternGenerator::generate_clipped(
                        &sampled_loops,
                        pl,
                        elevation,
                        &h_opts,
                    );
                    for (a, b) in segs {
                        stroke_contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: basis.point(a),
                                b: basis.point(b),
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                }
                if stroke_contours.is_empty() {
                    // Fallback to boundary outline if spacing exceeded bounds
                    let world_contours: Vec<CadContour> = ocs_contours
                        .into_iter()
                        .map(|c| CadContour {
                            curves: c.curves.into_iter().map(|cv| cv.transform(basis)).collect(),
                            closed: true,
                            restart_linetype_at_curves: false,
                        })
                        .collect();
                    return Some(CadGeometry {
                        contours: world_contours,
                        ..Default::default()
                    });
                }
                Some(CadGeometry {
                    contours: stroke_contours,
                    ..Default::default()
                })
            }
            "Leader" => {
                let basis = Self::entity_ocs_basis(&reader);
                let elev = reader.field("Elevation").number(0.0);
                let items = reader.field("Vertexes").items();
                if items.len() < 2 {
                    return None;
                }
                let mut pts: Vec<Vec3> = items
                    .iter()
                    .map(|r| {
                        let v = r.vector(Vec3::ZERO);
                        let z = if v.z.abs() > 1e-12 { v.z } else { elev };
                        basis.point(Vec3::new(v.x, v.y, z))
                    })
                    .collect();

                // Optional hookline extension at annotation end
                let has_hook = reader.field("HasHookline").boolean(false);
                let style_arrow = reader.field("Style").field("ArrowSize").number(
                    reader.field("ArrowSize").number(2.5),
                );
                let arrow_size = style_arrow.abs().max(0.0);
                if has_hook && arrow_size > 1e-6 && pts.len() >= 2 {
                    let last = *pts.last().unwrap();
                    let prev = pts[pts.len() - 2];
                    let hook_sign = if reader.field("HooklineDirection").number(0.0) != 0.0
                        || (last.x - prev.x) < 0.0
                    {
                        -1.0
                    } else {
                        1.0
                    };
                    let hook_end = last + basis.direction(Vec3::xy(hook_sign * arrow_size, 0.0));
                    if Vec3::distance(last, hook_end) > 1e-6 {
                        pts.push(hook_end);
                    }
                }

                // Spline vs straight leader path
                let path_type = reader.field("PathType").text().to_string();
                let curves = if path_type.eq_ignore_ascii_case("Spline") && pts.len() >= 3 {
                    let deg = 3usize.min(pts.len() - 1);
                    let n = pts.len();
                    let m = n + deg + 1;
                    let mut knots = Vec::with_capacity(m);
                    for i in 0..m {
                        if i <= deg {
                            knots.push(0.0);
                        } else if i >= n {
                            knots.push(1.0);
                        } else {
                            knots.push((i - deg) as f64 / (n - deg) as f64);
                        }
                    }
                    vec![Curve3::Nurbs(NurbsCurve {
                        degree: deg,
                        control_points: pts.clone(),
                        knots,
                        weights: vec![1.0; n],
                    })]
                } else {
                    pts.windows(2)
                        .map(|w| Curve3::Line(LineCurve { a: w[0], b: w[1] }))
                        .collect()
                };

                // Filled closed arrowhead triangle at leader tip when enabled
                let mut regions = Vec::new();
                let show_arrow = reader.field("ShowArrowhead").boolean(true);
                if show_arrow && arrow_size > 1e-6 && pts.len() >= 2 {
                    let tip = pts[0];
                    let seg = pts[1] - tip;
                    let seg_len = seg.length();
                    if seg_len >= arrow_size * 0.5 {
                        let dir = seg / seg_len;
                        let perp = Vec3::cross(basis.z, dir).normalized();
                        let hw = arrow_size * (1.0 / 6.0);
                        let p1 = tip + dir * arrow_size + perp * hw;
                        let p2 = tip + dir * arrow_size - perp * hw;
                        regions.push(CadRegion {
                            contours: vec![CadContour {
                                curves: vec![
                                    Curve3::Line(LineCurve { a: tip, b: p1 }),
                                    Curve3::Line(LineCurve { a: p1, b: p2 }),
                                    Curve3::Line(LineCurve { a: p2, b: tip }),
                                ],
                                closed: true,
                                restart_linetype_at_curves: false,
                            }],
                            fill_rule: CadFillRule::EvenOdd,
                            argb: None,
                            gradient: None,
                        });
                    }
                }

                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed: false,
                        restart_linetype_at_curves: false,
                    }],
                    regions,
                    ..Default::default()
                })
            }
            "PolygonMesh" => {
                let verts: Vec<Vec3> = reader
                    .field("Vertexes")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                let m = reader.field("M").number(0.0).round().max(0.0) as usize;
                let n = reader.field("N").number(0.0).round().max(0.0) as usize;
                if m < 2 || n < 2 || verts.len() < m * n {
                    return None;
                }
                let closed_m = reader.field("IsClosedInM").boolean(false);
                let closed_n = reader.field("IsClosedInN").boolean(false);
                let mut contours = Vec::new();
                for r in 0..m {
                    let mut curves = Vec::new();
                    let segs = if closed_n { n } else { n - 1 };
                    for c in 0..segs {
                        let a = verts[r * n + c];
                        let b = verts[r * n + (c + 1) % n];
                        curves.push(Curve3::Line(LineCurve { a, b }));
                    }
                    if !curves.is_empty() {
                        contours.push(CadContour {
                            curves,
                            closed: closed_n,
                            restart_linetype_at_curves: false,
                        });
                    }
                }
                for c in 0..n {
                    let mut curves = Vec::new();
                    let segs = if closed_m { m } else { m - 1 };
                    for r in 0..segs {
                        let a = verts[r * n + c];
                        let b = verts[((r + 1) % m) * n + c];
                        curves.push(Curve3::Line(LineCurve { a, b }));
                    }
                    if !curves.is_empty() {
                        contours.push(CadContour {
                            curves,
                            closed: closed_m,
                            restart_linetype_at_curves: false,
                        });
                    }
                }
                Some(CadGeometry {
                    contours,
                    ..Default::default()
                })
            }
            "PolyfaceMesh" | "Mesh" => {
                let verts: Vec<Vec3> = reader
                    .field("Vertexes")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                let faces = reader.field("Faces").items();
                if verts.is_empty() || faces.is_empty() {
                    return None;
                }
                let is_one_based = entity_type == "PolyfaceMesh";
                let mut contours = Vec::new();
                for face in &faces {
                    let idxs: Vec<i32> = face
                        .items()
                        .iter()
                        .map(|r| r.number(0.0) as i32)
                        .filter(|&i| !is_one_based || i != 0)
                        .collect();
                    if idxs.len() < 2 {
                        continue;
                    }
                    for i in 0..idxs.len() {
                        let raw_a = idxs[i];
                        if is_one_based && raw_a < 0 {
                            continue;
                        }
                        let raw_b = idxs[(i + 1) % idxs.len()];
                        let ia = if is_one_based {
                            (raw_a.unsigned_abs() as usize).saturating_sub(1)
                        } else {
                            raw_a.max(0) as usize
                        };
                        let ib = if is_one_based {
                            (raw_b.unsigned_abs() as usize).saturating_sub(1)
                        } else {
                            raw_b.max(0) as usize
                        };
                        if ia < verts.len() && ib < verts.len() {
                            contours.push(CadContour {
                                curves: vec![Curve3::Line(LineCurve {
                                    a: verts[ia],
                                    b: verts[ib],
                                })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                    }
                }
                if contours.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    ..Default::default()
                })
            }
            "Ray" | "XLine" => {
                let origin = reader.field("Origin").vector(Vec3::ZERO);
                let dir = reader.field("Direction").vector(Vec3::UNIT_X).normalized();
                // Scale ray span cleanly to drawing extents when available (avoids tiny or huge fixed span)
                let doc = snapshot.document();
                let ext_min = doc.field("ExtMin").vector(Vec3::ZERO);
                let ext_max = doc.field("ExtMax").vector(Vec3::ZERO);
                let diag = Vec3::distance(ext_min, ext_max);
                let span = if diag.is_finite() && diag > 1.0 && diag < 1e8 {
                    diag * 2.0
                } else {
                    1_000.0
                };
                let a = if entity_type == "XLine" {
                    origin - dir * span
                } else {
                    origin
                };
                let b = origin + dir * span;
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves: vec![Curve3::Line(LineCurve { a, b })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Point" => {
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let basis = Self::entity_ocs_basis(&reader);
                let doc = snapshot.document();
                let pdmode = doc.field("PdMode").number(0.0).round() as i32;
                let raw_pdsize = doc.field("PdSize").number(0.0);
                let base_shape = pdmode & 0x0F;
                let has_circle = (pdmode & 32) != 0;
                let has_square = (pdmode & 64) != 0;
                // Blank mode (1) with no decorators emits nothing
                if base_shape == 1 && !has_circle && !has_square {
                    return Some(CadGeometry {
                        points: vec![pos],
                        ..Default::default()
                    });
                }
                let size = if raw_pdsize > 1e-6 {
                    raw_pdsize
                } else if raw_pdsize < -1e-6 {
                    // Percentage of drawing extent
                    let ext_min = doc.field("ExtMin").vector(Vec3::ZERO);
                    let ext_max = doc.field("ExtMax").vector(Vec3::ZERO);
                    let diag = Vec3::distance(ext_min, ext_max);
                    let base = if diag.is_finite() && diag > 1.0 { diag } else { 100.0 };
                    (base * (-raw_pdsize) * 0.01).clamp(0.2, 500.0)
                } else {
                    2.5
                };
                let half = size * 0.5;
                let mut contours = Vec::new();
                let ux = basis.x;
                let uy = basis.y;
                match base_shape {
                    0 => {
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve { a: pos, b: pos })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    2 => {
                        // Plus (+)
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - ux * half,
                                b: pos + ux * half,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - uy * half,
                                b: pos + uy * half,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    3 => {
                        // Cross (X)
                        let d1 = (ux + uy) * (half * std::f64::consts::FRAC_1_SQRT_2);
                        let d2 = (ux - uy) * (half * std::f64::consts::FRAC_1_SQRT_2);
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - d1,
                                b: pos + d1,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - d2,
                                b: pos + d2,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    4 => {
                        // Vertical tick (|)
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos,
                                b: pos + uy * half,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    _ => {}
                }
                if has_circle {
                    contours.push(CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center: pos,
                            u: ux * (half * 0.65),
                            v: uy * (half * 0.65),
                            start_angle: 0.0,
                            sweep: TAU,
                        })],
                        closed: true,
                        restart_linetype_at_curves: false,
                    });
                }
                if has_square {
                    let s = half * 0.65;
                    let c0 = pos - ux * s - uy * s;
                    let c1 = pos + ux * s - uy * s;
                    let c2 = pos + ux * s + uy * s;
                    let c3 = pos - ux * s + uy * s;
                    contours.push(CadContour {
                        curves: vec![
                            Curve3::Line(LineCurve { a: c0, b: c1 }),
                            Curve3::Line(LineCurve { a: c1, b: c2 }),
                            Curve3::Line(LineCurve { a: c2, b: c3 }),
                            Curve3::Line(LineCurve { a: c3, b: c0 }),
                        ],
                        closed: true,
                        restart_linetype_at_curves: false,
                    });
                }
                Some(CadGeometry {
                    points: vec![pos],
                    contours,
                    ..Default::default()
                })
            }
            "Wipeout" => {
                let basis = Self::entity_ocs_basis(&reader);
                let elevation = reader.field("Elevation").number(0.0);
                let raw_verts: Vec<Vec3> = reader
                    .field("ClippingBoundary")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                let ocs_verts: Vec<Vec3> = if raw_verts.len() == 2 {
                    let a = raw_verts[0];
                    let b = raw_verts[1];
                    vec![
                        Vec3::new(a.x, a.y, elevation),
                        Vec3::new(b.x, a.y, elevation),
                        Vec3::new(b.x, b.y, elevation),
                        Vec3::new(a.x, b.y, elevation),
                    ]
                } else {
                    raw_verts
                        .into_iter()
                        .map(|p| Vec3::new(p.x, p.y, elevation))
                        .collect()
                };
                if ocs_verts.len() < 3 {
                    return None;
                }
                let verts: Vec<Vec3> = ocs_verts.into_iter().map(|p| basis.point(p)).collect();
                let mut curves = Vec::with_capacity(verts.len());
                for i in 0..verts.len() {
                    curves.push(Curve3::Line(LineCurve {
                        a: verts[i],
                        b: verts[(i + 1) % verts.len()],
                    }));
                }
                let contour = CadContour {
                    curves,
                    closed: true,
                    restart_linetype_at_curves: false,
                };
                // Respect WIPEOUTFRAME (0 = off, 1 = on, 2 = display-only)
                let doc = snapshot.document();
                let frame_mode = reader
                    .field("Frame")
                    .number(doc.field("WipeoutFrame").number(1.0))
                    .round() as i32;
                let contours = if frame_mode == 0 {
                    Vec::new()
                } else {
                    vec![contour.clone()]
                };
                Some(CadGeometry {
                    contours,
                    regions: vec![CadRegion {
                        contours: vec![contour],
                        fill_rule: CadFillRule::EvenOdd,
                        argb: Some(BACKGROUND_MASK_ARGB),
                        gradient: None,
                    }],
                    filled: false,
                    ..Default::default()
                })
            }
            "Image" => {
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let u = reader.field("Uvector").vector(Vec3::UNIT_X);
                let v = reader.field("Vvector").vector(Vec3::UNIT_Y);
                let w = reader.field("Width").number(1.0);
                let h = reader.field("Height").number(1.0);
                let du = if u.length() > 1e-12 { u.normalized() * w } else { Vec3::xy(w, 0.0) };
                let dv = if v.length() > 1e-12 { v.normalized() * h } else { Vec3::xy(0.0, h) };
                let corners = vec![pos, pos + du, pos + du + dv, pos + dv];
                let mut curves = Vec::with_capacity(4);
                for i in 0..4 {
                    curves.push(Curve3::Line(LineCurve {
                        a: corners[i],
                        b: corners[(i + 1) % 4],
                    }));
                }
                let file_name = reader.field("FileName").text().to_string();
                let visible = reader.field("ShowImage").boolean(true);
                let use_clip = reader.field("UseClippingBoundary").boolean(true);
                let mut clip_polygon = Vec::new();
                if reader.field("Clipping").boolean(false) && use_clip {
                    let raw_clip: Vec<Vec3> = reader
                        .field("ClippingBoundary")
                        .items()
                        .iter()
                        .map(|p| p.vector(Vec3::ZERO))
                        .collect();
                    let img_w = reader.field("PixelWidth").number(1.0).max(1.0);
                    let img_h = reader.field("PixelHeight").number(1.0).max(1.0);
                    let to_world = |pt: Vec3| {
                        let tx = (pt.x + 0.5) / img_w;
                        let ty = 1.0 - (pt.y + 0.5) / img_h;
                        pos + du * tx + dv * ty
                    };
                    if raw_clip.len() == 2 {
                        let a = raw_clip[0];
                        let b = raw_clip[1];
                        clip_polygon.push(to_world(Vec3::xy(a.x, a.y)));
                        clip_polygon.push(to_world(Vec3::xy(b.x, a.y)));
                        clip_polygon.push(to_world(Vec3::xy(b.x, b.y)));
                        clip_polygon.push(to_world(Vec3::xy(a.x, b.y)));
                    } else if raw_clip.len() >= 3 {
                        clip_polygon = raw_clip.into_iter().map(to_world).collect();
                    }
                }
                let clip_outside = reader.field("ClipOutside").boolean(false);
                // Gate image border frame on document $IMAGEFRAME / RasterDisplayFrame
                let doc = snapshot.document();
                let show_frame = if doc.field("RasterDisplayFrame").exists() {
                    doc.field("RasterDisplayFrame").boolean(true)
                } else if doc.field("ImageFrame").exists() {
                    doc.field("ImageFrame").number(1.0) != 0.0
                } else if doc.field("RasterVariables").field("DisplayFrame").exists() {
                    doc.field("RasterVariables").field("DisplayFrame").boolean(true)
                } else {
                    true
                };
                let frame_contours = if show_frame {
                    let frame_pts = if !clip_outside && clip_polygon.len() >= 3 {
                        &clip_polygon
                    } else {
                        &corners
                    };
                    let mut f_curves = Vec::with_capacity(frame_pts.len());
                    for i in 0..frame_pts.len() {
                        f_curves.push(Curve3::Line(LineCurve {
                            a: frame_pts[i],
                            b: frame_pts[(i + 1) % frame_pts.len()],
                        }));
                    }
                    vec![CadContour {
                        curves: f_curves,
                        closed: true,
                        restart_linetype_at_curves: false,
                    }]
                } else {
                    Vec::new()
                };
                let _ = curves;
                Some(CadGeometry {
                    contours: frame_contours,
                    images: vec![CadImage {
                        file_name,
                        corners,
                        clip_polygon,
                        clip_outside,
                        brightness: reader.field("Brightness").number(50.0) as i16,
                        contrast: reader.field("Contrast").number(50.0) as i16,
                        fade: reader.field("Fade").number(0.0) as i16,
                        visible,
                    }],
                    ..Default::default()
                })
            }
            "Underlay" | "PdfUnderlay" | "DgnUnderlay" | "DwfUnderlay" => {
                let basis = Self::entity_ocs_basis(&reader);
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let scale = reader.field("Scale").vector(Vec3::new(1.0, 1.0, 1.0));
                let rot = reader.field("Rotation").number(0.0).to_radians();
                let xform = Affine3::move_by(pos)
                    * basis
                    * Affine3::rotate_z(rot)
                    * Affine3::scale(Vec3::new(scale.x.abs().max(1e-6), scale.y.abs().max(1e-6), 1.0));
                let raw_clip: Vec<Vec3> = reader
                    .field("ClippingBoundary")
                    .items()
                    .iter()
                    .map(|p| p.vector(Vec3::ZERO))
                    .collect();
                let poly_local = if raw_clip.len() == 2 {
                    let a = raw_clip[0];
                    let b = raw_clip[1];
                    vec![
                        Vec3::xy(a.x, a.y),
                        Vec3::xy(b.x, a.y),
                        Vec3::xy(b.x, b.y),
                        Vec3::xy(a.x, b.y),
                    ]
                } else if raw_clip.len() >= 3 {
                    raw_clip
                } else {
                    let w = reader.field("Width").number(1.0).max(1e-6);
                    let h = reader.field("Height").number(1.0).max(1e-6);
                    vec![
                        Vec3::xy(0.0, 0.0),
                        Vec3::xy(w, 0.0),
                        Vec3::xy(w, h),
                        Vec3::xy(0.0, h),
                    ]
                };
                let pts: Vec<Vec3> = poly_local.into_iter().map(|p| xform.point(p)).collect();
                let mut curves = Vec::with_capacity(pts.len());
                for i in 0..pts.len() {
                    curves.push(Curve3::Line(LineCurve {
                        a: pts[i],
                        b: pts[(i + 1) % pts.len()],
                    }));
                }
                let mut contours = vec![CadContour {
                    curves,
                    closed: true,
                    restart_linetype_at_curves: false,
                }];
                if pts.len() == 4 {
                    // Light diagonal placeholder cross inside underlay boundary
                    contours.push(CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: pts[0], b: pts[2] })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                }
                Some(CadGeometry {
                    contours,
                    ..Default::default()
                })
            }
            "MLine" => {
                let basis = Self::entity_ocs_basis(&reader);
                let verts: Vec<Vec3> = reader
                    .field("Vertexes")
                    .items()
                    .iter()
                    .map(|v| v.field("Position").vector(v.vector(Vec3::ZERO)))
                    .collect();
                if verts.len() < 2 {
                    return None;
                }
                let scale = reader.field("Scale").number(1.0);
                let closed = reader.field("IsClosed").boolean(false);
                let no_start_caps = reader.field("NoStartCaps").boolean(false);
                let no_end_caps = reader.field("NoEndCaps").boolean(false);
                let just = reader.field("Justification").text().to_string();
                let style_reader = reader.field("Style");
                let style_flags = style_reader.field("Flags").number(0.0).round() as u32;
                let start_angle_deg = style_reader.field("StartAngle").number(90.0).clamp(10.0, 170.0);
                let end_angle_deg = style_reader.field("EndAngle").number(90.0).clamp(10.0, 170.0);
                let mut elem_specs: Vec<(f64, Option<u32>)> = style_reader
                    .field("Elements")
                    .items()
                    .iter()
                    .map(|e| {
                        let off = e.field("Offset").number(0.0) * scale;
                        let col = e.field("ColorArgb").number(0.0) as u32;
                        (off, (col != 0).then_some(col))
                    })
                    .collect();
                if elem_specs.is_empty() {
                    elem_specs = vec![(0.5 * scale, None), (-0.5 * scale, None)];
                }
                let min_off = elem_specs.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
                let max_off = elem_specs.iter().map(|e| e.0).fold(f64::NEG_INFINITY, f64::max);
                let shift = if just.eq_ignore_ascii_case("Top") {
                    -max_off
                } else if just.eq_ignore_ascii_case("Bottom") {
                    -min_off
                } else {
                    0.0
                };
                let shifted_elems: Vec<(f64, Option<u32>)> =
                    elem_specs.into_iter().map(|(o, c)| (o + shift, c)).collect();
                let shifted: Vec<f64> = shifted_elems.iter().map(|e| e.0).collect();

                // Compute per-vertex miter offset vectors (with optional StartAngle/EndAngle slant)
                let n = verts.len();
                let mut miters = Vec::with_capacity(n);
                for i in 0..n {
                    let prev_dir = if i > 0 {
                        (verts[i] - verts[i - 1]).normalized()
                    } else if closed {
                        (verts[0] - verts[n - 1]).normalized()
                    } else {
                        (verts[1] - verts[0]).normalized()
                    };
                    let next_dir = if i + 1 < n {
                        (verts[i + 1] - verts[i]).normalized()
                    } else if closed {
                        (verts[0] - verts[n - 1]).normalized()
                    } else {
                        prev_dir
                    };
                    let n1 = Vec3::cross(basis.z, prev_dir).normalized();
                    let n2 = Vec3::cross(basis.z, next_dir).normalized();
                    let miter = if !closed && i == 0 && (start_angle_deg - 90.0).abs() > 0.1 {
                        let cot = 1.0 / start_angle_deg.to_radians().tan();
                        n1 + next_dir * cot
                    } else if !closed && i + 1 == n && (end_angle_deg - 90.0).abs() > 0.1 {
                        let cot = 1.0 / end_angle_deg.to_radians().tan();
                        n1 - prev_dir * cot
                    } else {
                        let bis = n1 + n2;
                        if bis.length() > 1e-6 {
                            let u = bis.normalized();
                            let cos_half = Vec3::dot(u, n1).clamp(0.25, 1.0);
                            u * (1.0 / cos_half)
                        } else {
                            n1
                        }
                    };
                    miters.push(miter);
                }

                let mut contours = Vec::new();
                let mut stroke_groups = Vec::new();
                for &(off, elem_color) in &shifted_elems {
                    let offset_pts: Vec<Vec3> = (0..n).map(|i| verts[i] + miters[i] * off).collect();
                    let segs = if closed { n } else { n - 1 };
                    let mut curves = Vec::with_capacity(segs);
                    for i in 0..segs {
                        curves.push(Curve3::Line(LineCurve {
                            a: offset_pts[i],
                            b: offset_pts[(i + 1) % n],
                        }));
                    }
                    let contour = CadContour { curves, closed, restart_linetype_at_curves: false };
                    if let Some(argb) = elem_color {
                        stroke_groups.push(CadStrokeGroup {
                            contours: vec![contour],
                            argb: Some(argb),
                        });
                    } else {
                        contours.push(contour);
                    }
                }

                // DisplayJoints (MLineStyleFlags::DISPLAY_JOINTS = 2): miter lines at interior vertices
                if (style_flags & 2) != 0 && shifted.len() >= 2 {
                    let lo = shifted.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = shifted.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let start_i = if closed { 0 } else { 1 };
                    let end_i = if closed { n } else { n.saturating_sub(1) };
                    for i in start_i..end_i {
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: verts[i] + miters[i] * lo,
                                b: verts[i] + miters[i] * hi,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                }

                // Start/end caps: line caps (16/256), outer arc caps (64/1024), inner arc caps (32/512)
                if !closed && shifted.len() >= 2 {
                    let mut sorted_offs = shifted.clone();
                    sorted_offs.sort_by(|a, b| a.total_cmp(b));
                    let lo = sorted_offs[0];
                    let hi = *sorted_offs.last().unwrap();
                    let show_start_line = !no_start_caps
                        && ((style_flags & 16) != 0 || (style_flags & (16 | 32 | 64)) == 0);
                    let show_end_line = !no_end_caps
                        && ((style_flags & 256) != 0 || (style_flags & (256 | 512 | 1024)) == 0);
                    if show_start_line {
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: verts[0] + miters[0] * lo,
                                b: verts[0] + miters[0] * hi,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    if show_end_line {
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: verts[n - 1] + miters[n - 1] * lo,
                                b: verts[n - 1] + miters[n - 1] * hi,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    let emit_arc_cap = |v: Vec3, m: Vec3, tangent_out: Vec3, o_a: f64, o_b: f64, out: &mut Vec<CadContour>| {
                        let pa = v + m * o_a;
                        let pb = v + m * o_b;
                        let mid = (pa + pb) * 0.5;
                        let rad_vec = pb - mid;
                        let r = rad_vec.length();
                        if r > 1e-6 {
                            let u = rad_vec;
                            let v_axis = tangent_out.normalized() * r;
                            out.push(CadContour {
                                curves: vec![Curve3::Ellipse(EllipseCurve {
                                    center: mid,
                                    u,
                                    v: v_axis,
                                    start_angle: 0.0,
                                    sweep: std::f64::consts::PI,
                                })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                    };
                    let start_out = (verts[0] - verts[1]).normalized();
                    let end_out = (verts[n - 1] - verts[n - 2]).normalized();
                    if !no_start_caps && (style_flags & 64) != 0 {
                        emit_arc_cap(verts[0], miters[0], start_out, lo, hi, &mut contours);
                    }
                    if !no_start_caps && (style_flags & 32) != 0 && sorted_offs.len() >= 4 {
                        for pair in 1..(sorted_offs.len() / 2) {
                            emit_arc_cap(
                                verts[0],
                                miters[0],
                                start_out,
                                sorted_offs[pair],
                                sorted_offs[sorted_offs.len() - 1 - pair],
                                &mut contours,
                            );
                        }
                    }
                    if !no_end_caps && (style_flags & 1024) != 0 {
                        emit_arc_cap(verts[n - 1], miters[n - 1], end_out, lo, hi, &mut contours);
                    }
                    if !no_end_caps && (style_flags & 512) != 0 && sorted_offs.len() >= 4 {
                        for pair in 1..(sorted_offs.len() / 2) {
                            emit_arc_cap(
                                verts[n - 1],
                                miters[n - 1],
                                end_out,
                                sorted_offs[pair],
                                sorted_offs[sorted_offs.len() - 1 - pair],
                                &mut contours,
                            );
                        }
                    }
                }

                // Optional MLine background fill
                let mut regions = Vec::new();
                if style_reader.field("FillOn").boolean(false) && shifted.len() >= 2 {
                    let lo = shifted.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = shifted.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let mut ring: Vec<Vec3> = (0..n).map(|i| verts[i] + miters[i] * hi).collect();
                    for i in (0..n).rev() {
                        ring.push(verts[i] + miters[i] * lo);
                    }
                    let curves: Vec<Curve3> = (0..ring.len())
                        .map(|i| Curve3::Line(LineCurve {
                            a: ring[i],
                            b: ring[(i + 1) % ring.len()],
                        }))
                        .collect();
                    let fill_c = style_reader.field("FillColorArgb").number(0.0) as u32;
                    regions.push(CadRegion {
                        contours: vec![CadContour {
                            curves,
                            closed: true,
                            restart_linetype_at_curves: false,
                        }],
                        fill_rule: CadFillRule::NonZero,
                        argb: if fill_c != 0 { Some(fill_c) } else { None },
                        gradient: None,
                    });
                }

                Some(CadGeometry {
                    contours,
                    regions,
                    stroke_groups,
                    ..Default::default()
                })
            }
            "Tolerance" => {
                let basis = Self::entity_ocs_basis(&reader);
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let x_raw = reader.field("XAxisVector").vector(basis.x);
                let x_dir = if x_raw.length() > 1e-12 {
                    x_raw.normalized()
                } else {
                    basis.x
                };
                let y_dir = Vec3::cross(basis.z, x_dir).normalized();
                let h = reader.field("TextHeight").number(2.5).max(0.25);
                let val = reader.field("Value").text().to_string();
                let rows: Vec<&str> = val.split('\n').collect();
                let row_h = h * 1.8;
                let pad_x = h * 0.4;
                let mut contours = Vec::new();
                let mut texts = Vec::new();
                for (r_idx, row) in rows.iter().enumerate() {
                    let cells: Vec<&str> = row
                        .split("%%v")
                        .filter(|s| !s.is_empty())
                        .collect();
                    if cells.is_empty() {
                        continue;
                    }
                    let y_top = -(r_idx as f64) * row_h;
                    let y_bot = y_top - row_h;
                    let mut x_cur = 0.0;
                    for cell in cells {
                        let clean = decode_gdt_symbols(cell);
                        let cw = (clean.chars().count().max(1) as f64) * h * 0.72 + pad_x * 2.0;
                        let p0 = pos + x_dir * x_cur + y_dir * y_bot;
                        let p1 = pos + x_dir * (x_cur + cw) + y_dir * y_bot;
                        let p2 = pos + x_dir * (x_cur + cw) + y_dir * y_top;
                        let p3 = pos + x_dir * x_cur + y_dir * y_top;
                        contours.push(CadContour {
                            curves: vec![
                                Curve3::Line(LineCurve { a: p0, b: p1 }),
                                Curve3::Line(LineCurve { a: p1, b: p2 }),
                                Curve3::Line(LineCurve { a: p2, b: p3 }),
                                Curve3::Line(LineCurve { a: p3, b: p0 }),
                            ],
                            closed: true,
                            restart_linetype_at_curves: false,
                        });
                        texts.push(CadText {
                            content: clean,
                            origin: pos + x_dir * (x_cur + pad_x) + y_dir * (y_bot + (row_h - h) * 0.5),
                            x_axis: x_dir,
                            y_axis: y_dir,
                            height: h,
                            width_factor: 1.0,
                            alignment: "BaselineLeft".into(),
                            ..Default::default()
                        });
                        x_cur += cw;
                    }
                }
                if contours.is_empty() && texts.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    texts,
                    ..Default::default()
                })
            }
            "MultiLeader" | "MLeader" => {
                let basis = Self::entity_ocs_basis(&reader);
                let arrow_size = reader.field("ArrowheadSize").number(2.5).abs().max(0.0);
                let leader_type = reader.field("LeaderType").text().to_string();
                let is_spline_leader = leader_type.eq_ignore_ascii_case("Spline");
                let landing_gap = reader.field("LandingGap").number(0.0).max(0.0);
                let mut contours = Vec::new();
                let mut regions = Vec::new();
                let mut primary_dogleg_sign = 1.0_f64;
                let mut primary_dogleg_end: Option<Vec3> = None;
                for leader in reader.field("Leaders").items() {
                    let landing = leader.field("LandingPoint").vector(Vec3::ZERO);
                    let dogleg_dir = leader.field("DoglegDirection").vector(Vec3::UNIT_X);
                    let dogleg_len = leader.field("DoglegLength").number(0.0);
                    if dogleg_len.abs() > 1e-6 && dogleg_dir.length() > 1e-12 {
                        let d_unit = dogleg_dir.normalized();
                        if d_unit.x < -1e-6 {
                            primary_dogleg_sign = -1.0;
                        }
                        let d_end = landing + d_unit * dogleg_len;
                        primary_dogleg_end.get_or_insert(d_end + d_unit * landing_gap);
                        contours.push(CadContour {
                            curves: vec![Curve3::Line(LineCurve { a: landing, b: d_end })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        });
                    }
                    for line in leader.field("Lines").items() {
                        let mut pts: Vec<Vec3> = line
                            .field("Vertexes")
                            .items()
                            .iter()
                            .map(|p| p.vector(Vec3::ZERO))
                            .collect();
                        if pts.is_empty() {
                            continue;
                        }
                        if Vec3::distance(*pts.last().unwrap(), landing) > 1e-6 {
                            pts.push(landing);
                        }
                        let curves: Vec<Curve3> = if is_spline_leader && pts.len() >= 3 {
                            let deg = 3usize.min(pts.len() - 1);
                            let n = pts.len();
                            let m = n + deg + 1;
                            let mut knots = Vec::with_capacity(m);
                            for i in 0..m {
                                if i <= deg {
                                    knots.push(0.0);
                                } else if i >= n {
                                    knots.push(1.0);
                                } else {
                                    knots.push((i - deg) as f64 / (n - deg) as f64);
                                }
                            }
                            vec![Curve3::Nurbs(NurbsCurve {
                                degree: deg,
                                control_points: pts.clone(),
                                knots,
                                weights: vec![1.0; n],
                            })]
                        } else {
                            pts.windows(2)
                                .map(|w| Curve3::Line(LineCurve { a: w[0], b: w[1] }))
                                .collect()
                        };
                        if !curves.is_empty() {
                            contours.push(CadContour {
                                curves,
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                        if arrow_size > 1e-6 && pts.len() >= 2 {
                            let tip = pts[0];
                            let seg = pts[1] - tip;
                            let slen = seg.length();
                            if slen >= arrow_size * 0.5 {
                                let dir = seg / slen;
                                let perp = Vec3::cross(basis.z, dir).normalized();
                                let hw = arrow_size * (1.0 / 6.0);
                                let p1 = tip + dir * arrow_size + perp * hw;
                                let p2 = tip + dir * arrow_size - perp * hw;
                                regions.push(CadRegion {
                                    contours: vec![CadContour {
                                        curves: vec![
                                            Curve3::Line(LineCurve { a: tip, b: p1 }),
                                            Curve3::Line(LineCurve { a: p1, b: p2 }),
                                            Curve3::Line(LineCurve { a: p2, b: tip }),
                                        ],
                                        closed: true,
                                        restart_linetype_at_curves: false,
                                    }],
                                    fill_rule: CadFillRule::EvenOdd,
                                    argb: None,
                                    gradient: None,
                                });
                            }
                        }
                    }
                }
                let mut texts = Vec::new();
                let content_type = reader.field("ContentType").text().to_string();
                let txt = reader.field("Text").text().to_string();
                let has_resolved_block = reader.field("Block").exists()
                    || !reader.field("BlockName").text().is_empty();
                if content_type.eq_ignore_ascii_case("Block") {
                    // Only emit a placeholder circle when no Block definition is attached for
                    // CadSceneBuilder to expand directly.
                    if !has_resolved_block {
                        let bpos = reader
                            .field("BlockLocation")
                            .vector(primary_dogleg_end.unwrap_or(Vec3::ZERO));
                        let bscale = reader.field("BlockScale").vector(Vec3::new(1.0, 1.0, 1.0));
                        let r = (arrow_size.max(2.0)) * bscale.x.abs().max(0.25);
                        contours.push(CadContour {
                            curves: vec![Curve3::Ellipse(EllipseCurve {
                                center: bpos,
                                u: basis.x * r,
                                v: basis.y * r,
                                start_angle: 0.0,
                                sweep: TAU,
                            })],
                            closed: true,
                            restart_linetype_at_curves: false,
                        });
                    }
                } else if !txt.trim().is_empty() {
                    let raw_tpos = reader.field("TextPosition").vector(Vec3::ZERO);
                    let tpos = if raw_tpos == Vec3::ZERO {
                        primary_dogleg_end.unwrap_or(raw_tpos)
                    } else if landing_gap > 1e-6 && primary_dogleg_end.is_some() {
                        raw_tpos + basis.x * (primary_dogleg_sign * landing_gap)
                    } else {
                        raw_tpos
                    };
                    let th = reader.field("TextHeight").number(2.5).max(0.25);
                    let tw = reader.field("TextWidth").number(0.0).max(0.0);
                    let rot = reader.field("TextRotation").number(0.0).to_radians();
                    let tf = Affine3::rotate_z(rot);
                    let alignment = if primary_dogleg_sign < 0.0 {
                        "MiddleRight"
                    } else {
                        "MiddleLeft"
                    };
                    texts.push(CadText {
                        content: txt,
                        origin: tpos,
                        x_axis: basis.direction(tf.x),
                        y_axis: basis.direction(tf.y),
                        height: th,
                        width: tw,
                        width_factor: 1.0,
                        alignment: alignment.into(),
                        is_mtext: true,
                        multiline: true,
                        ..Default::default()
                    });
                }
                if contours.is_empty() && texts.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    regions,
                    texts,
                    ..Default::default()
                })
            }
            "Ole2Frame" => {
                let preview = reader.field("$oleRasterPreview");
                let mut corners: Vec<Vec3> = if preview.exists() {
                    preview
                        .field("Corners")
                        .items()
                        .iter()
                        .map(|p| p.vector(Vec3::ZERO))
                        .collect()
                } else {
                    Vec::new()
                };
                if corners.len() != 4 {
                    let ul = reader.field("UpperLeftCorner").vector(Vec3::ZERO);
                    let lr = reader.field("LowerRightCorner").vector(Vec3::ZERO);
                    if Vec3::distance(ul, lr) <= 1e-9 {
                        return None;
                    }
                    corners = vec![
                        Vec3::new(ul.x, lr.y, lr.z),
                        Vec3::new(lr.x, lr.y, lr.z),
                        Vec3::new(lr.x, ul.y, ul.z),
                        Vec3::new(ul.x, ul.y, ul.z),
                    ];
                }
                let mut curves = Vec::with_capacity(4);
                for i in 0..4 {
                    curves.push(Curve3::Line(LineCurve {
                        a: corners[i],
                        b: corners[(i + 1) % 4],
                    }));
                }
                let mut images = Vec::new();
                if preview.exists() {
                    let href = preview.field("Reference").text().to_string();
                    if !href.is_empty() {
                        images.push(CadImage {
                            file_name: href,
                            corners: corners.clone(),
                            clip_polygon: Vec::new(),
                            clip_outside: false,
                            brightness: 50,
                            contrast: 50,
                            fade: 0,
                            visible: true,
                        });
                    }
                }
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed: true,
                        restart_linetype_at_curves: false,
                    }],
                    images,
                    ..Default::default()
                })
            }
            "Light" => {
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let target = reader.field("Target").vector(pos);
                let r = 2.0_f64;
                let mut contours = vec![
                    CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center: pos,
                            u: Vec3::xy(r, 0.0),
                            v: Vec3::xy(0.0, r),
                            start_angle: 0.0,
                            sweep: TAU,
                        })],
                        closed: true,
                        restart_linetype_at_curves: false,
                    },
                    CadContour {
                        curves: vec![Curve3::Line(LineCurve {
                            a: pos - Vec3::xy(r * 1.5, 0.0),
                            b: pos + Vec3::xy(r * 1.5, 0.0),
                        })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    },
                    CadContour {
                        curves: vec![Curve3::Line(LineCurve {
                            a: pos - Vec3::xy(0.0, r * 1.5),
                            b: pos + Vec3::xy(0.0, r * 1.5),
                        })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    },
                ];
                if Vec3::distance(pos, target) > 1e-6 {
                    contours.push(CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: pos, b: target })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                }
                Some(CadGeometry {
                    contours,
                    points: vec![pos],
                    ..Default::default()
                })
            }
            "Section" => {
                let verts: Vec<Vec3> = reader
                    .field("Vertexes")
                    .items()
                    .iter()
                    .map(|p| p.vector(Vec3::ZERO))
                    .collect();
                if verts.len() < 2 {
                    return None;
                }
                let curves: Vec<Curve3> = verts
                    .windows(2)
                    .map(|w| Curve3::Line(LineCurve { a: w[0], b: w[1] }))
                    .collect();
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed: false,
                        restart_linetype_at_curves: false,
                    }],
                    ..Default::default()
                })
            }
            "Table" | "StoredTable" => {
                let basis = Self::entity_ocs_basis(&reader);
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let h_dir_raw = reader.field("HorizontalDirection").vector(basis.x);
                let x_dir = if h_dir_raw.length() > 1e-12 {
                    h_dir_raw.normalized()
                } else {
                    basis.x
                };
                let y_dir = Vec3::cross(basis.z, x_dir).normalized();
                let row_heights: Vec<f64> = reader
                    .field("RowHeights")
                    .items()
                    .iter()
                    .map(|r| r.number(5.0).max(0.5))
                    .collect();
                let col_widths: Vec<f64> = reader
                    .field("ColumnWidths")
                    .items()
                    .iter()
                    .map(|r| r.number(20.0).max(1.0))
                    .collect();
                let nrows = row_heights.len();
                let ncols = col_widths.len();
                if nrows == 0 || ncols == 0 {
                    return None;
                }

                // Prefix sums for O(1) cell & merge span coordinates
                let mut row_y = Vec::with_capacity(nrows + 1);
                row_y.push(0.0);
                for &rh in &row_heights {
                    row_y.push(*row_y.last().unwrap() + rh);
                }
                let mut col_x = Vec::with_capacity(ncols + 1);
                col_x.push(0.0);
                for &cw in &col_widths {
                    col_x.push(*col_x.last().unwrap() + cw);
                }

                // Map both sparse (Row/Column fields) and dense (row-major sequential) cells
                let cell_items = reader.field("Cells").items();
                let mut cell_grid: Vec<Option<usize>> = vec![None; nrows * ncols];
                for (idx, cell) in cell_items.iter().enumerate() {
                    let (r, c) = if cell.field("Row").exists() || cell.field("Column").exists() {
                        (
                            cell.field("Row").number(0.0).round().max(0.0) as usize,
                            cell.field("Column").number(0.0).round().max(0.0) as usize,
                        )
                    } else {
                        (idx / ncols, idx % ncols)
                    };
                    if r < nrows && c < ncols {
                        cell_grid[r * ncols + c] = Some(idx);
                    }
                }

                let mut covered = vec![false; nrows * ncols];
                let mut contours = Vec::new();
                let mut regions = Vec::new();
                let mut texts = Vec::new();
                let cell_pt = |cx: f64, cy: f64| pos + x_dir * cx - y_dir * cy;

                for r in 0..nrows {
                    for c in 0..ncols {
                        if covered[r * ncols + c] {
                            continue;
                        }
                        let cell_opt = cell_grid[r * ncols + c].and_then(|i| cell_items.get(i));
                        let (r_span, c_span) = if let Some(cell) = cell_opt {
                            let rs = (cell.field("RowSpan").number(1.0).round() as usize)
                                .max(1)
                                .min(nrows - r);
                            let cs = (cell.field("ColumnSpan").number(1.0).round() as usize)
                                .max(1)
                                .min(ncols - c);
                            (rs, cs)
                        } else {
                            (1, 1)
                        };
                        for dr in 0..r_span {
                            for dc in 0..c_span {
                                if dr != 0 || dc != 0 {
                                    covered[(r + dr) * ncols + (c + dc)] = true;
                                }
                            }
                        }

                        let x0 = col_x[c];
                        let x1 = col_x[c + c_span];
                        let y0 = row_y[r];
                        let y1 = row_y[r + r_span];
                        let cw = x1 - x0;
                        let rh = y1 - y0;
                        let p_tl = cell_pt(x0, y0);
                        let p_tr = cell_pt(x1, y0);
                        let p_br = cell_pt(x1, y1);
                        let p_bl = cell_pt(x0, y1);

                        let (b_top, b_right, b_bottom, b_left) = if let Some(cell) = cell_opt {
                            (
                                cell.field("BorderTop").boolean(true),
                                cell.field("BorderRight").boolean(true),
                                cell.field("BorderBottom").boolean(true),
                                cell.field("BorderLeft").boolean(true),
                            )
                        } else {
                            (true, true, true, true)
                        };

                        if b_top {
                            contours.push(CadContour {
                                curves: vec![Curve3::Line(LineCurve { a: p_tl, b: p_tr })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                        if b_right {
                            contours.push(CadContour {
                                curves: vec![Curve3::Line(LineCurve { a: p_tr, b: p_br })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                        if b_bottom {
                            contours.push(CadContour {
                                curves: vec![Curve3::Line(LineCurve { a: p_br, b: p_bl })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }
                        if b_left {
                            contours.push(CadContour {
                                curves: vec![Curve3::Line(LineCurve { a: p_bl, b: p_tl })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            });
                        }

                        if let Some(cell) = cell_opt {
                            // Optional cell background fill
                            let bg_argb = cell.field("BackgroundColorArgb").number(0.0) as u32;
                            if bg_argb != 0 {
                                regions.push(CadRegion {
                                    contours: vec![CadContour {
                                        curves: vec![
                                            Curve3::Line(LineCurve { a: p_tl, b: p_tr }),
                                            Curve3::Line(LineCurve { a: p_tr, b: p_br }),
                                            Curve3::Line(LineCurve { a: p_br, b: p_bl }),
                                            Curve3::Line(LineCurve { a: p_bl, b: p_tl }),
                                        ],
                                        closed: true,
                                        restart_linetype_at_curves: false,
                                    }],
                                    fill_rule: CadFillRule::EvenOdd,
                                    argb: Some(bg_argb),
                                    gradient: None,
                                });
                            }

                            let val = cell.field("Text").text().to_string();
                            if !val.trim().is_empty() {
                                let th = cell
                                    .field("TextHeight")
                                    .number(rh * 0.45)
                                    .clamp(0.25, rh * 0.85);
                                let align_field = cell.field("Alignment");
                                let align_name = resolve_table_cell_alignment(&align_field);
                                let pad_x = (cw * 0.08).min(th * 0.6);
                                let pad_y = (rh * 0.12).min(th * 0.5);
                                let al_low = align_name.to_ascii_lowercase();
                                let tx = if al_low.contains("left") {
                                    x0 + pad_x
                                } else if al_low.contains("right") {
                                    x1 - pad_x
                                } else {
                                    0.5 * (x0 + x1)
                                };
                                let ty = if al_low.contains("top") {
                                    y0 + pad_y
                                } else if al_low.contains("bottom") {
                                    y1 - pad_y
                                } else {
                                    0.5 * (y0 + y1)
                                };
                                texts.push(CadText {
                                    content: val,
                                    origin: cell_pt(tx, ty),
                                    x_axis: x_dir,
                                    y_axis: y_dir,
                                    height: th,
                                    width: (cw - pad_x * 2.0).max(th),
                                    width_factor: 1.0,
                                    alignment: align_name.into(),
                                    is_mtext: true,
                                    multiline: true,
                                    ..Default::default()
                                });
                            }
                        }
                    }
                }
                Some(CadGeometry {
                    contours,
                    regions,
                    texts,
                    ..Default::default()
                })
            }
            "Text" | "MText" | "Attribute" | "AttributeDefinition" => {
                let src = CadTextProjection::read_display_source(snapshot, entity_id)?;
                if src.text.content.trim().is_empty() {
                    return None;
                }
                let mut contours = Vec::new();
                let mut regions = Vec::new();
                if src.has_background || src.has_text_frame {
                    let t = &src.text;
                    let stripped = if t.is_mtext {
                        crate::cad_text_projection::strip_mtext_formatting(&t.content)
                    } else {
                        t.content.clone()
                    };
                    let lines: Vec<&str> = stripped.split('\n').collect();
                    let line_count = lines.len().max(1) as f64;
                    let max_chars = lines
                        .iter()
                        .map(|l| l.chars().count())
                        .max()
                        .unwrap_or(1)
                        .max(1) as f64;
                    let box_w = if t.width > 1e-6 {
                        t.width
                    } else {
                        max_chars * t.height * 0.62 * t.width_factor
                    };
                    let box_h = line_count * t.height * t.line_spacing.factor.max(0.5) * 1.35;
                    let margin = t.height * (src.background_border_factor - 1.0).max(0.15) * 0.5;
                    let align = t.alignment.to_ascii_lowercase();
                    let x0 = if align.contains("center") {
                        -box_w * 0.5 - margin
                    } else if align.contains("right") {
                        -box_w - margin
                    } else {
                        -margin
                    };
                    let x1 = x0 + box_w + margin * 2.0;
                    let y0 = if align.contains("top") {
                        -box_h - margin
                    } else if align.contains("middle") {
                        -box_h * 0.5 - margin
                    } else {
                        -margin
                    };
                    let y1 = y0 + box_h + margin * 2.0;
                    let p0 = t.origin + t.x_axis * x0 + t.y_axis * y0;
                    let p1 = t.origin + t.x_axis * x1 + t.y_axis * y0;
                    let p2 = t.origin + t.x_axis * x1 + t.y_axis * y1;
                    let p3 = t.origin + t.x_axis * x0 + t.y_axis * y1;
                    let box_contour = CadContour {
                        curves: vec![
                            Curve3::Line(LineCurve { a: p0, b: p1 }),
                            Curve3::Line(LineCurve { a: p1, b: p2 }),
                            Curve3::Line(LineCurve { a: p2, b: p3 }),
                            Curve3::Line(LineCurve { a: p3, b: p0 }),
                        ],
                        closed: true,
                        restart_linetype_at_curves: false,
                    };
                    if src.has_background {
                        let bg_color = if src.background_use_canvas {
                            Some(BACKGROUND_MASK_ARGB)
                        } else {
                            src.background_argb.or(Some(BACKGROUND_MASK_ARGB))
                        };
                        regions.push(CadRegion {
                            contours: vec![box_contour.clone()],
                            fill_rule: CadFillRule::EvenOdd,
                            argb: bg_color,
                            gradient: None,
                        });
                    }
                    if src.has_text_frame {
                        contours.push(box_contour);
                    }
                }
                Some(CadGeometry {
                    contours,
                    regions,
                    texts: vec![src.text],
                    ..Default::default()
                })
            }
            _ => None,
        }
    }
}

fn decode_gdt_symbols(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut rest = cell;
    while let Some(pos) = rest.find("{\\Fgdt;") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 7..];
        if let Some(end) = after.find('}') {
            for ch in after[..end].chars() {
                match ch.to_ascii_lowercase() {
                    'a' => out.push('∠'),
                    'b' => out.push('⊥'),
                    'c' => out.push('⏥'),
                    'd' => out.push('⌓'),
                    'e' => out.push('○'),
                    'f' => out.push('∥'),
                    'g' => out.push('⌭'),
                    'h' => out.push('↗'),
                    'i' => out.push('⌯'),
                    'j' => out.push('⌖'),
                    'k' => out.push('⌒'),
                    'l' => out.push('Ⓛ'),
                    'm' => out.push('Ⓜ'),
                    'n' => out.push('⌀'),
                    'p' => out.push('Ⓟ'),
                    'r' => out.push('◎'),
                    's' => out.push('Ⓢ'),
                    't' => out.push('⌰'),
                    'u' => out.push('—'),
                    'v' => out.push('⌳'),
                    'z' => out.push('⌴'),
                    other => out.push(other),
                }
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[pos..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn resolve_table_cell_alignment(field: &ShadowReader<'_>) -> &'static str {
    let t = field.text();
    if !t.is_empty() {
        return match t.to_ascii_lowercase().as_str() {
            "topleft" | "1" => "TopLeft",
            "topcenter" | "2" => "TopCenter",
            "topright" | "3" => "TopRight",
            "middleleft" | "4" => "MiddleLeft",
            "middlecenter" | "5" => "MiddleCenter",
            "middleright" | "6" => "MiddleRight",
            "bottomleft" | "7" => "BottomLeft",
            "bottomcenter" | "8" => "BottomCenter",
            "bottomright" | "9" => "BottomRight",
            _ => "MiddleCenter",
        };
    }
    match field.number(5.0).round() as i32 {
        1 => "TopLeft",
        2 => "TopCenter",
        3 => "TopRight",
        4 => "MiddleLeft",
        6 => "MiddleRight",
        7 => "BottomLeft",
        8 => "BottomCenter",
        9 => "BottomRight",
        _ => "MiddleCenter",
    }
}

/// Interpolates a clamped cubic B-spline through fit points using chord-length parameterization
/// and a natural tridiagonal linear solve (matches `.NET` `InterpolateCubicSpline`).
fn interpolate_cubic_spline(fits: &[Vec3], closed: bool) -> Option<NurbsCurve> {
    let mut pts: Vec<Vec3> = Vec::with_capacity(fits.len() + 1);
    for &p in fits {
        if pts
            .last()
            .map_or(true, |&prev| Vec3::distance(prev, p) > 1e-9)
        {
            pts.push(p);
        }
    }
    if closed && pts.len() >= 3 && Vec3::distance(pts[0], *pts.last().unwrap()) > 1e-9 {
        pts.push(pts[0]);
    }
    let n = pts.len();
    if n < 3 {
        return None;
    }
    // Chord-length parameters u[0..n] in [0, 1]
    let mut u = vec![0.0_f64; n];
    let mut total = 0.0;
    for i in 1..n {
        total += Vec3::distance(pts[i - 1], pts[i]);
        u[i] = total;
    }
    if total <= 1e-12 {
        return None;
    }
    for v in &mut u {
        *v /= total;
    }
    u[n - 1] = 1.0;

    if n == 3 {
        // Quadratic interpolating B-spline through 3 points
        let t = u[1].clamp(0.05, 0.95);
        let one_m = 1.0 - t;
        let denom = 2.0 * one_m * t;
        let p1 = (pts[1] - pts[0] * (one_m * one_m) - pts[2] * (t * t)) * (1.0 / denom);
        return Some(NurbsCurve {
            degree: 2,
            control_points: vec![pts[0], p1, pts[2]],
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            weights: vec![1.0; 3],
        });
    }

    // Clamped cubic B-spline knot vector of length n + 4 with averaging
    let deg = 3usize;
    let m = n + deg + 1;
    let mut knots = vec![0.0_f64; m];
    for j in 1..(n - deg) {
        knots[j + deg] = (u[j] + u[j + 1] + u[j + 2]) / 3.0;
    }
    for slot in &mut knots[(m - deg - 1)..m] {
        *slot = 1.0;
    }

    // Solve banded linear system N(u_i) * P = Q_i via Gaussian elimination with partial pivoting
    // (small/moderate n) or fast tridiagonal band solve when n is large.
    let mut mat = vec![vec![0.0_f64; n]; n];
    let mut rhs_x = vec![0.0_f64; n];
    let mut rhs_y = vec![0.0_f64; n];
    let mut rhs_z = vec![0.0_f64; n];
    for i in 0..n {
        let param = u[i];
        let span = find_knot_span(n, deg, param, &knots);
        let basis = eval_cubic_basis(span, param, &knots);
        for (k, &b_val) in basis.iter().enumerate().take(deg + 1) {
            let col = span + k - deg;
            if col < n {
                mat[i][col] = b_val;
            }
        }
        rhs_x[i] = pts[i].x;
        rhs_y[i] = pts[i].y;
        rhs_z[i] = pts[i].z;
    }
    let px = solve_linear_system(&mat, &rhs_x)?;
    let py = solve_linear_system(&mat, &rhs_y)?;
    let pz = solve_linear_system(&mat, &rhs_z)?;
    let control_points: Vec<Vec3> = (0..n).map(|i| Vec3::new(px[i], py[i], pz[i])).collect();
    Some(NurbsCurve {
        degree: deg,
        control_points,
        knots,
        weights: vec![1.0; n],
    })
}

fn find_knot_span(n: usize, p: usize, u: f64, knots: &[f64]) -> usize {
    if u >= knots[n] {
        return n - 1;
    }
    if u <= knots[p] {
        return p;
    }
    let mut low = p;
    let mut high = n;
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

fn eval_cubic_basis(span: usize, u: f64, knots: &[f64]) -> [f64; 4] {
    let mut n = [0.0_f64; 4];
    let mut left = [0.0_f64; 4];
    let mut right = [0.0_f64; 4];
    n[0] = 1.0;
    for j in 1..=3 {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom.abs() > 1e-14 {
                n[r] / denom
            } else {
                0.0
            };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

fn solve_linear_system(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if n == 0 || a.len() != n {
        return None;
    }
    let mut m: Vec<Vec<f64>> = a.to_vec();
    let mut rhs = b.to_vec();
    for k in 0..n {
        let mut pivot = k;
        let mut max_v = m[k][k].abs();
        for (i, row) in m.iter().enumerate().skip(k + 1) {
            let v = row[k].abs();
            if v > max_v {
                max_v = v;
                pivot = i;
            }
        }
        if max_v < 1e-14 || !max_v.is_finite() {
            return None;
        }
        if pivot != k {
            m.swap(k, pivot);
            rhs.swap(k, pivot);
        }
        let diag = m[k][k];
        let (head, tail) = m.split_at_mut(k + 1);
        let pivot_row = &head[k];
        for (offset, row) in tail.iter_mut().enumerate() {
            let i = k + 1 + offset;
            let factor = row[k] / diag;
            if factor.abs() <= 1e-18 {
                continue;
            }
            for (dst, &src) in row[k..n].iter_mut().zip(&pivot_row[k..n]) {
                *dst -= factor * src;
            }
            rhs[i] -= factor * rhs[k];
        }
    }
    let mut x = vec![0.0_f64; n];
    for i in (0..n).rev() {
        let mut sum = rhs[i];
        for j in (i + 1)..n {
            sum -= m[i][j] * x[j];
        }
        x[i] = sum / m[i][i];
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}

impl StandardEntityProjector {
    /// Delegates hatch boundary island loop selection to [`HatchIslandResolver::select_contours`].
    fn select_hatch_island_loops(ocs_contours: &[CadContour], style: &str) -> Vec<usize> {
        let island_style = if style.eq_ignore_ascii_case("Outer") || style == "1" {
            CadHatchIslandStyle::Outer
        } else if style.eq_ignore_ascii_case("Ignore") || style == "2" {
            CadHatchIslandStyle::Ignore
        } else {
            CadHatchIslandStyle::Normal
        };
        HatchIslandResolver::select_contours(
            ocs_contours,
            island_style,
            &HatchIslandOptions::default(),
        )
    }
}
