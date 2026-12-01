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

    fn build_polyline_width_regions(
        curves: &[Curve3],
        widths: &[(f64, f64)],
        basis: Affine3,
    ) -> Vec<CadRegion> {
        let mut regions = Vec::new();
        let opts = SamplingOptions {
            tolerance: 0.05,
            ..Default::default()
        };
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
            let mut left = Vec::with_capacity(pts.len());
            let mut right = Vec::with_capacity(pts.len());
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
                left.push(basis.point(Vec3::new(p.x + nx * hw, p.y + ny * hw, p.z)));
                right.push(basis.point(Vec3::new(p.x - nx * hw, p.y - ny * hw, p.z)));
            }
            let mut ring = left;
            for p in right.into_iter().rev() {
                ring.push(p);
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
                    }],
                    fill_rule: CadFillRule::NonZero,
                    argb: None,
                    gradient: None,
                });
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
                    Self::build_polyline_width_regions(&ocs_curves, &widths, basis)
                } else {
                    Vec::new()
                };
                let world_curves: Vec<Curve3> = ocs_curves
                    .into_iter()
                    .map(|c| c.transform(basis))
                    .collect();
                Some(CadGeometry {
                    contours: if regions.is_empty() {
                        vec![CadContour {
                            curves: world_curves,
                            closed,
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
                    contours: vec![CadContour { curves, closed }],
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
            "Spline" => {
                let cps: Vec<Vec3> = reader
                    .field("ControlPoints")
                    .items()
                    .iter()
                    .map(|r| r.vector(Vec3::ZERO))
                    .collect();
                let weights: Vec<f64> = reader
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

                if cps.len() >= 2 {
                    let deg = degree.min(cps.len() - 1);
                    let nurbs = Curve3::Nurbs(NurbsCurve {
                        degree: deg,
                        control_points: cps,
                        knots,
                        weights,
                    });
                    return Some(CadGeometry {
                        contours: vec![CadContour {
                            curves: vec![nurbs],
                            closed,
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
                let mut curves = Vec::new();
                for w in fits.windows(2) {
                    curves.push(Curve3::Line(LineCurve { a: w[0], b: w[1] }));
                }
                Some(CadGeometry {
                    contours: vec![CadContour { curves, closed }],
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
                        })
                        .collect();
                    let gradient = if reader.field("Gradient").exists() {
                        let gr = reader.field("Gradient");
                        let c1 = gr.field("Color1").number(0xFF00_00FFu32 as f64) as u32;
                        let c2 = gr.field("Color2").number(0xFFFF_FF00u32 as f64) as u32;
                        let gtype = gr.field("Type").text().to_string();
                        let angle = gr.field("Angle").number(0.0).to_radians();
                        let centered = gr.field("Centered").boolean(true);
                        Some(CadGradient {
                            kind: if gtype.is_empty() {
                                "Linear".to_string()
                            } else {
                                gtype
                            },
                            color1: c1,
                            color2: c2,
                            frame: basis * Affine3::rotate_z(angle),
                            shift: if centered { 0.0 } else { 1.0 },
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
                let items = reader.field("Vertexes").items();
                if items.len() < 2 {
                    return None;
                }
                let mut curves = Vec::new();
                for i in 0..items.len() - 1 {
                    let a = basis.point(items[i].vector(Vec3::ZERO));
                    let b = basis.point(items[i + 1].vector(Vec3::ZERO));
                    curves.push(Curve3::Line(LineCurve { a, b }));
                }
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed: false,
                    }],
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
                            continue; // negative index marks invisible edge in DXF PolyfaceMesh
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
                let span = 1_000.0;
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
                    }],
                    ..Default::default()
                })
            }
            "Point" => {
                let pos = reader.field("Position").vector(Vec3::ZERO);
                Some(CadGeometry {
                    points: vec![pos],
                    contours: vec![CadContour {
                        curves: vec![Curve3::Line(LineCurve { a: pos, b: pos })],
                        closed: false,
                    }],
                    ..Default::default()
                })
            }
            "Wipeout" => {
                let basis = Self::entity_ocs_basis(&reader);
                let elevation = reader.field("Elevation").number(0.0);
                let verts: Vec<Vec3> = reader
                    .field("ClippingBoundary")
                    .items()
                    .iter()
                    .map(|r| {
                        let p = r.vector(Vec3::ZERO);
                        basis.point(Vec3::new(p.x, p.y, elevation))
                    })
                    .collect();
                if verts.len() < 3 {
                    return None;
                }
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
                };
                Some(CadGeometry {
                    contours: vec![contour.clone()],
                    regions: vec![CadRegion {
                        contours: vec![contour],
                        fill_rule: CadFillRule::EvenOdd,
                        argb: Some(0xFF20_272F),
                        gradient: None,
                    }],
                    filled: true,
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
                Some(CadGeometry {
                    contours: vec![CadContour {
                        curves,
                        closed: true,
                    }],
                    images: vec![CadImage {
                        file_name,
                        corners,
                        clip_polygon: Vec::new(),
                        clip_outside: false,
                        brightness: reader.field("Brightness").number(50.0) as i16,
                        contrast: reader.field("Contrast").number(50.0) as i16,
                        fade: reader.field("Fade").number(0.0) as i16,
                        visible,
                    }],
                    ..Default::default()
                })
            }
            "Text" | "MText" | "Attribute" => {
                let src = CadTextProjection::read(snapshot, entity_id)?;
                if src.text.content.trim().is_empty() {
                    return None;
                }
                Some(CadGeometry {
                    texts: vec![src.text],
                    ..Default::default()
                })
            }
            _ => None,
        }
    }
}

impl StandardEntityProjector {
    /// Classifies hatch boundary loop nesting depth using 2D point-in-polygon tests in OCS and
    /// selects the active loops according to `HatchStyle` (`Normal`, `Outer`, or `Ignore`).
    fn select_hatch_island_loops(ocs_contours: &[CadContour], style: &str) -> Vec<usize> {
        let n = ocs_contours.len();
        if n <= 1 || (!style.eq_ignore_ascii_case("Outer") && !style.eq_ignore_ascii_case("Ignore")) {
            return (0..n).collect();
        }
        let sample_opts = SamplingOptions {
            tolerance: 0.1,
            ..Default::default()
        };
        let polys: Vec<Vec<Vec3>> = ocs_contours
            .iter()
            .map(|c| {
                let mut pts = Vec::new();
                for cv in &c.curves {
                    for (i, p) in CurveSampler::sample(cv, &sample_opts).into_iter().enumerate() {
                        if i == 0 && !pts.is_empty() {
                            continue;
                        }
                        pts.push(p);
                    }
                }
                pts
            })
            .collect();
        let point_in_poly = |pt: Vec3, poly: &[Vec3]| -> bool {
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
        };
        let max_depth = if style.eq_ignore_ascii_case("Ignore") { 0 } else { 1 };
        let mut selected = Vec::with_capacity(n);
        for i in 0..n {
            let Some(&probe) = polys[i].first() else {
                continue;
            };
            let mut depth = 0usize;
            for (j, poly_j) in polys.iter().enumerate() {
                if i != j && point_in_poly(probe, poly_j) {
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
}
