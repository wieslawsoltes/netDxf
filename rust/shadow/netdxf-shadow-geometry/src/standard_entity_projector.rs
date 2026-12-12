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
                    let periodic = edge.field("IsPeriodic").boolean(false);
                    let mut cps: Vec<Vec3> = edge
                        .field("ControlPoints")
                        .items()
                        .iter()
                        .map(|r| {
                            let p = r.vector(Vec3::ZERO);
                            Vec3::new(p.x, p.y, elevation)
                        })
                        .collect();
                    let mut weights: Vec<f64> = edge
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
                    if periodic
                        && cps.len() >= degree
                        && knots.len() == cps.len() + 2 * degree + 1
                    {
                        let orig_len = cps.len();
                        let mut wrapped = Vec::with_capacity(orig_len + degree);
                        wrapped.extend_from_slice(&cps[orig_len - degree..]);
                        wrapped.extend_from_slice(&cps);
                        cps = wrapped;
                        if weights.len() == orig_len {
                            let mut wrapped_w = Vec::with_capacity(orig_len + degree);
                            wrapped_w.extend_from_slice(&weights[orig_len - degree..]);
                            wrapped_w.extend_from_slice(&weights);
                            weights = wrapped_w;
                        }
                    }
                    if cps.len() >= 2 {
                        curves.push(Curve3::Nurbs(NurbsCurve {
                            degree: degree.min(cps.len() - 1),
                            control_points: cps,
                            knots,
                            weights,
                        }));
                    } else {
                        let fits: Vec<Vec3> = edge
                            .field("FitPoints")
                            .items()
                            .iter()
                            .map(|r| {
                                let p = r.vector(Vec3::ZERO);
                                Vec3::new(p.x, p.y, elevation)
                            })
                            .collect();
                        if fits.len() == 2 {
                            curves.push(Curve3::Line(LineCurve {
                                a: fits[0],
                                b: fits[1],
                            }));
                        } else if fits.len() >= 3 {
                            if let Some(nurbs) = interpolate_cubic_spline(&fits, periodic) {
                                curves.push(Curve3::Nurbs(nurbs));
                            }
                        }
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

                // Arrowhead at leader tip honoring style LeaderArrow / DimArrow1 / DimBlk
                let mut leader_contours = vec![CadContour {
                    curves,
                    closed: false,
                    restart_linetype_at_curves: false,
                }];
                let mut regions = Vec::new();
                let show_arrow = reader.field("ShowArrowhead").boolean(true);
                if show_arrow && arrow_size > 1e-6 && pts.len() >= 2 {
                    let style_r = reader.field("Style");
                    let a1 = style_r.field("LeaderArrow").text().to_string();
                    let a2 = style_r.field("DimArrow1").text().to_string();
                    let a3 = style_r.field("DimBlk").text().to_string();
                    let arrow_name = if !a1.trim().is_empty() {
                        a1
                    } else if !a2.trim().is_empty() {
                        a2
                    } else {
                        a3
                    };
                    emit_arrowhead(
                        pts[0],
                        pts[1],
                        basis.z,
                        arrow_size,
                        &arrow_name,
                        &mut leader_contours,
                        &mut regions,
                    );
                }

                Some(CadGeometry {
                    contours: leader_contours,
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
                let mesh_layer = reader.field("Layer").text().to_string();
                let mut contours = Vec::new();
                let mut colored_faces: std::collections::BTreeMap<u32, Vec<CadContour>> =
                    std::collections::BTreeMap::new();
                for face in &faces {
                    let mut face_argb: Option<u32> = None;
                    let idx_items = if face.field("VertexIndexes").exists() {
                        if is_one_based {
                            let f_layer_ref = face.field("LayerRef");
                            let f_layer_name = face.field("Layer").text().to_string();
                            let resolved_layer = if f_layer_ref.exists() {
                                Some(f_layer_ref)
                            } else if !f_layer_name.is_empty() {
                                let direct = snapshot.read(ObjectId::new(format!("O:Layer:{f_layer_name}")));
                                if direct.exists() { Some(direct) } else { None }
                            } else {
                                None
                            };
                            if let Some(ref lobj) = resolved_layer {
                                if !lobj.field("IsVisible").boolean(true)
                                    || lobj.field("IsFrozen").boolean(false)
                                {
                                    continue;
                                }
                            }
                            let f_col = face.field("Color");
                            if f_col.exists()
                                && !f_col.field("IsByLayer").boolean(false)
                                && !f_col.field("IsByBlock").boolean(false)
                            {
                                let use_true = f_col.field("UseTrueColor").boolean(false);
                                let idx = f_col.field("Index").number(7.0) as i16;
                                face_argb = Some(if !use_true && idx == 7 {
                                    0xFFE4_E8EF
                                } else {
                                    let r = (f_col.field("R").number(228.0) as u32) & 0xFF;
                                    let g = (f_col.field("G").number(232.0) as u32) & 0xFF;
                                    let b = (f_col.field("B").number(239.0) as u32) & 0xFF;
                                    0xFF00_0000 | (r << 16) | (g << 8) | b
                                });
                            } else if !f_layer_name.is_empty()
                                && !f_layer_name.eq_ignore_ascii_case(&mesh_layer)
                            {
                                if let Some(ref lobj) = resolved_layer {
                                    let lc = lobj.field("Color");
                                    if lc.exists() {
                                        let use_true = lc.field("UseTrueColor").boolean(false);
                                        let idx = lc.field("Index").number(7.0) as i16;
                                        face_argb = Some(if !use_true && idx == 7 {
                                            0xFFE4_E8EF
                                        } else {
                                            let r = (lc.field("R").number(228.0) as u32) & 0xFF;
                                            let g = (lc.field("G").number(232.0) as u32) & 0xFF;
                                            let b = (lc.field("B").number(239.0) as u32) & 0xFF;
                                            0xFF00_0000 | (r << 16) | (g << 8) | b
                                        });
                                    } else {
                                        let raw = lobj.field("ColorArgb").number(0.0) as u32;
                                        if raw != 0 {
                                            face_argb = Some(if (raw & 0x00FF_FFFF) == 0x00FF_FFFF {
                                                0xFFE4_E8EF
                                            } else {
                                                raw
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        face.field("VertexIndexes").items()
                    } else {
                        face.items()
                    };
                    let idxs: Vec<i32> = idx_items
                        .iter()
                        .map(|r| r.number(0.0) as i32)
                        .filter(|&i| !is_one_based || i != 0)
                        .collect();
                    if idxs.len() < 2 {
                        continue;
                    }
                    let target: &mut Vec<CadContour> = if let Some(argb) = face_argb {
                        colored_faces.entry(argb).or_default()
                    } else {
                        &mut contours
                    };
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
                            target.push(CadContour {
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
                let stroke_groups: Vec<CadStrokeGroup> = colored_faces
                    .into_iter()
                    .filter(|(_, cs)| !cs.is_empty())
                    .map(|(argb, cs)| CadStrokeGroup {
                        contours: cs,
                        argb: Some(argb),
                    })
                    .collect();
                if contours.is_empty() && stroke_groups.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    stroke_groups,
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
                let verts: Vec<Vec3> = ocs_verts.iter().map(|&p| basis.point(p)).collect();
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
                let clip_inverted = reader.field("ClipModeInverted").boolean(false);
                let doc = snapshot.document();
                let mask_contours = if clip_inverted {
                    let mut min_x = f64::INFINITY;
                    let mut min_y = f64::INFINITY;
                    let mut max_x = f64::NEG_INFINITY;
                    let mut max_y = f64::NEG_INFINITY;
                    for &p in &ocs_verts {
                        min_x = min_x.min(p.x);
                        min_y = min_y.min(p.y);
                        max_x = max_x.max(p.x);
                        max_y = max_y.max(p.y);
                    }
                    let span = (max_x - min_x).max(max_y - min_y).max(1.0);
                    let diag = Vec3::distance(
                        doc.field("ExtMin").vector(Vec3::ZERO),
                        doc.field("ExtMax").vector(Vec3::ZERO),
                    );
                    let pad = if diag.is_finite() && diag > span {
                        diag * 2.0
                    } else {
                        span * 4.0 + 100.0
                    };
                    let outer_world = [
                        basis.point(Vec3::new(min_x - pad, min_y - pad, elevation)),
                        basis.point(Vec3::new(max_x + pad, min_y - pad, elevation)),
                        basis.point(Vec3::new(max_x + pad, max_y + pad, elevation)),
                        basis.point(Vec3::new(min_x - pad, max_y + pad, elevation)),
                    ];
                    let outer_contour = CadContour {
                        curves: (0..4)
                            .map(|i| {
                                Curve3::Line(LineCurve {
                                    a: outer_world[i],
                                    b: outer_world[(i + 1) % 4],
                                })
                            })
                            .collect(),
                        closed: true,
                        restart_linetype_at_curves: false,
                    };
                    vec![outer_contour, contour.clone()]
                } else {
                    vec![contour.clone()]
                };
                // Respect WIPEOUTFRAME (0 = off, 1 = on, 2 = display-only)
                let frame_mode = reader
                    .field("Frame")
                    .number(doc.field("WipeoutFrame").number(1.0))
                    .round() as i32;
                let contours = if frame_mode == 0 {
                    Vec::new()
                } else {
                    vec![contour]
                };
                Some(CadGeometry {
                    contours,
                    regions: vec![CadRegion {
                        contours: mask_contours,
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
                        let tx = pt.x / img_w;
                        let ty = pt.y / img_h;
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

                // Parse DisplayOptions (numeric bitmask or comma-separated enum flags) + explicit bools
                let disp_field = reader.field("DisplayOptions");
                let disp_text = disp_field.text();
                let disp_bits = disp_field.number(0.0).round() as i32;
                let has_disp = disp_field.exists();
                let has_flag = |name: &str, bit: i32| -> bool {
                    (disp_bits & bit) != 0
                        || disp_text
                            .split(',')
                            .any(|p| p.trim().eq_ignore_ascii_case(name))
                };
                let show_underlay = if reader.field("ShowUnderlay").exists() {
                    reader.field("ShowUnderlay").boolean(true)
                } else if has_disp {
                    has_flag("ShowUnderlay", 2)
                } else {
                    true
                };
                let clipping_on = if reader.field("ClippingOn").exists() {
                    reader.field("ClippingOn").boolean(false)
                } else if has_disp {
                    has_flag("ClippingOn", 1)
                } else {
                    // Legacy snapshots without DisplayOptions apply ClippingBoundary if present.
                    true
                };
                let monochrome = if reader.field("Monochrome").exists() {
                    reader.field("Monochrome").boolean(false)
                } else if has_disp {
                    has_flag("Monochrome", 4)
                } else {
                    false
                };
                let contrast = reader.field("Contrast").number(100.0).clamp(20.0, 100.0);
                let fade = reader.field("Fade").number(0.0).clamp(0.0, 80.0);

                // Resolve document frame visibility variable ($PDFFRAME / $DGNFRAME / $DWFFRAME)
                let doc = snapshot.document();
                let underlay_type = reader.field("UnderlayType").text().to_ascii_uppercase();
                let frame_var_name = if entity_type == "DgnUnderlay" || underlay_type == "DGN" {
                    "DgnFrame"
                } else if entity_type == "DwfUnderlay" || underlay_type == "DWF" {
                    "DwfFrame"
                } else {
                    "PdfFrame"
                };
                let frame_field = doc.field(frame_var_name);
                let show_frame = if frame_field.exists() {
                    frame_field.number(1.0).round() as i32 != 0
                } else {
                    true
                };

                if !show_frame && !show_underlay {
                    return None;
                }

                let raw_clip: Vec<Vec3> = if clipping_on {
                    reader
                        .field("ClippingBoundary")
                        .items()
                        .iter()
                        .map(|p| p.vector(Vec3::ZERO))
                        .collect()
                } else {
                    Vec::new()
                };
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
                let mut contours = Vec::new();
                let mut stroke_groups = Vec::new();
                if show_frame && pts.len() >= 3 {
                    let mut curves = Vec::with_capacity(pts.len());
                    for i in 0..pts.len() {
                        curves.push(Curve3::Line(LineCurve {
                            a: pts[i],
                            b: pts[(i + 1) % pts.len()],
                        }));
                    }
                    contours.push(CadContour {
                        curves,
                        closed: true,
                        restart_linetype_at_curves: false,
                    });
                }
                if show_underlay && pts.len() >= 4 {
                    let interior = CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: pts[0], b: pts[2] })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    };
                    if monochrome || fade > 0.5 || (contrast - 100.0).abs() > 0.5 {
                        let alpha = ((1.0 - fade / 100.0).clamp(0.15, 1.0) * 255.0).round() as u32;
                        let lum = (128.0 + (contrast - 50.0) * 1.2).clamp(40.0, 235.0).round() as u32;
                        let argb = if monochrome {
                            (alpha << 24) | (lum << 16) | (lum << 8) | lum
                        } else {
                            let r = (lum * 9 / 10).min(255);
                            let g = (lum * 95 / 100).min(255);
                            let b = lum.min(255);
                            (alpha << 24) | (r << 16) | (g << 8) | b
                        };
                        stroke_groups.push(CadStrokeGroup {
                            contours: vec![interior],
                            argb: Some(argb),
                        });
                    } else {
                        contours.push(interior);
                    }
                }
                if contours.is_empty() && stroke_groups.is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    contours,
                    stroke_groups,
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
                let doc_lt_scale = snapshot.document().field("LtScale").number(1.0).abs().max(1e-6);
                let ent_lt_scale = reader.field("LinetypeScale").number(1.0).abs().max(1e-6);
                let eff_lt_scale = doc_lt_scale * ent_lt_scale;
                let mut elem_specs: Vec<(f64, Option<u32>, String)> = style_reader
                    .field("Elements")
                    .items()
                    .iter()
                    .map(|e| {
                        let off = e.field("Offset").number(0.0) * scale;
                        let col = e.field("ColorArgb").number(0.0) as u32;
                        let lt = e.field("Linetype").text().to_string();
                        (off, (col != 0).then_some(col), lt)
                    })
                    .collect();
                if elem_specs.is_empty() {
                    elem_specs = vec![
                        (0.5 * scale, None, String::new()),
                        (-0.5 * scale, None, String::new()),
                    ];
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
                let shifted_elems: Vec<(f64, Option<u32>, String)> = elem_specs
                    .into_iter()
                    .map(|(o, c, lt)| (o + shift, c, lt))
                    .collect();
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
                let mut lt_components = Vec::new();
                for (e_idx, (off, elem_color, elem_lt)) in shifted_elems.iter().enumerate() {
                    let offset_pts: Vec<Vec3> = (0..n).map(|i| verts[i] + miters[i] * (*off)).collect();
                    let segs = if closed { n } else { n - 1 };
                    let mut curves = Vec::with_capacity(segs);
                    for i in 0..segs {
                        curves.push(Curve3::Line(LineCurve {
                            a: offset_pts[i],
                            b: offset_pts[(i + 1) % n],
                        }));
                    }
                    let contour = CadContour { curves, closed, restart_linetype_at_curves: false };
                    let has_custom_lt = !elem_lt.is_empty()
                        && !elem_lt.eq_ignore_ascii_case("ByLayer")
                        && !elem_lt.eq_ignore_ascii_case("ByBlock")
                        && !elem_lt.eq_ignore_ascii_case("Continuous");
                    if has_custom_lt {
                        let lt_obj = snapshot.read(ObjectId::new(format!("O:Linetype:{elem_lt}")));
                        let dashes: Vec<f64> = if lt_obj.exists() {
                            lt_obj
                                .field("Segments")
                                .items()
                                .iter()
                                .map(|s| {
                                    let l = if s.field("Length").exists() {
                                        s.field("Length").number(0.0)
                                    } else {
                                        s.number(0.0)
                                    };
                                    l * eff_lt_scale
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        if !dashes.is_empty() {
                            let comp_style = CadComponentStyle {
                                value: CadStyle {
                                    argb: elem_color.unwrap_or(0xFFE4_E8EF),
                                    lineweight: 0.25,
                                    dashes: dashes.clone(),
                                    layer: String::new(),
                                    visible: true,
                                    linetype: None,
                                    alignment: CadLinetypeAlignment::default(),
                                },
                                color: if elem_color.is_some() {
                                    CadStyleSource::Explicit
                                } else {
                                    CadStyleSource::ByBlock
                                },
                                lineweight: CadStyleSource::ByBlock,
                                linetype: CadStyleSource::Explicit,
                                alpha: None,
                                dashes,
                                dash_scale: 1.0,
                                inherit_layer: true,
                            };
                            lt_components.push(CadComponent {
                                key: format!("elem-{e_idx}"),
                                geometry: CadGeometry {
                                    contours: vec![contour],
                                    ..Default::default()
                                },
                                style: Some(comp_style),
                            });
                            continue;
                        }
                    }
                    if let Some(argb) = *elem_color {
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
                    let show_start_line = !no_start_caps && (style_flags & 16) != 0;
                    let show_end_line = !no_end_caps && (style_flags & 256) != 0;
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
                    let fill_c = style_reader.field("FillColorArgb").number(0.0) as u32;
                    let fill_argb = if fill_c != 0 { Some(fill_c) } else { None };
                    if closed {
                        let outer_pts: Vec<Vec3> = (0..n).map(|i| verts[i] + miters[i] * hi).collect();
                        let inner_pts: Vec<Vec3> = (0..n).map(|i| verts[i] + miters[i] * lo).collect();
                        let outer_curves: Vec<Curve3> = (0..n)
                            .map(|i| Curve3::Line(LineCurve { a: outer_pts[i], b: outer_pts[(i + 1) % n] }))
                            .collect();
                        let inner_curves: Vec<Curve3> = (0..n)
                            .map(|i| Curve3::Line(LineCurve { a: inner_pts[i], b: inner_pts[(i + 1) % n] }))
                            .collect();
                        regions.push(CadRegion {
                            contours: vec![
                                CadContour { curves: outer_curves, closed: true, restart_linetype_at_curves: false },
                                CadContour { curves: inner_curves, closed: true, restart_linetype_at_curves: false },
                            ],
                            fill_rule: CadFillRule::EvenOdd,
                            argb: fill_argb,
                            gradient: None,
                        });
                    } else {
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
                        regions.push(CadRegion {
                            contours: vec![CadContour {
                                curves,
                                closed: true,
                                restart_linetype_at_curves: false,
                            }],
                            fill_rule: CadFillRule::NonZero,
                            argb: fill_argb,
                            gradient: None,
                        });
                    }
                }

                if lt_components.is_empty() {
                    Some(CadGeometry {
                        contours,
                        regions,
                        stroke_groups,
                        ..Default::default()
                    })
                } else {
                    let mut components = Vec::with_capacity(lt_components.len() + 1);
                    if !contours.is_empty() || !regions.is_empty() || !stroke_groups.is_empty() {
                        components.push(CadComponent {
                            key: "base".to_string(),
                            geometry: CadGeometry {
                                contours,
                                regions,
                                stroke_groups,
                                ..Default::default()
                            },
                            style: None,
                        });
                    }
                    components.extend(lt_components);
                    Some(CadGeometry {
                        components,
                        ..Default::default()
                    })
                }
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
                let row_h = h * 1.8;
                let pad_x = h * 0.4;

                let ts = reader.field("Style").field("TextStyle");
                let tol_font = ts.field("FontFile").text().to_string();
                let tol_fam = {
                    let f = ts.field("FontFamilyName").text().to_string();
                    if f.is_empty() { tol_font.clone() } else { f }
                };

                // Prefer structured Entry1 / Entry2 / ProjectedToleranceZone / DatumIdentifier when captured
                let mut rows: Vec<Vec<String>> = Vec::new();
                for entry_name in ["Entry1", "Entry2"] {
                    let e = reader.field(entry_name);
                    if !e.exists() {
                        continue;
                    }
                    let mut cells = Vec::new();
                    let sym = e.field("GeometricSymbol").text().to_string();
                    if !sym.is_empty() && !sym.eq_ignore_ascii_case("None") {
                        cells.push(map_gdt_symbol_name(&sym));
                    }
                    for tol_name in ["Tolerance1", "Tolerance2"] {
                        let tv = e.field(tol_name);
                        if !tv.exists() {
                            continue;
                        }
                        let val = tv.field("Value").text().to_string();
                        if !val.trim().is_empty() {
                            let prefix = if tv.field("ShowDiameterSymbol").boolean(false) {
                                "⌀"
                            } else {
                                ""
                            };
                            let mc = map_material_condition_name(tv.field("MaterialCondition").text());
                            cells.push(format!("{prefix}{val}{mc}"));
                        }
                    }
                    for dat_name in ["Datum1", "Datum2", "Datum3"] {
                        let dv = e.field(dat_name);
                        if !dv.exists() {
                            continue;
                        }
                        let val = dv.field("Value").text().to_string();
                        if !val.trim().is_empty() {
                            let mc = map_material_condition_name(dv.field("MaterialCondition").text());
                            cells.push(format!("{val}{mc}"));
                        }
                    }
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
                let proj_val = reader.field("ProjectedToleranceZoneValue").text().to_string();
                let show_proj = reader.field("ShowProjectedToleranceZoneSymbol").boolean(false);
                if !proj_val.trim().is_empty() || show_proj {
                    let pt = format!("{proj_val}{}", if show_proj { "Ⓟ" } else { "" });
                    if !pt.trim().is_empty() {
                        rows.push(vec![pt]);
                    }
                }
                let datum_id = reader.field("DatumIdentifier").text().to_string();
                if !datum_id.trim().is_empty() {
                    rows.push(vec![datum_id]);
                }

                // Fallback to parsing raw DXF `Value` string when structured entries are absent
                if rows.is_empty() {
                    let val = reader.field("Value").text().to_string();
                    for raw_row in val.split('\n') {
                        let cells: Vec<String> = raw_row
                            .split("%%v")
                            .filter(|s| !s.is_empty())
                            .map(decode_gdt_symbols)
                            .collect();
                        if !cells.is_empty() {
                            rows.push(cells);
                        }
                    }
                }

                let mut contours = Vec::new();
                let mut texts = Vec::new();
                for (r_idx, cells) in rows.iter().enumerate() {
                    let y_top = -(r_idx as f64) * row_h;
                    let y_bot = y_top - row_h;
                    let mut x_cur = 0.0;
                    for clean in cells {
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
                            content: clean.clone(),
                            origin: pos + x_dir * (x_cur + pad_x) + y_dir * (y_bot + (row_h - h) * 0.5),
                            x_axis: x_dir,
                            y_axis: y_dir,
                            height: h,
                            width_factor: 1.0,
                            font: tol_font.clone(),
                            font_family: tol_fam.clone(),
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
                let content_scale = reader.field("ContentScale").number(1.0).abs().max(1e-6);
                let arrow_size = reader.field("ArrowheadSize").number(2.5).abs().max(0.0) * content_scale;
                let leader_type = reader.field("LeaderType").text().to_string();
                let is_none_leader = leader_type.eq_ignore_ascii_case("None") || leader_type == "0";
                let is_spline_leader = leader_type.eq_ignore_ascii_case("Spline") || leader_type == "2";
                let enable_landing = reader.field("EnableLanding").boolean(true);
                let enable_dogleg = reader.field("EnableDogleg").boolean(true);
                let landing_gap = if enable_landing {
                    reader.field("LandingGap").number(0.0).max(0.0) * content_scale
                } else {
                    0.0
                };
                let arrow_name = reader.field("ArrowheadName").text().to_string();
                let mut contours = Vec::new();
                let mut regions = Vec::new();
                let mut primary_dogleg_sign = 1.0_f64;
                let mut primary_dogleg_end: Option<Vec3> = None;
                if !is_none_leader {
                    for leader in reader.field("Leaders").items() {
                        let landing = leader.field("LandingPoint").vector(Vec3::ZERO);
                        let dogleg_dir = leader.field("DoglegDirection").vector(Vec3::UNIT_X);
                        let dogleg_len = leader.field("DoglegLength").number(0.0);
                        if enable_landing && enable_dogleg && dogleg_len.abs() > 1e-6 && dogleg_dir.length() > 1e-12 {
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
                                emit_arrowhead(
                                    pts[0],
                                    pts[1],
                                    basis.z,
                                    arrow_size,
                                    &arrow_name,
                                    &mut contours,
                                    &mut regions,
                                );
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
                    let th = (reader.field("TextHeight").number(2.5) * content_scale).max(0.25);
                    let tw = reader.field("TextWidth").number(0.0).max(0.0);
                    let rot = reader.field("TextRotation").number(0.0);
                    let tf = Affine3::rotate_z(rot);
                    let alignment = if primary_dogleg_sign < 0.0 {
                        "MiddleRight"
                    } else {
                        "MiddleLeft"
                    };
                    let ts = reader.field("TextStyle");
                    let font = ts.field("FontFile").text().to_string();
                    let font_family = {
                        let fam = ts.field("FontFamilyName").text().to_string();
                        if fam.is_empty() { font.clone() } else { fam }
                    };
                    let x_ax = basis.direction(tf.x);
                    let y_ax = basis.direction(tf.y);
                    if reader.field("EnableFrameText").boolean(false) {
                        let stripped = crate::cad_text_projection::strip_mtext_formatting(&txt);
                        let lines: Vec<&str> = stripped.split('\n').collect();
                        let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f64;
                        let box_w = if tw > 1e-6 { tw } else { max_chars * th * 0.62 };
                        let box_h = (lines.len().max(1) as f64) * th * 1.35;
                        let margin = th * 0.35;
                        let x0 = if primary_dogleg_sign < 0.0 { -box_w - margin } else { -margin };
                        let x1 = x0 + box_w + margin * 2.0;
                        let y0 = -box_h * 0.5 - margin;
                        let y1 = box_h * 0.5 + margin;
                        let p0 = tpos + x_ax * x0 + y_ax * y0;
                        let p1 = tpos + x_ax * x1 + y_ax * y0;
                        let p2 = tpos + x_ax * x1 + y_ax * y1;
                        let p3 = tpos + x_ax * x0 + y_ax * y1;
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
                    }
                    texts.push(CadText {
                        content: txt,
                        origin: tpos,
                        x_axis: x_ax,
                        y_axis: y_ax,
                        height: th,
                        width: tw,
                        width_factor: 1.0,
                        font,
                        font_family,
                        alignment: alignment.into(),
                        is_mtext: true,
                        multiline: true,
                        ..Default::default()
                    });
                }
                if contours.is_empty() && regions.is_empty() && texts.is_empty() {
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
                let contours = if images.is_empty() {
                    vec![
                        CadContour {
                            curves,
                            closed: true,
                            restart_linetype_at_curves: false,
                        },
                        CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: corners[0],
                                b: corners[2],
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        },
                        CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: corners[1],
                                b: corners[3],
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        },
                    ]
                } else {
                    Vec::new()
                };
                Some(CadGeometry {
                    contours,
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
                let mut x_dir = if h_dir_raw.length() > 1e-12 {
                    h_dir_raw.normalized()
                } else {
                    basis.x
                };
                let raw_y = Vec3::cross(basis.z, x_dir);
                let y_dir = if raw_y.length() > 1e-9 {
                    raw_y.normalized()
                } else {
                    x_dir = basis.x;
                    basis.y
                };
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
                let mut stroke_groups = Vec::new();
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
                        let common_border_argb = cell_opt
                            .map(|cell| cell.field("BorderColorArgb").number(0.0) as u32)
                            .unwrap_or(0);
                        let edge_color = |field_name: &str| -> u32 {
                            cell_opt
                                .map(|cell| cell.field(field_name).number(0.0) as u32)
                                .filter(|&v| v != 0)
                                .unwrap_or(common_border_argb)
                        };

                        for (visible, a, b, col_argb) in [
                            (b_top, p_tl, p_tr, edge_color("BorderTopColorArgb")),
                            (b_right, p_tr, p_br, edge_color("BorderRightColorArgb")),
                            (b_bottom, p_br, p_bl, edge_color("BorderBottomColorArgb")),
                            (b_left, p_bl, p_tl, edge_color("BorderLeftColorArgb")),
                        ] {
                            if !visible {
                                continue;
                            }
                            let seg = CadContour {
                                curves: vec![Curve3::Line(LineCurve { a, b })],
                                closed: false,
                                restart_linetype_at_curves: false,
                            };
                            if col_argb != 0 {
                                stroke_groups.push(CadStrokeGroup {
                                    contours: vec![seg],
                                    argb: Some(col_argb),
                                });
                            } else {
                                contours.push(seg);
                            }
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
                                let raw_th = cell.field("TextHeight").number(0.0);
                                let th = if raw_th.is_finite() && raw_th > 1e-6 {
                                    raw_th.clamp(0.25, rh * 0.85)
                                } else {
                                    (rh * 0.45).clamp(0.25, rh * 0.85)
                                };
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
                                let text_argb = cell.field("TextColorArgb").number(0.0) as u32;
                                let content = if text_argb != 0 {
                                    let bgr = ((text_argb >> 16) & 0xFF)
                                        | (text_argb & 0xFF00)
                                        | ((text_argb & 0xFF) << 16);
                                    format!("\\c{bgr};{val}")
                                } else {
                                    val
                                };
                                texts.push(CadText {
                                    content,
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
                    stroke_groups,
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
                let mut out_texts = Vec::new();
                let t = &src.text;
                let mut total_box_w_override: Option<f64> = None;
                let mut bg_origin_offset = Vec3::ZERO;

                if entity_type == "MText" {
                    let cols_r = reader.field("Columns");
                    let col_type = cols_r.field("ColumnType").text().to_string();
                    let has_col_settings = cols_r.exists()
                        && !col_type.is_empty()
                        && !col_type.eq_ignore_ascii_case("None")
                        && col_type != "0";
                    let explicit_cols = split_mtext_columns_explicit(&t.content);
                    let col_contents = if explicit_cols.len() > 1 {
                        Some(explicit_cols)
                    } else if has_col_settings {
                        let col_h = cols_r.field("DefinedHeight").number(0.0);
                        let heights: Vec<f64> = cols_r
                            .field("Heights")
                            .items()
                            .iter()
                            .map(|h| h.number(0.0))
                            .filter(|&v| v > 1e-6)
                            .collect();
                        let max_count = cols_r.field("Count").number(0.0).round().max(0.0) as usize;
                        let eff_w = cols_r.field("Width").number(t.width);
                        if col_h > 1e-6 || !heights.is_empty() {
                            Some(flow_mtext_into_columns(t, eff_w, col_h, &heights, max_count))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some(cols) = col_contents.filter(|c| c.len() > 1) {
                        let raw_col_w = if cols_r.exists() {
                            cols_r.field("Width").number(0.0)
                        } else {
                            0.0
                        };
                        let col_w = if raw_col_w > 1e-6 {
                            raw_col_w
                        } else if t.width > 1e-6 {
                            t.width
                        } else {
                            let max_c = cols
                                .iter()
                                .map(|c| {
                                    crate::cad_text_projection::strip_mtext_formatting(c)
                                        .split('\n')
                                        .map(|l| l.chars().count())
                                        .max()
                                        .unwrap_or(1)
                                })
                                .max()
                                .unwrap_or(1)
                                .max(1) as f64;
                            (max_c * t.height * 0.62 * t.width_factor).max(t.height * 4.0)
                        };
                        let gutter = if cols_r.exists() && cols_r.field("Gutter").number(0.0) > 0.0 {
                            cols_r.field("Gutter").number(0.0)
                        } else {
                            t.height
                        };
                        let flow_reversed = cols_r.exists() && cols_r.field("FlowReversed").boolean(false);
                        let flow_dir = if flow_reversed { -1.0 } else { 1.0 };
                        let step = (col_w + gutter) * flow_dir;
                        let col_span_w = cols.len() as f64 * col_w + (cols.len() - 1) as f64 * gutter;
                        total_box_w_override = Some(col_span_w);
                        if flow_reversed {
                            bg_origin_offset =
                                t.x_axis * (-((cols.len() - 1) as f64) * (col_w + gutter));
                        }
                        for (ci, content) in cols.into_iter().enumerate() {
                            let mut ct = t.clone();
                            ct.content = content;
                            ct.origin = t.origin + t.x_axis * (ci as f64 * step);
                            ct.width = col_w;
                            out_texts.push(ct);
                        }
                    }
                }
                if out_texts.is_empty() {
                    out_texts.push(src.text.clone());
                }

                if src.has_background || src.has_text_frame {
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
                    let box_w = total_box_w_override.unwrap_or(if t.width > 1e-6 {
                        t.width
                    } else {
                        max_chars * t.height * 0.62 * t.width_factor
                    });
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
                    let bg_origin = t.origin + bg_origin_offset;
                    let p0 = bg_origin + t.x_axis * x0 + t.y_axis * y0;
                    let p1 = bg_origin + t.x_axis * x1 + t.y_axis * y0;
                    let p2 = bg_origin + t.x_axis * x1 + t.y_axis * y1;
                    let p3 = bg_origin + t.x_axis * x0 + t.y_axis * y1;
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
                    texts: out_texts,
                    ..Default::default()
                })
            }
            "Dimension"
            | "LinearDimension"
            | "AlignedDimension"
            | "Angular2LineDimension"
            | "Angular3PointDimension"
            | "RadialDimension"
            | "DiametricDimension"
            | "OrdinateDimension"
            | "ArcLengthDimension" => {
                Self::project_dimension_fallback(snapshot, &reader, entity_type)
            }
            "Shape" => {
                // Fallback cross + diamond marker when no SHX shape projector handles this entity.
                let basis = Self::entity_ocs_basis(&reader);
                let pos = reader.field("Position").vector(Vec3::ZERO);
                let size = reader
                    .field("Size")
                    .number(reader.field("Height").number(1.0))
                    .abs()
                    .max(1e-3);
                let width_factor = reader.field("WidthFactor").number(1.0).abs().clamp(0.1, 10.0);
                let rot = reader.field("Rotation").number(0.0).to_radians();
                let frame = basis * Affine3::rotate_z(rot);
                let half_y = size * 0.5;
                let half_x = half_y * width_factor;
                let top = pos + frame.y * half_y;
                let right = pos + frame.x * half_x;
                let bottom = pos - frame.y * half_y;
                let left = pos - frame.x * half_x;
                let cx = frame.x * (half_x * 0.6);
                let cy = frame.y * (half_y * 0.6);
                Some(CadGeometry {
                    contours: vec![
                        CadContour {
                            curves: vec![
                                Curve3::Line(LineCurve { a: top, b: right }),
                                Curve3::Line(LineCurve { a: right, b: bottom }),
                                Curve3::Line(LineCurve { a: bottom, b: left }),
                                Curve3::Line(LineCurve { a: left, b: top }),
                            ],
                            closed: true,
                            restart_linetype_at_curves: false,
                        },
                        CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - cx,
                                b: pos + cx,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        },
                        CadContour {
                            curves: vec![Curve3::Line(LineCurve {
                                a: pos - cy,
                                b: pos + cy,
                            })],
                            closed: false,
                            restart_linetype_at_curves: false,
                        },
                    ],
                    ..Default::default()
                })
            }
            _ => None,
        }
    }
}

fn split_mtext_columns_explicit(content: &str) -> Vec<String> {
    let bytes = content.as_bytes();
    let mut result = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' {
            if bytes[i + 1] == b'N' {
                result.push(content[start..i].to_string());
                start = i + 2;
                i += 2;
                continue;
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    if !result.is_empty() {
        result.push(content[start..].to_string());
    }
    result
}

fn flow_mtext_into_columns(
    t: &CadText,
    col_width: f64,
    default_height: f64,
    heights: &[f64],
    max_count: usize,
) -> Vec<String> {
    let normalized = t.content.replace("\\P", "\n");
    let line_step = (t.height * t.line_spacing.factor.max(0.25) * (5.0 / 3.0)).max(0.25);
    let mut cols: Vec<Vec<&str>> = vec![Vec::new()];
    let mut cur_h = 0.0;
    let mut col_idx = 0usize;
    for para in normalized.split('\n') {
        let plain_len = crate::cad_text_projection::strip_mtext_formatting(para)
            .chars()
            .count()
            .max(1) as f64;
        let est_w = plain_len * t.height * 0.62 * t.width_factor;
        let wrapped = if col_width > 1e-6 {
            (est_w / col_width).ceil().max(1.0)
        } else {
            1.0
        };
        let para_h = wrapped * line_step;
        let limit = heights
            .get(col_idx)
            .copied()
            .unwrap_or(if default_height > 1e-6 {
                default_height
            } else {
                f64::INFINITY
            });
        if cur_h > 1e-6 && cur_h + para_h > limit && (max_count == 0 || col_idx + 1 < max_count) {
            cols.push(Vec::new());
            col_idx += 1;
            cur_h = 0.0;
        }
        cols.last_mut().unwrap().push(para);
        cur_h += para_h;
    }
    cols.into_iter().map(|c| c.join("\\P")).collect()
}

fn emit_arrowhead(
    tip: Vec3,
    toward: Vec3,
    normal_z: Vec3,
    size: f64,
    arrow_name: &str,
    contours: &mut Vec<CadContour>,
    regions: &mut Vec<CadRegion>,
) {
    if size <= 1e-6 {
        return;
    }
    let seg = toward - tip;
    let len = seg.length();
    if len < size * 0.25 {
        return;
    }
    let dir = seg / len;
    let perp_raw = Vec3::cross(normal_z, dir);
    if perp_raw.length() <= 1e-9 {
        return;
    }
    let perp = perp_raw.normalized();
    let norm = arrow_name.trim().trim_start_matches('_').to_ascii_uppercase();
    if norm == "NONE" {
        return;
    }
    if matches!(
        norm.as_str(),
        "DOT" | "DOTSMALL" | "DOTBLANK" | "ORIGIN" | "ORIGIN2"
    ) {
        let r = if norm == "ORIGIN" || norm == "ORIGIN2" {
            size * 0.5
        } else if norm == "DOTSMALL" {
            size * 0.15
        } else {
            size * 0.25
        };
        let circle = CadContour {
            curves: vec![Curve3::Ellipse(EllipseCurve {
                center: tip,
                u: dir * r,
                v: perp * r,
                start_angle: 0.0,
                sweep: TAU,
            })],
            closed: true,
            restart_linetype_at_curves: false,
        };
        if matches!(norm.as_str(), "DOTBLANK" | "ORIGIN" | "ORIGIN2") {
            contours.push(circle);
            if norm == "ORIGIN2" {
                contours.push(CadContour {
                    curves: vec![Curve3::Ellipse(EllipseCurve {
                        center: tip,
                        u: dir * (r * 0.5),
                        v: perp * (r * 0.5),
                        start_angle: 0.0,
                        sweep: TAU,
                    })],
                    closed: true,
                    restart_linetype_at_curves: false,
                });
            }
        } else {
            regions.push(CadRegion {
                contours: vec![circle],
                fill_rule: CadFillRule::EvenOdd,
                argb: None,
                gradient: None,
            });
        }
        return;
    }
    if norm == "OBLIQUE" || norm == "ARCHTICK" {
        let half = size * 0.5;
        let diag = (dir + perp) * (half * std::f64::consts::FRAC_1_SQRT_2);
        contours.push(CadContour {
            curves: vec![Curve3::Line(LineCurve {
                a: tip - diag,
                b: tip + diag,
            })],
            closed: false,
            restart_linetype_at_curves: false,
        });
        return;
    }
    if matches!(norm.as_str(), "OPEN" | "OPEN30" | "OPEN90" | "RIGHTANGLE") {
        let hw = if norm == "OPEN90" || norm == "RIGHTANGLE" {
            size * 0.5
        } else {
            size / 6.0
        };
        let p1 = tip + dir * size + perp * hw;
        let p2 = tip + dir * size - perp * hw;
        contours.push(CadContour {
            curves: vec![
                Curve3::Line(LineCurve { a: p1, b: tip }),
                Curve3::Line(LineCurve { a: tip, b: p2 }),
            ],
            closed: false,
            restart_linetype_at_curves: false,
        });
        return;
    }
    if norm == "BOXFILLED" || norm == "BOXBLANK" {
        let hs = size * 0.5;
        let c0 = tip - dir * hs - perp * hs;
        let c1 = tip + dir * hs - perp * hs;
        let c2 = tip + dir * hs + perp * hs;
        let c3 = tip - dir * hs + perp * hs;
        let box_c = CadContour {
            curves: vec![
                Curve3::Line(LineCurve { a: c0, b: c1 }),
                Curve3::Line(LineCurve { a: c1, b: c2 }),
                Curve3::Line(LineCurve { a: c2, b: c3 }),
                Curve3::Line(LineCurve { a: c3, b: c0 }),
            ],
            closed: true,
            restart_linetype_at_curves: false,
        };
        if norm == "BOXFILLED" {
            regions.push(CadRegion {
                contours: vec![box_c],
                fill_rule: CadFillRule::EvenOdd,
                argb: None,
                gradient: None,
            });
        } else {
            contours.push(box_c);
        }
        return;
    }
    let hw = size / 6.0;
    let p1 = tip + dir * size + perp * hw;
    let p2 = tip + dir * size - perp * hw;
    let tri = CadContour {
        curves: vec![
            Curve3::Line(LineCurve { a: tip, b: p1 }),
            Curve3::Line(LineCurve { a: p1, b: p2 }),
            Curve3::Line(LineCurve { a: p2, b: tip }),
        ],
        closed: true,
        restart_linetype_at_curves: false,
    };
    if matches!(norm.as_str(), "CLOSEDBLANK" | "CLOSED" | "DATUMBLANK") {
        contours.push(tri);
    } else {
        regions.push(CadRegion {
            contours: vec![tri],
            fill_rule: CadFillRule::EvenOdd,
            argb: None,
            gradient: None,
        });
    }
}

fn map_gdt_symbol_name(name: &str) -> String {
    match name {
        "Position" => "⌖".into(),
        "Concentricity" => "◎".into(),
        "Symmetry" => "⌯".into(),
        "Parallelism" => "∥".into(),
        "Perpendicularity" => "⊥".into(),
        "Angularity" => "∠".into(),
        "Cylindricity" => "⌭".into(),
        "Flatness" => "⏥".into(),
        "Roundness" => "○".into(),
        "Straightness" => "—".into(),
        "ProfileSurface" => "⌓".into(),
        "ProfileLine" => "⌒".into(),
        "CircularRunout" => "↗".into(),
        "TotalRunout" => "⌰".into(),
        _ => name.to_string(),
    }
}

fn map_material_condition_name(name: &str) -> &'static str {
    match name {
        "Maximum" | "MaximumMaterialCondition" => "Ⓜ",
        "Least" | "LeastMaterialCondition" => "Ⓛ",
        "RegardlessOfFeatureSize" => "Ⓢ",
        _ => "",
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

    // Natural cubic B-spline with n+2 control points Q[0..n+1] and clamped knots
    // U = [0, 0, 0, 0, u_1, ..., u_{n-2}, 1, 1, 1, 1] (length n + 6).
    // Q[0] = P[0], Q[n+1] = P[n-1], and Q[1..n] satisfy a strictly diagonally dominant
    // n x n tridiagonal system solved in O(N) via a single-pass Thomas algorithm for X, Y, Z.
    let deg = 3usize;
    let num_cp = n + 2;
    let mut knots = vec![0.0_f64; num_cp + deg + 1];
    knots[(1 + deg)..((n - 1) + deg)].copy_from_slice(&u[1..(n - 1)]);
    for slot in &mut knots[num_cp..(num_cp + deg + 1)] {
        *slot = 1.0;
    }

    let mut sub = vec![0.0_f64; n];
    let mut diag = vec![0.0_f64; n];
    let mut sup = vec![0.0_f64; n];
    let mut rx = vec![0.0_f64; n];
    let mut ry = vec![0.0_f64; n];
    let mut rz = vec![0.0_f64; n];

    // Natural start condition C''(0) = 0: (u4 + u5) Q1 - u4 Q2 = u5 P0
    let u4 = knots[4];
    let u5 = knots[5];
    diag[0] = u4 + u5;
    sup[0] = -u4;
    rx[0] = u5 * pts[0].x;
    ry[0] = u5 * pts[0].y;
    rz[0] = u5 * pts[0].z;

    for i in 1..(n - 1) {
        let basis = eval_cubic_basis(i + 3, u[i], &knots);
        sub[i] = basis[0];
        diag[i] = basis[1];
        sup[i] = basis[2];
        rx[i] = pts[i].x;
        ry[i] = pts[i].y;
        rz[i] = pts[i].z;
    }

    // Natural end condition C''(1) = 0
    let d1 = 1.0 - knots[n + 1];
    let d2 = 1.0 - knots[n];
    sub[n - 1] = -d1;
    diag[n - 1] = d1 + d2;
    rx[n - 1] = d2 * pts[n - 1].x;
    ry[n - 1] = d2 * pts[n - 1].y;
    rz[n - 1] = d2 * pts[n - 1].z;

    // Single-pass Thomas forward sweep for X, Y, Z
    for i in 1..n {
        let denom = diag[i - 1];
        if denom.abs() < 1e-15 {
            return None;
        }
        let factor = sub[i] / denom;
        diag[i] -= factor * sup[i - 1];
        rx[i] -= factor * rx[i - 1];
        ry[i] -= factor * ry[i - 1];
        rz[i] -= factor * rz[i - 1];
    }
    if diag[n - 1].abs() < 1e-15 {
        return None;
    }

    // Back substitution
    let mut control_points = vec![Vec3::ZERO; num_cp];
    control_points[0] = pts[0];
    control_points[num_cp - 1] = pts[n - 1];
    let last_d = diag[n - 1];
    control_points[n] = Vec3::new(rx[n - 1] / last_d, ry[n - 1] / last_d, rz[n - 1] / last_d);
    for i in (0..(n - 1)).rev() {
        let s = sup[i];
        let next = control_points[i + 2];
        let d = diag[i];
        control_points[i + 1] = Vec3::new(
            (rx[i] - s * next.x) / d,
            (ry[i] - s * next.y) / d,
            (rz[i] - s * next.z) / d,
        );
    }

    Some(NurbsCurve {
        degree: deg,
        control_points,
        knots,
        weights: vec![1.0; num_cp],
    })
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

impl StandardEntityProjector {
    fn project_dimension_fallback(
        _snapshot: &ShadowSnapshot,
        reader: &ShadowReader<'_>,
        entity_type: &str,
    ) -> Option<CadGeometry> {
        let basis = Self::entity_ocs_basis(reader);
        let elev = reader.field("Elevation").number(0.0);
        let style = reader.field("Style");
        let scale = style.field("DimScaleOverall").number(1.0).abs().max(1e-6);
        let text_h = (style.field("TextHeight").number(2.5) * scale).max(0.1);
        let arrow_size = (style.field("ArrowSize").number(2.5) * scale).max(0.0);
        let ext_off = (style.field("ExtLineOffset").number(0.625) * scale).max(0.0);
        let ext_ext = (style.field("ExtLineExtend").number(1.25) * scale).max(0.0);
        let text_gap = (style.field("TextOffset").number(0.625) * scale).max(0.0);
        let len_prec = (style.field("LengthPrecision").number(2.0).round() as usize).clamp(0, 8);
        let ang_prec = (style.field("AngularPrecision").number(0.0).round() as usize).clamp(0, 8);
        let dim_prefix = style.field("DimPrefix").text().to_string();
        let dim_suffix = style.field("DimSuffix").text().to_string();
        let a1_raw = style.field("DimArrow1").text().to_string();
        let a2_raw = style.field("DimArrow2").text().to_string();
        let blk_raw = style.field("DimBlk").text().to_string();
        let arrow1 = if !a1_raw.trim().is_empty() { a1_raw } else { blk_raw.clone() };
        let arrow2 = if !a2_raw.trim().is_empty() { a2_raw } else { arrow1.clone() };
        let ts = style.field("TextStyle");
        let dim_font = ts.field("FontFile").text().to_string();
        let dim_fam = {
            let f = ts.field("FontFamilyName").text().to_string();
            if f.is_empty() { dim_font.clone() } else { f }
        };
        let user_text = reader.field("UserText").text().to_string();

        let to_world = |v: Vec3| -> Vec3 {
            let z = if v.z.abs() > 1e-12 { v.z } else { elev };
            basis.point(Vec3::new(v.x, v.y, z))
        };
        let format_label = |val: f64, is_angular: bool, kind_prefix: &str| -> String {
            if user_text == " " {
                return String::new();
            }
            let formatted = if is_angular {
                format!("{val:.ang_prec$}°")
            } else {
                format!("{kind_prefix}{dim_prefix}{val:.len_prec$}{dim_suffix}")
            };
            if user_text.is_empty() {
                formatted
            } else if user_text.contains("<>") {
                user_text.replace("<>", &formatted)
            } else {
                user_text.clone()
            }
        };

        let mut contours = Vec::new();
        let mut regions = Vec::new();
        let mut texts = Vec::new();
        let has_manual_text = reader.field("TextPositionManuallySet").boolean(false)
            && reader.field("TextReferencePoint").exists();
        let manual_text_pos = if has_manual_text {
            to_world(reader.field("TextReferencePoint").vector(Vec3::ZERO))
        } else {
            Vec3::ZERO
        };

        let mut push_label = |content: String, default_pos: Vec3, x_dir: Vec3| {
            if content.trim().is_empty() {
                return;
            }
            let mut ux = if x_dir.length() > 1e-9 {
                x_dir.normalized()
            } else {
                basis.x
            };
            let dot_x = Vec3::dot(ux, basis.x);
            if dot_x < -1e-6 || (dot_x.abs() <= 1e-6 && Vec3::dot(ux, basis.y) < 0.0) {
                ux = -ux;
            }
            let uy_raw = Vec3::cross(basis.z, ux);
            let uy = if uy_raw.length() > 1e-9 {
                uy_raw.normalized()
            } else {
                basis.y
            };
            let pos = if has_manual_text {
                manual_text_pos
            } else {
                default_pos + uy * (text_gap + text_h * 0.5)
            };
            texts.push(CadText {
                content,
                origin: pos,
                x_axis: ux,
                y_axis: uy,
                height: text_h,
                width_factor: 1.0,
                font: dim_font.clone(),
                font_family: dim_fam.clone(),
                alignment: "MiddleCenter".into(),
                is_mtext: true,
                multiline: true,
                ..Default::default()
            });
        };

        let push_ext_line = |out: &mut Vec<CadContour>, from: Vec3, to: Vec3| {
            let v = to - from;
            let len = v.length();
            if len <= 1e-9 {
                return;
            }
            let dir = v / len;
            let a = if len > ext_off { from + dir * ext_off } else { from };
            let b = to + dir * ext_ext;
            out.push(CadContour {
                curves: vec![Curve3::Line(LineCurve { a, b })],
                closed: false,
                restart_linetype_at_curves: false,
            });
        };

        let dim_type = if entity_type == "Dimension" {
            reader.field("DimensionType").text().to_string()
        } else {
            entity_type.to_string()
        };

        match dim_type.as_str() {
            "Linear" | "Rotated" | "LinearDimension" | "Aligned" | "AlignedDimension" => {
                let p1 = to_world(reader.field("FirstReferencePoint").vector(Vec3::ZERO));
                let p2 = to_world(reader.field("SecondReferencePoint").vector(Vec3::ZERO));
                let is_aligned = matches!(dim_type.as_str(), "Aligned" | "AlignedDimension");
                let dim_dir = if is_aligned {
                    let s = p2 - p1;
                    if s.length() > 1e-9 { s.normalized() } else { basis.x }
                } else {
                    (basis * Affine3::rotate_z(reader.field("Rotation").number(0.0).to_radians())).x
                };
                let perp_raw = Vec3::cross(basis.z, dim_dir);
                let perp = if perp_raw.length() > 1e-9 {
                    perp_raw.normalized()
                } else {
                    basis.y
                };
                let dim_ref = if reader.field("DefinitionPoint").exists() {
                    to_world(reader.field("DefinitionPoint").vector(Vec3::ZERO))
                } else {
                    (p1 + p2) * 0.5 + perp * 10.0
                };
                let d1 = p1 + perp * Vec3::dot(dim_ref - p1, perp);
                let d2 = p2 + perp * Vec3::dot(dim_ref - p2, perp);
                push_ext_line(&mut contours, p1, d1);
                push_ext_line(&mut contours, p2, d2);
                contours.push(CadContour {
                    curves: vec![Curve3::Line(LineCurve { a: d1, b: d2 })],
                    closed: false,
                    restart_linetype_at_curves: false,
                });
                emit_arrowhead(d1, d2, basis.z, arrow_size, &arrow1, &mut contours, &mut regions);
                emit_arrowhead(d2, d1, basis.z, arrow_size, &arrow2, &mut contours, &mut regions);
                let raw_meas = reader.field("Measurement").number(0.0);
                let meas = if raw_meas.abs() > 1e-9 { raw_meas.abs() } else { Vec3::distance(d1, d2) };
                push_label(format_label(meas, false, ""), (d1 + d2) * 0.5, d2 - d1);
            }
            "Radius" | "Radial" | "RadialDimension" | "Diameter" | "Diametric" | "DiametricDimension" => {
                let is_diam = matches!(dim_type.as_str(), "Diameter" | "Diametric" | "DiametricDimension");
                let p0 = to_world(reader.field("DefinitionPoint").vector(Vec3::ZERO));
                let p1 = to_world(reader.field("ArcDefinitionPoint").vector(Vec3::ZERO));
                let span = p1 - p0;
                let dist = span.length();
                if dist > 1e-9 {
                    let dir = span / dist;
                    contours.push(CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: p0, b: p1 })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                    emit_arrowhead(p1, p0, basis.z, arrow_size, &arrow1, &mut contours, &mut regions);
                    if is_diam {
                        emit_arrowhead(p0, p1, basis.z, arrow_size, &arrow2, &mut contours, &mut regions);
                    }
                    let raw_meas = reader.field("Measurement").number(0.0);
                    let meas = if raw_meas.abs() > 1e-9 { raw_meas.abs() } else { dist };
                    push_label(
                        format_label(meas, false, if is_diam { "∅" } else { "R" }),
                        (p0 + p1) * 0.5,
                        dir,
                    );
                }
            }
            "Ordinate" | "OrdinateDimension" => {
                let origin = to_world(reader.field("DefinitionPoint").vector(Vec3::ZERO));
                let feat = to_world(reader.field("FirstReferencePoint").vector(Vec3::ZERO));
                let end = to_world(reader.field("SecondReferencePoint").vector(Vec3::ZERO));
                let is_x = reader.field("OrdinateAxis").text().to_ascii_uppercase().starts_with('X');
                let dog = if is_x {
                    Vec3::new(feat.x, end.y, feat.z)
                } else {
                    Vec3::new(end.x, feat.y, feat.z)
                };
                if Vec3::distance(feat, dog) > 1e-6 && Vec3::distance(dog, end) > 1e-6 {
                    contours.push(CadContour {
                        curves: vec![
                            Curve3::Line(LineCurve { a: feat, b: dog }),
                            Curve3::Line(LineCurve { a: dog, b: end }),
                        ],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                } else {
                    contours.push(CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: feat, b: end })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                }
                let def_val = if is_x {
                    Vec3::dot(feat - origin, basis.x).abs()
                } else {
                    Vec3::dot(feat - origin, basis.y).abs()
                };
                let raw_meas = reader.field("Measurement").number(0.0);
                let meas = if raw_meas.abs() > 1e-9 { raw_meas.abs() } else { def_val };
                push_label(format_label(meas, false, ""), end, if is_x { basis.y } else { basis.x });
            }
            "Angular" | "Angular2Line" | "Angular2LineDimension" | "Angular3Point" | "Angular3PointDimension" | "ArcLength" | "ArcLengthDimension" => {
                let is_arc_len = matches!(dim_type.as_str(), "ArcLength" | "ArcLengthDimension");
                let is_2line = matches!(dim_type.as_str(), "Angular" | "Angular2Line" | "Angular2LineDimension");
                let (center, p1, p2, arc_pt) = if is_2line {
                    let l1a = to_world(reader.field("FirstReferencePoint").vector(Vec3::ZERO));
                    let l1b = to_world(reader.field("SecondReferencePoint").vector(Vec3::ZERO));
                    let l2a = to_world(reader.field("ArcDefinitionPoint").vector(Vec3::ZERO));
                    let l2b = to_world(reader.field("DefinitionPoint").vector(Vec3::ZERO));
                    let d1 = l1b - l1a;
                    let d2 = l2b - l2a;
                    let c_pt = {
                        let ax = Vec3::dot(d1, basis.x);
                        let ay = Vec3::dot(d1, basis.y);
                        let bx = Vec3::dot(d2, basis.x);
                        let by = Vec3::dot(d2, basis.y);
                        let denom = ax * by - ay * bx;
                        if denom.abs() > 1e-9 {
                            let diff = l2a - l1a;
                            let dx = Vec3::dot(diff, basis.x);
                            let dy = Vec3::dot(diff, basis.y);
                            let t = (dx * by - dy * bx) / denom;
                            l1a + d1 * t
                        } else {
                            l1a
                        }
                    };
                    let ap = if reader.field("SecondArcDefinitionPoint").exists() {
                        to_world(reader.field("SecondArcDefinitionPoint").vector(Vec3::ZERO))
                    } else if reader.field("TextReferencePoint").exists() {
                        to_world(reader.field("TextReferencePoint").vector(Vec3::ZERO))
                    } else {
                        (l1b + l2b) * 0.5
                    };
                    (c_pt, l1b, l2b, ap)
                } else {
                    let c_pt = to_world(reader.field("ArcDefinitionPoint").vector(Vec3::ZERO));
                    let r1 = to_world(reader.field("FirstReferencePoint").vector(Vec3::ZERO));
                    let r2 = to_world(reader.field("SecondReferencePoint").vector(Vec3::ZERO));
                    let ap = to_world(reader.field("DefinitionPoint").vector(Vec3::ZERO));
                    (c_pt, r1, r2, ap)
                };
                let v1 = p1 - center;
                let v2 = p2 - center;
                if v1.length() > 1e-9 && v2.length() > 1e-9 {
                    let a1 = Vec3::dot(v1, basis.y).atan2(Vec3::dot(v1, basis.x));
                    let a2 = Vec3::dot(v2, basis.y).atan2(Vec3::dot(v2, basis.x));
                    let mut sweep = (a2 - a1).rem_euclid(TAU);
                    if sweep <= 1e-6 {
                        sweep = std::f64::consts::FRAC_PI_2;
                    }
                    let arc_r = Vec3::distance(center, arc_pt).max(v1.length().max(v2.length()) * 0.5);
                    let q1 = center + basis.x * (arc_r * a1.cos()) + basis.y * (arc_r * a1.sin());
                    let q2 = center
                        + basis.x * (arc_r * (a1 + sweep).cos())
                        + basis.y * (arc_r * (a1 + sweep).sin());
                    push_ext_line(&mut contours, p1, q1);
                    push_ext_line(&mut contours, p2, q2);
                    contours.push(CadContour {
                        curves: vec![Curve3::Ellipse(EllipseCurve {
                            center,
                            u: basis.x * arc_r,
                            v: basis.y * arc_r,
                            start_angle: a1,
                            sweep,
                        })],
                        closed: false,
                        restart_linetype_at_curves: false,
                    });
                    let t1 = -basis.x * a1.sin() + basis.y * a1.cos();
                    let t2 = -basis.x * (a1 + sweep).sin() + basis.y * (a1 + sweep).cos();
                    emit_arrowhead(q1, q1 + t1 * arrow_size.max(1.0), basis.z, arrow_size, &arrow1, &mut contours, &mut regions);
                    emit_arrowhead(q2, q2 - t2 * arrow_size.max(1.0), basis.z, arrow_size, &arrow2, &mut contours, &mut regions);
                    let mid_a = a1 + sweep * 0.5;
                    let mid_pt = center + basis.x * (arc_r * mid_a.cos()) + basis.y * (arc_r * mid_a.sin());
                    let mid_tan = -basis.x * mid_a.sin() + basis.y * mid_a.cos();
                    let def_val = if is_arc_len { v1.length() * sweep } else { sweep.to_degrees() };
                    let raw_meas = reader.field("Measurement").number(0.0);
                    let meas = if raw_meas.abs() > 1e-9 { raw_meas.abs() } else { def_val };
                    push_label(
                        format_label(meas, !is_arc_len, if is_arc_len { "⌒" } else { "" }),
                        mid_pt,
                        mid_tan,
                    );
                }
            }
            _ => return None,
        }

        if contours.is_empty() && regions.is_empty() && texts.is_empty() {
            return None;
        }
        Some(CadGeometry {
            contours,
            regions,
            texts,
            ..Default::default()
        })
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tridiagonal_cubic_spline_interpolates_fit_points_accurately() {
        let fits = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 15.0, 2.0),
            Vec3::new(25.0, 5.0, -3.0),
            Vec3::new(40.0, 20.0, 4.0),
            Vec3::new(55.0, 0.0, 1.0),
        ];
        let nurbs = interpolate_cubic_spline(&fits, false).expect("cubic spline");
        assert_eq!(nurbs.degree, 3);
        assert_eq!(nurbs.control_points.len(), fits.len() + 2);
        // Check endpoints match exactly
        assert!(Vec3::distance(nurbs.evaluate(0.0), fits[0]) < 1e-6);
        assert!(Vec3::distance(nurbs.evaluate(1.0), *fits.last().unwrap()) < 1e-6);
        // Check interior fit points at their chord-length parameters (stored in knots[4..n+2])
        for (i, &fit) in fits.iter().enumerate().take(fits.len() - 1).skip(1) {
            let u = nurbs.knots[i + 3];
            let p = nurbs.evaluate(u);
            assert!(
                Vec3::distance(p, fit) < 1e-5,
                "fit point {i} mismatch: got {p:?}, expected {fit:?}"
            );
        }
    }

    #[test]
    fn fit_point_only_hatch_spline_edge_projects_interpolated_nurbs() {
        use netdxf_shadow::{ShadowObject, ShadowObjectKind, ShadowValue, Structure};
        use std::collections::{BTreeMap, BTreeSet};
        use std::sync::Arc;

        let root_id = ObjectId::new("O:Document");
        let hatch_id = ObjectId::new("H:10");

        let mut edge_fields = BTreeMap::new();
        edge_fields.insert("Kind".into(), ShadowValue::from_string("Spline"));
        edge_fields.insert("Degree".into(), ShadowValue::from_f64(3.0));
        edge_fields.insert("IsPeriodic".into(), ShadowValue::from_bool(false));
        edge_fields.insert("ControlPoints".into(), ShadowValue::sequence(Vec::new()));
        edge_fields.insert(
            "FitPoints".into(),
            ShadowValue::sequence(vec![
                ShadowValue::from_vec3(Vec3::xy(0.0, 0.0), true),
                ShadowValue::from_vec3(Vec3::xy(10.0, 12.0), true),
                ShadowValue::from_vec3(Vec3::xy(20.0, 0.0), true),
                ShadowValue::from_vec3(Vec3::xy(30.0, 10.0), true),
            ]),
        );
        let spline_edge = ShadowValue::Structure(Structure {
            type_name: "netDxf.Entities.HatchBoundaryPathEdge".into(),
            fields: edge_fields,
        });

        let mut line_fields = BTreeMap::new();
        line_fields.insert("Kind".into(), ShadowValue::from_string("Line"));
        line_fields.insert(
            "Start".into(),
            ShadowValue::from_vec3(Vec3::xy(30.0, 10.0), true),
        );
        line_fields.insert(
            "End".into(),
            ShadowValue::from_vec3(Vec3::xy(0.0, 0.0), true),
        );
        let close_edge = ShadowValue::Structure(Structure {
            type_name: "netDxf.Entities.HatchBoundaryPathEdge".into(),
            fields: line_fields,
        });

        let mut bp_fields = BTreeMap::new();
        bp_fields.insert(
            "Edges".into(),
            ShadowValue::sequence(vec![spline_edge, close_edge]),
        );
        let bp = ShadowValue::Structure(Structure {
            type_name: "netDxf.Entities.HatchBoundaryPath".into(),
            fields: bp_fields,
        });

        let mut pat_fields = BTreeMap::new();
        pat_fields.insert("Name".into(), ShadowValue::from_string("SOLID"));
        pat_fields.insert("Fill".into(), ShadowValue::from_string("SolidFill"));
        let pattern = ShadowValue::Structure(Structure {
            type_name: "netDxf.Entities.HatchPattern".into(),
            fields: pat_fields,
        });

        let mut hatch_obj = ShadowObject::new(hatch_id.clone(), "netDxf.Entities.Hatch");
        hatch_obj.kind = ShadowObjectKind::ENTITY;
        hatch_obj
            .properties
            .insert("BoundaryPaths".into(), ShadowValue::sequence(vec![bp]));
        hatch_obj.properties.insert("Pattern".into(), pattern);

        let mut doc_obj = ShadowObject::new(root_id.clone(), "netDxf.DxfDocument");
        doc_obj.kind = ShadowObjectKind::DOCUMENT;

        let mut objects = BTreeMap::new();
        objects.insert(root_id.clone(), Arc::new(doc_obj));
        objects.insert(hatch_id.clone(), Arc::new(hatch_obj));
        let mut entity_ids = BTreeSet::new();
        entity_ids.insert(hatch_id.clone());

        let snap = ShadowSnapshot::new("hatch-fit-test", 1, root_id, objects, entity_ids, Vec::new());
        let geom = StandardEntityProjector
            .project(&snap, &hatch_id)
            .expect("hatch with fit-point-only spline should project");
        assert_eq!(geom.regions.len(), 1);
        assert_eq!(geom.regions[0].contours.len(), 1);
        assert_eq!(geom.regions[0].contours[0].curves.len(), 2);
        match &geom.regions[0].contours[0].curves[0] {
            Curve3::Nurbs(nurbs) => {
                assert!(Vec3::distance(nurbs.evaluate(0.0), Vec3::xy(0.0, 0.0)) < 1e-6);
                assert!(Vec3::distance(nurbs.evaluate(1.0), Vec3::xy(30.0, 10.0)) < 1e-6);
            }
            other => panic!("expected interpolated Nurbs curve, got {other:?}"),
        }
    }
}
