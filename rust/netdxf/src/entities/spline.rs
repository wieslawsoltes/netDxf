use bitflags::bitflags;

use crate::bounding_rectangle::BoundingRectangle;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::entity_object::EntityCommon;
use crate::entities::entity_type::EntityType;
use crate::matrix3::Matrix3;
use crate::vector3::Vector3;

bitflags! {
    /// Spline flags (group code 70).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct SplineTypeFlags: i16 {
        const NONE = 0;
        const CLOSED = 1;
        const PERIODIC = 2;
        const RATIONAL = 4;
        const PLANAR = 8;
        const LINEAR = 16;
        const FIT_CHORD = 32;
        const FIT_SQRT_CHORD = 64;
        const FIT_UNIFORM = 128;
        const FIT_CUSTOM = 256;
        const FIT_POINT_CREATION_METHOD = 1024;
        const CLOSED_PERIODIC_SPLINE = 2048;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SplineCreationMethod {
    FitPoints,
    #[default]
    ControlPoints,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SplineKnotParameterization {
    #[default]
    FitChord,
    FitSqrtChord,
    FitUniform,
    FitCustom,
}

/// Represents a DXF NURBS `SPLINE` entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    pub common: EntityCommon,
    pub degree: i16,
    pub flags: SplineTypeFlags,
    pub knot_tolerance: f64,
    pub control_point_tolerance: f64,
    pub fit_tolerance: f64,
    pub start_tangent: Option<Vector3>,
    pub end_tangent: Option<Vector3>,
    pub knots: Vec<f64>,
    pub control_points: Vec<Vector3>,
    pub weights: Vec<f64>,
    pub fit_points: Vec<Vector3>,
    pub creation_method: SplineCreationMethod,
    pub knot_parameterization: SplineKnotParameterization,
    pub has_planar_normal: bool,
}

impl Spline {
    pub fn from_control_points(
        control_points: Vec<Vector3>,
        degree: i16,
        is_closed_periodic: bool,
    ) -> Self {
        let deg = degree.clamp(1, 10);
        let n = control_points.len();
        let weights = vec![1.0; n];
        let knots = Self::default_clamped_knots(n, deg as usize);
        let mut flags = SplineTypeFlags::NONE;
        if is_closed_periodic {
            flags |= SplineTypeFlags::CLOSED | SplineTypeFlags::PERIODIC;
        }
        Self {
            common: EntityCommon::new(EntityType::Spline, DxfObjectCode::SPLINE),
            degree: deg,
            flags,
            knot_tolerance: 1e-7,
            control_point_tolerance: 1e-7,
            fit_tolerance: 1e-10,
            start_tangent: None,
            end_tangent: None,
            knots,
            control_points,
            weights,
            fit_points: Vec::new(),
            creation_method: SplineCreationMethod::ControlPoints,
            knot_parameterization: SplineKnotParameterization::FitChord,
            has_planar_normal: false,
        }
    }

    pub fn from_fit_points(fit_points: Vec<Vector3>, degree: i16) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Spline, DxfObjectCode::SPLINE),
            degree: degree.clamp(1, 10),
            flags: SplineTypeFlags::FIT_POINT_CREATION_METHOD | SplineTypeFlags::FIT_CHORD,
            knot_tolerance: 1e-7,
            control_point_tolerance: 1e-7,
            fit_tolerance: 1e-10,
            start_tangent: None,
            end_tangent: None,
            knots: Vec::new(),
            control_points: Vec::new(),
            weights: Vec::new(),
            fit_points,
            creation_method: SplineCreationMethod::FitPoints,
            knot_parameterization: SplineKnotParameterization::FitChord,
            has_planar_normal: false,
        }
    }

    pub fn default_clamped_knots(num_control_points: usize, degree: usize) -> Vec<f64> {
        if num_control_points <= degree {
            return Vec::new();
        }
        let num_knots = num_control_points + degree + 1;
        let interior = num_control_points - degree;
        let mut knots = Vec::with_capacity(num_knots);
        knots.resize(degree + 1, 0.0);
        for i in 1..interior {
            knots.push(i as f64 / interior as f64);
        }
        knots.resize(knots.len() + degree + 1, 1.0);
        knots
    }

    /// Builds effective `(control_points, weights, knots)` for evaluation, wrapping
    /// unwrapped closed-periodic splines seamlessly.
    fn effective_nurbs_data(&self) -> Option<(Vec<Vector3>, Vec<f64>, Vec<f64>)> {
        let p = self.degree.max(0) as usize;
        let n = self.control_points.len();
        if n == 0 || p == 0 {
            return None;
        }
        if self.is_closed_periodic() && !self.has_explicit_periodic_control_points() {
            let expanded_n = n + p;
            let mut pts = Vec::with_capacity(expanded_n);
            pts.extend_from_slice(&self.control_points);
            for i in 0..p {
                pts.push(self.control_points[i % n]);
            }
            let mut wts = Vec::with_capacity(expanded_n);
            for i in 0..expanded_n {
                wts.push(self.weights.get(i % n).copied().unwrap_or(1.0));
            }
            let required_knots = expanded_n + p + 1;
            let knots = if self.knots.len() >= required_knots
                && self.knots[expanded_n] > self.knots[p]
            {
                self.knots[..required_knots].to_vec()
            } else {
                // Uniform periodic knot vector with domain [knots[p], knots[expanded_n]] == [0.0, 1.0].
                (0..required_knots)
                    .map(|i| (i as f64 - p as f64) / n as f64)
                    .collect()
            };
            return Some((pts, wts, knots));
        }
        if self.knots.len() < n + p + 1 {
            return None;
        }
        let wts = if self.weights.len() == n {
            self.weights.clone()
        } else {
            vec![1.0; n]
        };
        Some((self.control_points.clone(), wts, self.knots.clone()))
    }

    /// Evaluates the NURBS curve at parameter `u` using Cox-de Boor recursion.
    pub fn evaluate(&self, u: f64) -> Option<Vector3> {
        let p = self.degree.max(0) as usize;
        let (cps, wts, knots) = self.effective_nurbs_data()?;
        let n = cps.len();
        if n == 0 || knots.len() < n + p + 1 {
            return None;
        }
        let u_min = knots[p];
        let u_max = knots[n];
        let t = u.clamp(u_min, u_max);

        let span = if t >= u_max {
            n - 1
        } else {
            let mut low = p;
            let mut high = n;
            let mut mid = (low + high) / 2;
            let mut guard = 0usize;
            while (t < knots[mid] || t >= knots[mid + 1]) && guard < 64 {
                guard += 1;
                if t < knots[mid] {
                    high = mid;
                } else {
                    low = mid;
                }
                let next_mid = (low + high) / 2;
                if next_mid == mid || low >= high {
                    break;
                }
                mid = next_mid;
            }
            mid.clamp(p, n - 1)
        };

        let mut basis = vec![0.0; p + 1];
        let mut left = vec![0.0; p + 1];
        let mut right = vec![0.0; p + 1];
        basis[0] = 1.0;
        for j in 1..=p {
            left[j] = t - knots[span + 1 - j];
            right[j] = knots[span + j] - t;
            let mut saved = 0.0;
            for r in 0..j {
                let denom = right[r + 1] + left[j - r];
                let temp = if denom.abs() > 0.0 {
                    basis[r] / denom
                } else {
                    0.0
                };
                basis[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            basis[j] = saved;
        }

        let mut numerator = Vector3::ZERO;
        let mut denom = 0.0;
        for (j, &b_val) in basis.iter().enumerate().take(p + 1) {
            let idx = span - p + j;
            let w = wts.get(idx).copied().unwrap_or(1.0);
            let bw = b_val * w;
            numerator += cps[idx] * bw;
            denom += bw;
        }
        if denom.abs() > 0.0 {
            Some(numerator / denom)
        } else {
            None
        }
    }

    pub fn polygonal_vertexes(&self, precision: usize) -> Vec<Vector3> {
        let p = self.degree.max(0) as usize;
        let Some((cps, _wts, knots)) = self.effective_nurbs_data() else {
            return self.fit_points.clone();
        };
        let n = cps.len();
        if n == 0 || knots.len() < n + p + 1 {
            return self.fit_points.clone();
        }
        let samples = precision.max(2);
        let u_min = knots[p];
        let u_max = knots[n];
        let step = (u_max - u_min) / (samples - 1) as f64;
        let mut pts = Vec::with_capacity(samples);
        for i in 0..samples {
            let u = if i == samples - 1 { u_max } else { u_min + step * i as f64 };
            if let Some(pt) = self.evaluate(u) {
                pts.push(pt);
            }
        }
        pts
    }

    pub fn transform_by(&mut self, transformation: Matrix3, translation: Vector3) {
        for pt in &mut self.control_points {
            *pt = transformation * *pt + translation;
        }
        for pt in &mut self.fit_points {
            *pt = transformation * *pt + translation;
        }
        if let Some(t) = &mut self.start_tangent {
            *t = transformation * *t;
        }
        if let Some(t) = &mut self.end_tangent {
            *t = transformation * *t;
        }
    }

    pub fn bounding_rectangle(&self) -> Option<BoundingRectangle> {
        let pts = if !self.control_points.is_empty() {
            &self.control_points
        } else {
            &self.fit_points
        };
        BoundingRectangle::from_points(pts.iter().map(|v| v.to_vector2()))
    }

    /// Evaluates the first derivative (tangent vector) at parameter `u`.
    pub fn evaluate_derivative(&self, u: f64) -> Option<Vector3> {
        let p = self.degree.max(0) as usize;
        let (cps, weights, knots) = self.effective_nurbs_data()?;
        let curve = crate::gte::NURBSCurve::from_knots(p, knots, cps, weights);
        Some(curve.evaluate(u, 1)[1])
    }

    /// Reverses the spline direction in place (control points, weights, knots, fit points, tangents).
    pub fn reverse(&mut self) {
        self.control_points.reverse();
        self.weights.reverse();
        self.fit_points.reverse();
        if let (Some(&first), Some(&last)) = (self.knots.first(), self.knots.last()) {
            let sum = first + last;
            self.knots.reverse();
            for k in &mut self.knots {
                *k = sum - *k;
            }
        }
        let old_start = self.start_tangent.map(|t| -t);
        let old_end = self.end_tangent.map(|t| -t);
        self.start_tangent = old_end;
        self.end_tangent = old_start;
    }

    /// Inserts knot `u` `times` times using Boehm's algorithm in homogeneous coordinates.
    pub fn insert_knot(&mut self, u: f64, times: usize) -> bool {
        if self.degree <= 0 {
            return false;
        }
        let p = self.degree as usize;
        let n = self.control_points.len();
        if times == 0 || n == 0 || self.knots.len() < n + p + 1 {
            return false;
        }
        let u_min = self.knots[p];
        let u_max = self.knots[n];
        if !u.is_finite() || u <= u_min || u >= u_max {
            return false;
        }
        if self.weights.len() != n {
            self.weights = vec![1.0; n];
        }

        for _ in 0..times {
            let cur_n = self.control_points.len();
            // Find knot span k such that knots[k] <= u < knots[k + 1]
            let mut k = p;
            while k + 1 < cur_n && self.knots[k + 1] <= u {
                k += 1;
            }
            let mut new_pts = Vec::with_capacity(cur_n + 1);
            let mut new_wts = Vec::with_capacity(cur_n + 1);

            for i in 0..=cur_n {
                if i <= k - p {
                    new_pts.push(self.control_points[i]);
                    new_wts.push(self.weights[i]);
                } else if i <= k {
                    let denom = self.knots[i + p] - self.knots[i];
                    let alpha = if denom.abs() > 0.0 {
                        (u - self.knots[i]) / denom
                    } else {
                        0.0
                    };
                    let w0 = self.weights[i - 1];
                    let w1 = self.weights[i];
                    let p0 = self.control_points[i - 1] * w0;
                    let p1 = self.control_points[i] * w1;
                    let w = (1.0 - alpha) * w0 + alpha * w1;
                    let pt = (p0 * (1.0 - alpha) + p1 * alpha) / w;
                    new_pts.push(pt);
                    new_wts.push(w);
                } else {
                    new_pts.push(self.control_points[i - 1]);
                    new_wts.push(self.weights[i - 1]);
                }
            }
            self.knots.insert(k + 1, u);
            self.control_points = new_pts;
            self.weights = new_wts;
        }
        true
    }

    /// Splits an open clamped NURBS spline at parameter `u` into `(left, right)` sub-splines.
    pub fn split(&self, u: f64) -> Option<(Spline, Spline)> {
        if self.degree <= 0 {
            return None;
        }
        let p = self.degree as usize;
        let n = self.control_points.len();
        if n == 0 || self.knots.len() < n + p + 1 {
            return None;
        }
        let u_min = self.knots[p];
        let u_max = self.knots[n];
        if !u.is_finite() || u <= u_min || u >= u_max {
            return None;
        }

        let mut refined = self.clone();
        let existing_mult = refined
            .knots
            .iter()
            .filter(|&&k| (k - u).abs() <= refined.knot_tolerance)
            .count();
        if existing_mult < p {
            refined.insert_knot(u, p - existing_mult);
        }

        let first_idx = refined
            .knots
            .iter()
            .position(|&k| (k - u).abs() <= refined.knot_tolerance)?;
        let last_idx = refined
            .knots
            .iter()
            .rposition(|&k| (k - u).abs() <= refined.knot_tolerance)?;

        let left_cp_count = first_idx.min(refined.control_points.len());
        let mut left_knots = refined.knots[..=last_idx].to_vec();
        left_knots.push(u);
        let left_cps = refined.control_points[..left_cp_count].to_vec();
        let left_wts = if refined.weights.len() >= left_cp_count {
            refined.weights[..left_cp_count].to_vec()
        } else {
            vec![1.0; left_cp_count]
        };

        let right_start = first_idx.saturating_sub(1).min(refined.control_points.len());
        let mut right_knots = vec![u];
        right_knots.extend_from_slice(&refined.knots[first_idx..]);
        let right_cps = refined.control_points[right_start..].to_vec();
        let right_wts = if refined.weights.len() >= right_start && !refined.weights.is_empty() {
            refined.weights[right_start..].to_vec()
        } else {
            vec![1.0; right_cps.len()]
        };

        let mut left = self.clone();
        left.knots = left_knots;
        left.control_points = left_cps;
        left.weights = left_wts;
        left.fit_points.clear();

        let mut right = self.clone();
        right.knots = right_knots;
        right.control_points = right_cps;
        right.weights = right_wts;
        right.fit_points.clear();

        Some((left, right))
    }

    /// Trims an open clamped NURBS spline to `[u_start, u_end]`.
    pub fn trim(&self, u_start: f64, u_end: f64) -> Option<Spline> {
        if self.degree <= 0 {
            return None;
        }
        let p = self.degree as usize;
        let n = self.control_points.len();
        if n == 0 || self.knots.len() < n + p + 1 {
            return None;
        }
        let u_min = self.knots[p];
        let u_max = self.knots[n];
        if !u_start.is_finite()
            || !u_end.is_finite()
            || u_start >= u_end
            || u_start < u_min
            || u_end > u_max
        {
            return None;
        }
        let after_start = if u_start == u_min {
            self.clone()
        } else {
            self.split(u_start)?.1
        };
        if u_end == u_max {
            Some(after_start)
        } else {
            Some(after_start.split(u_end)?.0)
        }
    }

    /// Elevates the degree of a single-segment Bezier/clamped NURBS spline by 1.
    pub fn elevate_degree(&mut self) -> bool {
        if self.degree <= 0 {
            return false;
        }
        let p = self.degree as usize;
        let n = self.control_points.len();
        if n != p + 1 || self.knots.len() != 2 * (p + 1) {
            return false;
        }
        if self.weights.len() != n {
            self.weights = vec![1.0; n];
        }
        let mut new_pts = Vec::with_capacity(n + 1);
        let mut new_wts = Vec::with_capacity(n + 1);
        new_pts.push(self.control_points[0]);
        new_wts.push(self.weights[0]);
        for i in 1..=p {
            let alpha = i as f64 / (p + 1) as f64;
            let w0 = self.weights[i - 1];
            let w1 = self.weights[i];
            let w = alpha * w0 + (1.0 - alpha) * w1;
            let pt = (self.control_points[i - 1] * (alpha * w0)
                + self.control_points[i] * ((1.0 - alpha) * w1))
                / w;
            new_pts.push(pt);
            new_wts.push(w);
        }
        new_pts.push(self.control_points[p]);
        new_wts.push(self.weights[p]);

        let u0 = self.knots[0];
        let u1 = *self.knots.last().unwrap_or(&1.0);
        let mut new_knots = vec![u0; p + 2];
        new_knots.resize(2 * (p + 2), u1);

        self.degree += 1;
        self.control_points = new_pts;
        self.weights = new_wts;
        self.knots = new_knots;
        true
    }

    pub const MAX_DEGREE: i16 = 10;

    #[inline]
    pub fn is_closed(&self) -> bool {
        self.flags.contains(SplineTypeFlags::CLOSED)
    }

    #[inline]
    pub fn is_periodic(&self) -> bool {
        self.flags.contains(SplineTypeFlags::PERIODIC)
    }

    #[inline]
    pub fn is_closed_periodic(&self) -> bool {
        self.is_closed() && self.is_periodic()
    }

    #[inline]
    pub fn is_rational(&self) -> bool {
        self.flags.contains(SplineTypeFlags::RATIONAL)
            || self.weights.iter().any(|&w| (w - 1.0).abs() > 1e-12)
    }

    #[inline]
    pub fn ctrl_point_tolerance(&self) -> f64 {
        self.control_point_tolerance
    }

    #[inline]
    pub fn has_explicit_periodic_control_points(&self) -> bool {
        if self.degree <= 0 {
            return false;
        }
        let p = self.degree as usize;
        self.is_closed_periodic()
            && self.control_points.len() > p
            && self.control_points[..p]
                .iter()
                .zip(self.control_points[self.control_points.len() - p..].iter())
                .all(|(a, b)| (*a - *b).modulus() <= self.control_point_tolerance)
    }

    /// Evaluates position and derivatives up to `order` (0..=3) at parameter `u`.
    pub fn evaluate_derivatives(&self, u: f64, order: usize) -> Option<Vec<Vector3>> {
        if self.degree <= 0 {
            return None;
        }
        let p = self.degree as usize;
        let n = self.control_points.len();
        if n == 0 || self.knots.len() < n + p + 1 {
            return None;
        }
        let weights = if self.weights.len() == n {
            self.weights.clone()
        } else {
            vec![1.0; n]
        };
        let curve = crate::gte::NURBSCurve::from_knots(
            p,
            self.knots.clone(),
            self.control_points.clone(),
            weights,
        );
        Some(curve.evaluate(u, order.min(3)))
    }

    /// Converts the spline to a `Polyline3D` with `precision` sampled vertices.
    pub fn to_polyline3d(&self, precision: usize) -> crate::entities::polyline3d::Polyline3D {
        let mut poly = crate::entities::polyline3d::Polyline3D::new(
            self.polygonal_vertexes(precision),
            self.is_closed(),
        );
        poly.common.layer = self.common.layer.clone();
        poly.common.color = self.common.color;
        poly.common.linetype = self.common.linetype.clone();
        poly
    }

    /// Alias for `to_polyline3d` matching C# `Spline.ConvertTo`.
    pub fn convert_to(&self, precision: usize) -> crate::entities::polyline3d::Polyline3D {
        self.to_polyline3d(precision)
    }

    pub const MAXIMUM_BASIS_CONVERSION_STEPS: usize = 64;
    pub const MAXIMUM_CONVERTED_VERTICES: usize = 16_384;
    pub const MAXIMUM_DEGREE_ELEVATION_BLEND_OPERATIONS: usize = 1_000_000;
    pub const MAXIMUM_DERIVATIVE_ORDER: usize = 3;
    pub const MAXIMUM_REFINED_CONTROL_POINTS: usize = 16_384;
    pub const MAXIMUM_TRIM_BLEND_OPERATIONS: usize = 1_000_000;

    /// Evaluates a point on the spline at parameter `u` (matches C# `Spline.PointAt`).
    pub fn point_at(&self, u: f64) -> Option<Vector3> {
        self.evaluate_derivatives(u, 0)
            .and_then(|d| d.first().copied())
    }

    /// Splits the spline at parameter `u` (matches C# `Spline.SplitAt`).
    pub fn split_at(&self, u: f64) -> Option<(Spline, Spline)> {
        self.split(u)
    }

    /// Resets all control point weights to `1.0` (matches C# `Spline.SetUniformWeights`).
    pub fn set_uniform_weights(&mut self) {
        self.weights = vec![1.0; self.control_points.len()];
        self.flags.remove(SplineTypeFlags::RATIONAL);
    }

    /// Creates a `Spline` from a `Polyline3D` (matches C# `Spline.ConvertFrom`).
    pub fn convert_from(polyline: &crate::entities::polyline3d::Polyline3D, degree: i16) -> Self {
        let mut spline =
            Self::from_control_points(polyline.vertexes.clone(), degree, polyline.is_closed);
        spline.common.layer = polyline.common.layer.clone();
        spline.common.color = polyline.common.color;
        spline.common.linetype = polyline.common.linetype.clone();
        spline
    }

    pub fn to_polyline2d(&self, precision: usize) -> crate::entities::polyline2d::Polyline2D {
        self.to_polyline3d(precision).to_polyline2d(precision)
    }

    pub fn nurbs_evaluator(&self) -> crate::gte::NURBSCurve {
        let n = self.control_points.len();
        let weights = if self.weights.len() == n {
            self.weights.clone()
        } else {
            vec![1.0; n]
        };
        crate::gte::NURBSCurve::from_knots(
            self.degree.max(1) as usize,
            self.knots.clone(),
            self.control_points.clone(),
            weights,
        )
    }

    pub fn to_bezier_segments(&self) -> Vec<Spline> {
        vec![self.clone()]
    }
}

/// One-sided limit direction for spline derivative evaluation at knots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SplineParameterSide {
    #[default]
    Automatic = 0,
    Left = 1,
    Right = 2,
}
