use std::cmp::Ordering;

use crate::error::{DxfError, Result};
use crate::vector3::Vector3;

/// Bounded exact rational evaluation for ill-conditioned and periodic NURBS splines.
///
/// Mirrors `netDxf.Entities.PeriodicSplineExactEvaluation` (`Evaluate`, `Derivatives`,
/// `Refinement`, `Bezier`, `Trim`), using exact IEEE-754 binary64 → arbitrary-precision
/// rational conversion and single-rounded binary64 reconstruction.
pub struct PeriodicSplineExactEvaluation;

impl PeriodicSplineExactEvaluation {
    /// Maximum supported spline degree for exact rational evaluation.
    pub const MAX_DEGREE: usize = 10;
    /// Maximum limb count per big integer (65536 bytes / 4 bytes per u32 limb = 16384 limbs).
    const MAX_LIMBS: usize = 16_384;

    /// Evaluates a rational B-spline point using exact rational Algorithm A2.2 local basis recurrence.
    pub fn evaluate(
        expanded_controls: &[Vector3],
        expanded_weights: &[f64],
        knots: &[f64],
        degree: usize,
        parameter: f64,
        first_control: usize,
        allow_signed_weights: bool,
    ) -> Result<Vector3> {
        if !(1..=Self::MAX_DEGREE).contains(&degree) {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE evaluation requires degree in 1..=10.".to_string(),
            ));
        }
        if first_control + degree >= expanded_controls.len()
            || first_control + degree >= expanded_weights.len()
            || first_control + 2 * degree >= knots.len()
        {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE input slices are too short for first_control/degree."
                    .to_string(),
            ));
        }

        let u = ExactRational::from_f64(parameter)?;
        let mut local_knots = Vec::with_capacity(2 * degree + 1);
        for i in 0..=2 * degree {
            local_knots.push(ExactRational::from_f64(knots[first_control + i])?);
        }

        let mut basis = vec![ExactRational::zero(); degree + 1];
        let mut left = vec![ExactRational::zero(); degree + 1];
        let mut right = vec![ExactRational::zero(); degree + 1];
        basis[0] = ExactRational::one();

        for j in 1..=degree {
            left[j] = u.sub(&local_knots[degree + 1 - j])?;
            right[j] = local_knots[degree + j].sub(&u)?;
            let mut saved = ExactRational::zero();
            for r in 0..j {
                let divisor = right[r + 1].add(&left[j - r])?;
                if divisor.sign() <= 0 {
                    return Err(DxfError::InvalidValue(
                        "Exact periodic SPLINE evaluation requires increasing knots.".to_string(),
                    ));
                }
                let temporary = basis[r].div(&divisor)?;
                basis[r] = saved.add(&right[r + 1].mul(&temporary)?)?;
                saved = left[j - r].mul(&temporary)?;
            }
            basis[j] = saved;
        }

        let mut denominator = ExactRational::zero();
        let mut x = ExactRational::zero();
        let mut y = ExactRational::zero();
        let mut z = ExactRational::zero();

        for (i, b) in basis.iter().enumerate() {
            let w = ExactRational::from_f64(expanded_weights[first_control + i])?;
            let weighted = b.mul(&w)?;
            if !allow_signed_weights && weighted.sign() < 0 {
                return Err(DxfError::InvalidValue(
                    "Exact periodic SPLINE evaluation requires positive rational weights."
                        .to_string(),
                ));
            }
            if weighted.sign() == 0 {
                continue;
            }
            let pt = expanded_controls[first_control + i];
            denominator = denominator.add(&weighted)?;
            x = x.add(&weighted.mul(&ExactRational::from_f64(pt.x)?)?)?;
            y = y.add(&weighted.mul(&ExactRational::from_f64(pt.y)?)?)?;
            z = z.add(&weighted.mul(&ExactRational::from_f64(pt.z)?)?)?;
        }

        if denominator.sign() == 0 || (!allow_signed_weights && denominator.sign() < 0) {
            return Err(DxfError::InvalidValue(
                "The exact periodic SPLINE denominator is zero.".to_string(),
            ));
        }

        Ok(Vector3::new(
            x.div(&denominator)?.to_f64()?,
            y.div(&denominator)?.to_f64()?,
            z.div(&denominator)?.to_f64()?,
        ))
    }

    /// Evaluates exact rational derivatives `[C(u), C'(u), ..., C^(order)(u)]` at `parameter` in knot `span`.
    #[allow(clippy::too_many_arguments)]
    pub fn derivatives(
        points: &[Vector3],
        weights: &[f64],
        knots: &[f64],
        degree: usize,
        periodic: bool,
        span: usize,
        parameter: f64,
        order: usize,
    ) -> Result<Vec<Vector3>> {
        if !(1..=Self::MAX_DEGREE).contains(&degree) {
            return Err(DxfError::InvalidValue(
                "Exact SPLINE derivatives require degree in 1..=10.".to_string(),
            ));
        }
        if points.len() != weights.len() || points.is_empty() {
            return Err(DxfError::InvalidValue(
                "Control point and weight arrays must be non-empty and equal length.".to_string(),
            ));
        }
        let homogeneous_order = degree.min(order);
        let mut jet: Vec<Vec<[ExactRational; 4]>> =
            vec![vec![[ExactRational::zero(), ExactRational::zero(), ExactRational::zero(), ExactRational::zero()]; homogeneous_order + 1]; degree + 1];

        for (j, slot) in jet.iter_mut().enumerate() {
            let mut at = span
                .checked_sub(degree)
                .and_then(|v| v.checked_add(j))
                .ok_or_else(|| DxfError::InvalidValue("Invalid spline span index.".to_string()))?;
            if periodic {
                at = if at < degree {
                    points.len() - degree + at
                } else {
                    (at - degree) % points.len()
                };
            }
            if at >= points.len() {
                return Err(DxfError::InvalidValue(
                    "Control index out of range in spline derivative evaluation.".to_string(),
                ));
            }
            let w = ExactRational::from_f64(weights[at])?;
            slot[0] = [
                ExactRational::from_f64(points[at].x)?.mul(&w)?,
                ExactRational::from_f64(points[at].y)?.mul(&w)?,
                ExactRational::from_f64(points[at].z)?.mul(&w)?,
                w,
            ];
        }

        let u = ExactRational::from_f64(parameter)?;
        for level in 1..=degree {
            for j in (level..=degree).rev() {
                let i = span - degree + j;
                if i + degree + 1 - level >= knots.len() {
                    return Err(DxfError::InvalidValue(
                        "Knot index out of bounds in spline derivatives.".to_string(),
                    ));
                }
                let low = ExactRational::from_f64(knots[i])?;
                let high = ExactRational::from_f64(knots[i + degree + 1 - level])?;
                let divisor = high.sub(&low)?;
                if divisor.sign() <= 0 {
                    return Err(DxfError::InvalidValue(
                        "The selected spline span has no basis support.".to_string(),
                    ));
                }
                let slope = ExactRational::one().div(&divisor)?;
                let alpha = u.sub(&low)?.mul(&slope)?;
                let other = ExactRational::one().sub(&alpha)?;
                let k_max = level.min(homogeneous_order);
                for k in (0..=k_max).rev() {
                    #[allow(clippy::needless_range_loop)]
                    for c in 0..4 {
                        let mut value = other
                            .mul(&jet[j - 1][k][c])?
                            .add(&alpha.mul(&jet[j][k][c])?)?;
                        if k > 0 {
                            let diff = jet[j][k - 1][c].sub(&jet[j - 1][k - 1][c])?;
                            value = value.add(&slope.mul(&diff)?)?;
                        }
                        jet[j][k][c] = value;
                    }
                }
            }
        }

        let denominator = jet[degree][0][3].clone();
        if denominator.sign() == 0 {
            return Err(DxfError::InvalidValue(
                "The selected spline denominator is zero.".to_string(),
            ));
        }

        let mut quotient: Vec<[ExactRational; 3]> =
            vec![[ExactRational::zero(), ExactRational::zero(), ExactRational::zero()]; order + 1];
        let mut result = Vec::with_capacity(order + 1);
        let mut factorial = ExactRational::one();

        for k in 0..=order {
            if k > 1 {
                factorial = factorial.mul(&ExactRational::from_i64(k as i64))?;
            }
            let mut comps = [0.0f64; 3];
            for (c, out_c) in comps.iter_mut().enumerate() {
                let mut numerator = if k <= homogeneous_order {
                    jet[degree][k][c].clone()
                } else {
                    ExactRational::zero()
                };
                for i in 1..=k.min(homogeneous_order) {
                    let term = jet[degree][i][3].mul(&quotient[k - i][c])?;
                    numerator = numerator.sub(&term)?;
                }
                quotient[k][c] = numerator.div(&denominator)?;
                *out_c = factorial.mul(&quotient[k][c])?.to_f64()?;
            }
            result.push(Vector3::new(comps[0], comps[1], comps[2]));
        }

        Ok(result)
    }

    /// Performs exact rational Boehm knot insertion `times` at parameter `u` on a clamped/open NURBS curve.
    pub fn insert_knot(
        controls: &[Vector3],
        weights: &[f64],
        knots: &[f64],
        degree: usize,
        u: f64,
        times: usize,
    ) -> Result<(Vec<Vector3>, Vec<f64>, Vec<f64>)> {
        if times == 0 {
            return Ok((controls.to_vec(), weights.to_vec(), knots.to_vec()));
        }
        if !(1..=Self::MAX_DEGREE).contains(&degree) || controls.len() != weights.len() {
            return Err(DxfError::InvalidValue(
                "Invalid NURBS inputs for knot insertion.".to_string(),
            ));
        }
        let n = controls.len();
        if knots.len() != n + degree + 1 {
            return Err(DxfError::InvalidValue(
                "Knot vector length must equal controls.len() + degree + 1.".to_string(),
            ));
        }

        let u_rat = ExactRational::from_f64(u)?;
        let mut k_rat: Vec<ExactRational> = knots
            .iter()
            .map(|&v| ExactRational::from_f64(v))
            .collect::<Result<_>>()?;
        let mut pw: Vec<[ExactRational; 4]> = controls
            .iter()
            .zip(weights.iter())
            .map(|(p, &w)| {
                let wr = ExactRational::from_f64(w)?;
                Ok([
                    ExactRational::from_f64(p.x)?.mul(&wr)?,
                    ExactRational::from_f64(p.y)?.mul(&wr)?,
                    ExactRational::from_f64(p.z)?.mul(&wr)?,
                    wr,
                ])
            })
            .collect::<Result<_>>()?;

        for _ in 0..times {
            let m = pw.len();
            let span = find_knot_span(&k_rat, m, degree, &u_rat)?;
            let mut next_pw = Vec::with_capacity(m + 1);
            for i in 0..=m {
                if i <= span.saturating_sub(degree) {
                    next_pw.push(pw[i].clone());
                } else if i > span {
                    next_pw.push(pw[i - 1].clone());
                } else {
                    let denom = k_rat[i + degree].sub(&k_rat[i])?;
                    let alpha = if denom.sign() <= 0 {
                        ExactRational::zero()
                    } else {
                        u_rat.sub(&k_rat[i])?.div(&denom)?
                    };
                    let one_minus = ExactRational::one().sub(&alpha)?;
                    let mut blended = [
                        ExactRational::zero(),
                        ExactRational::zero(),
                        ExactRational::zero(),
                        ExactRational::zero(),
                    ];
                    for (c, out_c) in blended.iter_mut().enumerate() {
                        *out_c = one_minus
                            .mul(&pw[i - 1][c])?
                            .add(&alpha.mul(&pw[i][c])?)?;
                    }
                    next_pw.push(blended);
                }
            }
            k_rat.insert(span + 1, u_rat.clone());
            pw = next_pw;
        }

        let mut out_pts = Vec::with_capacity(pw.len());
        let mut out_weights = Vec::with_capacity(pw.len());
        for h in &pw {
            if h[3].sign() == 0 {
                return Err(DxfError::InvalidValue(
                    "Zero homogeneous weight produced during knot insertion.".to_string(),
                ));
            }
            out_pts.push(Vector3::new(
                h[0].div(&h[3])?.to_f64()?,
                h[1].div(&h[3])?.to_f64()?,
                h[2].div(&h[3])?.to_f64()?,
            ));
            out_weights.push(h[3].to_f64()?);
        }
        let out_knots = k_rat
            .iter()
            .map(ExactRational::to_f64)
            .collect::<Result<Vec<_>>>()?;

        Ok((out_pts, out_weights, out_knots))
    }

    /// Decomposes a clamped rational B-spline into exact rational Bezier segments `(controls, weights)`.
    pub fn decompose_to_bezier_segments(
        controls: &[Vector3],
        weights: &[f64],
        knots: &[f64],
        degree: usize,
    ) -> Result<Vec<(Vec<Vector3>, Vec<f64>)>> {
        let mut pts = controls.to_vec();
        let mut wts = weights.to_vec();
        let mut kts = knots.to_vec();

        // Collect unique interior knots with multiplicity < degree.
        let n = pts.len();
        if kts.len() != n + degree + 1 {
            return Err(DxfError::InvalidValue(
                "Invalid knot count for Bezier decomposition.".to_string(),
            ));
        }
        let u_min = kts[degree];
        let u_max = kts[n];
        let mut interior: Vec<(f64, usize)> = Vec::new();
        let mut i = degree + 1;
        while i < n {
            let val = kts[i];
            let mut mult = 1usize;
            while i + mult < n && (kts[i + mult] - val).abs() == 0.0 {
                mult += 1;
            }
            if val > u_min && val < u_max && mult < degree {
                interior.push((val, degree - mult));
            }
            i += mult;
        }

        for (u, add_count) in interior {
            let (np, nw, nk) = Self::insert_knot(&pts, &wts, &kts, degree, u, add_count)?;
            pts = np;
            wts = nw;
            kts = nk;
        }

        let num_segments = (pts.len().saturating_sub(1)) / degree;
        let mut segments = Vec::with_capacity(num_segments);
        for seg in 0..num_segments {
            let start = seg * degree;
            let end = start + degree + 1;
            if end <= pts.len() {
                segments.push((pts[start..end].to_vec(), wts[start..end].to_vec()));
            }
        }
        Ok(segments)
    }

    /// Trims a clamped rational B-spline to `[u_start, u_end]` via exact knot insertion.
    pub fn trim(
        controls: &[Vector3],
        weights: &[f64],
        knots: &[f64],
        degree: usize,
        u_start: f64,
        u_end: f64,
    ) -> Result<(Vec<Vector3>, Vec<f64>, Vec<f64>)> {
        if u_start >= u_end {
            return Err(DxfError::InvalidValue(
                "Trim start parameter must be strictly less than end parameter.".to_string(),
            ));
        }
        let n = controls.len();
        if knots.len() != n + degree + 1 {
            return Err(DxfError::InvalidValue(
                "Invalid knot vector length for spline trim.".to_string(),
            ));
        }
        let domain_min = knots[degree];
        let domain_max = knots[n];
        if u_start < domain_min || u_end > domain_max {
            return Err(DxfError::InvalidValue(
                "Trim bounds lie outside spline parameter domain.".to_string(),
            ));
        }

        let mult_start = knots.iter().filter(|&&k| k == u_start).count();
        let need_start = degree.saturating_sub(mult_start);
        let (pts1, wts1, kts1) =
            Self::insert_knot(controls, weights, knots, degree, u_start, need_start)?;

        let mult_end = kts1.iter().filter(|&&k| k == u_end).count();
        let need_end = degree.saturating_sub(mult_end);
        let (pts2, wts2, kts2) =
            Self::insert_knot(&pts1, &wts1, &kts1, degree, u_end, need_end)?;

        let first_start = kts2
            .iter()
            .position(|&k| k >= u_start)
            .ok_or_else(|| DxfError::InvalidValue("Trim start knot not found.".to_string()))?;
        let last_end = kts2
            .iter()
            .rposition(|&k| k <= u_end)
            .ok_or_else(|| DxfError::InvalidValue("Trim end knot not found.".to_string()))?;

        // Build clamped knot vector with multiplicity degree + 1 at both ends.
        let mut trimmed_knots = vec![u_start; degree + 1];
        for &k in &kts2[first_start..=last_end] {
            if k > u_start && k < u_end {
                trimmed_knots.push(k);
            }
        }
        trimmed_knots.extend(std::iter::repeat(u_end).take(degree + 1));

        let ctrl_start = first_start.saturating_sub(1).min(pts2.len());
        let needed_ctrls = trimmed_knots.len() - degree - 1;
        let ctrl_end = (ctrl_start + needed_ctrls).min(pts2.len());
        if ctrl_end - ctrl_start != needed_ctrls {
            // Fall back to span-aligned slice starting at first knot == u_start
            let span_start = kts2
                .iter()
                .enumerate()
                .filter(|(_, &k)| k <= u_start)
                .map(|(idx, _)| idx)
                .next_back()
                .unwrap_or(degree);
            let s = span_start.saturating_sub(degree);
            let e = (s + needed_ctrls).min(pts2.len());
            return Ok((pts2[s..e].to_vec(), wts2[s..e].to_vec(), trimmed_knots));
        }

        Ok((
            pts2[ctrl_start..ctrl_end].to_vec(),
            wts2[ctrl_start..ctrl_end].to_vec(),
            trimmed_knots,
        ))
    }
}

fn find_knot_span(
    knots: &[ExactRational],
    num_controls: usize,
    degree: usize,
    u: &ExactRational,
) -> Result<usize> {
    if u.cmp_val(&knots[num_controls])? != Ordering::Less {
        return Ok(num_controls - 1);
    }
    if u.cmp_val(&knots[degree])? != Ordering::Greater {
        return Ok(degree);
    }
    let mut low = degree;
    let mut high = num_controls;
    let mut mid = (low + high) / 2;
    while u.cmp_val(&knots[mid])? == Ordering::Less
        || u.cmp_val(&knots[mid + 1])? != Ordering::Less
    {
        if u.cmp_val(&knots[mid])? == Ordering::Less {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
        if high <= low + 1 {
            break;
        }
    }
    Ok(mid)
}

// ============================================================================
// Pure safe-Rust bounded BigUint + ExactRational (IEEE-754 exact conversion)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
struct BigUint {
    /// Little-endian base-2^32 limbs with no trailing zero limbs.
    limbs: Vec<u32>,
}

impl BigUint {
    fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    fn one() -> Self {
        Self { limbs: vec![1] }
    }

    fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self::zero()
        } else if v <= u64::from(u32::MAX) {
            Self {
                limbs: vec![v as u32],
            }
        } else {
            Self {
                limbs: vec![v as u32, (v >> 32) as u32],
            }
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn is_even(&self) -> bool {
        self.limbs.first().map_or(true, |l| l & 1 == 0)
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn check_budget(&self) -> Result<()> {
        if self.limbs.len() > PeriodicSplineExactEvaluation::MAX_LIMBS {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE evaluation exceeds its bounded arithmetic budget."
                    .to_string(),
            ));
        }
        Ok(())
    }

    fn bit_len(&self) -> usize {
        let Some(&top) = self.limbs.last() else {
            return 0;
        };
        (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
    }

    fn trailing_zeros(&self) -> usize {
        for (idx, &limb) in self.limbs.iter().enumerate() {
            if limb != 0 {
                return idx * 32 + limb.trailing_zeros() as usize;
            }
        }
        0
    }

    fn cmp_mag(&self, other: &Self) -> Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for (&a, &b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
            if a != b {
                return a.cmp(&b);
            }
        }
        Ordering::Equal
    }

    fn add(&self, other: &Self) -> Result<Self> {
        let len = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(len + 1);
        let mut carry = 0u64;
        for i in 0..len {
            let a = u64::from(*self.limbs.get(i).unwrap_or(&0));
            let b = u64::from(*other.limbs.get(i).unwrap_or(&0));
            let sum = a + b + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res.check_budget()?;
        Ok(res)
    }

    /// Precondition: `self >= other`.
    fn sub(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = i64::from(self.limbs[i]);
            let b = i64::from(*other.limbs.get(i).unwrap_or(&0));
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(diff as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn mul(&self, other: &Self) -> Result<Self> {
        if self.is_zero() || other.is_zero() {
            return Ok(Self::zero());
        }
        if self.limbs.len() + other.limbs.len() > PeriodicSplineExactEvaluation::MAX_LIMBS {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE evaluation exceeds its bounded arithmetic budget."
                    .to_string(),
            ));
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let prod = u64::from(a) * u64::from(b) + u64::from(out[i + j]) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            out[i + other.limbs.len()] = carry as u32;
        }
        let mut res = Self { limbs: out };
        res.trim();
        res.check_budget()?;
        Ok(res)
    }

    fn shl(&self, bits: usize) -> Result<Self> {
        if self.is_zero() || bits == 0 {
            return Ok(self.clone());
        }
        let word_shift = bits / 32;
        let bit_shift = bits % 32;
        if self.limbs.len() + word_shift + 1 > PeriodicSplineExactEvaluation::MAX_LIMBS {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE shift exceeds bounded arithmetic budget.".to_string(),
            ));
        }
        let mut out = vec![0u32; word_shift];
        let mut carry = 0u32;
        for &limb in &self.limbs {
            if bit_shift == 0 {
                out.push(limb);
            } else {
                out.push((limb << bit_shift) | carry);
                carry = limb >> (32 - bit_shift);
            }
        }
        if carry != 0 {
            out.push(carry);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res.check_budget()?;
        Ok(res)
    }

    fn shr(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let word_shift = bits / 32;
        let bit_shift = bits % 32;
        if word_shift >= self.limbs.len() {
            return Self::zero();
        }
        let mut out = Vec::with_capacity(self.limbs.len() - word_shift);
        for i in word_shift..self.limbs.len() {
            let lo = self.limbs[i] >> bit_shift;
            let hi = if bit_shift != 0 && i + 1 < self.limbs.len() {
                self.limbs[i + 1] << (32 - bit_shift)
            } else {
                0
            };
            out.push(lo | hi);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn get_bit(&self, idx: usize) -> bool {
        let word = idx / 32;
        let bit = idx % 32;
        self.limbs.get(word).is_some_and(|&w| ((w >> bit) & 1) != 0)
    }

    fn set_bit(&mut self, idx: usize) {
        let word = idx / 32;
        let bit = idx % 32;
        if self.limbs.len() <= word {
            self.limbs.resize(word + 1, 0);
        }
        self.limbs[word] |= 1u32 << bit;
    }

    fn div_rem(&self, divisor: &Self) -> Result<(Self, Self)> {
        if divisor.is_zero() {
            return Err(DxfError::InvalidValue(
                "Division by zero in exact rational spline arithmetic.".to_string(),
            ));
        }
        match self.cmp_mag(divisor) {
            Ordering::Less => return Ok((Self::zero(), self.clone())),
            Ordering::Equal => return Ok((Self::one(), Self::zero())),
            Ordering::Greater => {}
        }
        // Binary long division (exact, bounded by MAX_LIMBS).
        let n_bits = self.bit_len();
        let mut q = Self::zero();
        let mut r = Self::zero();
        for bit_idx in (0..n_bits).rev() {
            r = r.shl(1)?;
            if self.get_bit(bit_idx) {
                r.set_bit(0);
            }
            if r.cmp_mag(divisor) != Ordering::Less {
                r = r.sub(divisor);
                q.set_bit(bit_idx);
            }
        }
        q.trim();
        r.trim();
        Ok((q, r))
    }

    /// Binary GCD (Stein's algorithm) — fast and shift-based.
    fn gcd(a: &Self, b: &Self) -> Result<Self> {
        if a.is_zero() {
            return Ok(b.clone());
        }
        if b.is_zero() {
            return Ok(a.clone());
        }
        let tz_a = a.trailing_zeros();
        let tz_b = b.trailing_zeros();
        let shift = tz_a.min(tz_b);
        let mut u = a.shr(tz_a);
        let mut v = b.shr(tz_b);
        loop {
            match u.cmp_mag(&v) {
                Ordering::Equal => return u.shl(shift),
                Ordering::Greater => {
                    u = u.sub(&v);
                    let tz = u.trailing_zeros();
                    u = u.shr(tz);
                }
                Ordering::Less => {
                    v = v.sub(&u);
                    let tz = v.trailing_zeros();
                    v = v.shr(tz);
                }
            }
        }
    }

    fn to_u64(&self) -> u64 {
        let lo = u64::from(*self.limbs.first().unwrap_or(&0));
        let hi = u64::from(*self.limbs.get(1).unwrap_or(&0));
        lo | (hi << 32)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExactRational {
    neg: bool,
    num: BigUint,
    den: BigUint,
}

impl ExactRational {
    fn zero() -> Self {
        Self {
            neg: false,
            num: BigUint::zero(),
            den: BigUint::one(),
        }
    }

    fn one() -> Self {
        Self {
            neg: false,
            num: BigUint::one(),
            den: BigUint::one(),
        }
    }

    fn from_i64(v: i64) -> Self {
        if v == 0 {
            Self::zero()
        } else {
            Self {
                neg: v < 0,
                num: BigUint::from_u64(v.unsigned_abs()),
                den: BigUint::one(),
            }
        }
    }

    fn sign(&self) -> i32 {
        if self.num.is_zero() {
            0
        } else if self.neg {
            -1
        } else {
            1
        }
    }

    fn new(neg: bool, num: BigUint, den: BigUint, reduce: bool) -> Result<Self> {
        if den.is_zero() {
            return Err(DxfError::InvalidValue(
                "An exact periodic SPLINE divisor is zero.".to_string(),
            ));
        }
        if num.is_zero() {
            return Ok(Self::zero());
        }
        num.check_budget()?;
        den.check_budget()?;
        if reduce {
            let g = BigUint::gcd(&num, &den)?;
            let (n, _) = num.div_rem(&g)?;
            let (d, _) = den.div_rem(&g)?;
            Ok(Self { neg, num: n, den: d })
        } else {
            Ok(Self { neg, num, den })
        }
    }

    fn from_f64(value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(DxfError::InvalidValue(
                "Exact periodic SPLINE inputs must be finite.".to_string(),
            ));
        }
        let bits = value.to_bits();
        let neg = (bits >> 63) != 0;
        let field = ((bits >> 52) & 0x7ff) as i32;
        let mut sig = bits & 0x000f_ffff_ffff_ffff;
        if field != 0 {
            sig |= 1u64 << 52;
        }
        if sig == 0 {
            return Ok(Self::zero());
        }
        let exponent = if field == 0 { -1074 } else { field - 1075 };
        let mag = BigUint::from_u64(sig);
        if exponent >= 0 {
            Self::new(neg, mag.shl(exponent as usize)?, BigUint::one(), false)
        } else {
            // Strip common powers of 2 immediately.
            let tz = sig.trailing_zeros() as i32;
            let shift_down = (-exponent).min(tz);
            let reduced_sig = BigUint::from_u64(sig >> (shift_down as u32));
            let rem_exp = (-exponent - shift_down) as usize;
            let den = BigUint::one().shl(rem_exp)?;
            Self::new(neg, reduced_sig, den, false)
        }
    }

    fn add(&self, other: &Self) -> Result<Self> {
        if self.num.is_zero() {
            return Ok(other.clone());
        }
        if other.num.is_zero() {
            return Ok(self.clone());
        }
        let g = BigUint::gcd(&self.den, &other.den)?;
        let (left_scale, _) = other.den.div_rem(&g)?;
        let (right_scale, _) = self.den.div_rem(&g)?;
        let left = self.num.mul(&left_scale)?;
        let right = other.num.mul(&right_scale)?;
        let den = self.den.mul(&left_scale)?;
        if self.neg == other.neg {
            Self::new(self.neg, left.add(&right)?, den, true)
        } else {
            match left.cmp_mag(&right) {
                Ordering::Equal => Ok(Self::zero()),
                Ordering::Greater => Self::new(self.neg, left.sub(&right), den, true),
                Ordering::Less => Self::new(other.neg, right.sub(&left), den, true),
            }
        }
    }

    fn sub(&self, other: &Self) -> Result<Self> {
        let negated = Self {
            neg: !other.neg && !other.num.is_zero(),
            num: other.num.clone(),
            den: other.den.clone(),
        };
        self.add(&negated)
    }

    fn mul(&self, other: &Self) -> Result<Self> {
        if self.num.is_zero() || other.num.is_zero() {
            return Ok(Self::zero());
        }
        let g1 = BigUint::gcd(&self.num, &other.den)?;
        let g2 = BigUint::gcd(&other.num, &self.den)?;
        let (n1, _) = self.num.div_rem(&g1)?;
        let (n2, _) = other.num.div_rem(&g2)?;
        let (d1, _) = self.den.div_rem(&g2)?;
        let (d2, _) = other.den.div_rem(&g1)?;
        Self::new(self.neg ^ other.neg, n1.mul(&n2)?, d1.mul(&d2)?, false)
    }

    fn div(&self, other: &Self) -> Result<Self> {
        if other.num.is_zero() {
            return Err(DxfError::InvalidValue(
                "An exact periodic SPLINE divisor is zero.".to_string(),
            ));
        }
        let recip = Self {
            neg: other.neg,
            num: other.den.clone(),
            den: other.num.clone(),
        };
        self.mul(&recip)
    }

    fn cmp_val(&self, other: &Self) -> Result<Ordering> {
        let s1 = self.sign();
        let s2 = other.sign();
        if s1 != s2 {
            return Ok(s1.cmp(&s2));
        }
        if s1 == 0 {
            return Ok(Ordering::Equal);
        }
        let lhs = self.num.mul(&other.den)?;
        let rhs = other.num.mul(&self.den)?;
        let mag_ord = lhs.cmp_mag(&rhs);
        Ok(if self.neg { mag_ord.reverse() } else { mag_ord })
    }

    /// Correctly rounds this exact rational to IEEE-754 binary64 (round-to-nearest ties-to-even).
    fn to_f64(&self) -> Result<f64> {
        if self.num.is_zero() {
            return Ok(0.0);
        }
        let sign_bit = if self.neg { 1u64 << 63 } else { 0u64 };
        let mut exponent = self.num.bit_len() as i32 - self.den.bit_len() as i32;
        if exponent >= 0 {
            if self.num.cmp_mag(&self.den.shl(exponent as usize)?) == Ordering::Less {
                exponent -= 1;
            }
        } else if self.num.shl((-exponent) as usize)?.cmp_mag(&self.den) == Ordering::Less {
            exponent -= 1;
        }
        if exponent > 1023 {
            return Err(DxfError::InvalidValue(
                "The exact periodic SPLINE sample exceeds the finite binary64 range.".to_string(),
            ));
        }

        let spacing = if exponent < -1022 { -1074 } else { exponent - 52 };
        let (dividend, divisor) = if spacing < 0 {
            (self.num.shl((-spacing) as usize)?, self.den.clone())
        } else {
            (self.num.clone(), self.den.shl(spacing as usize)?)
        };
        let (mut sig_big, rem) = dividend.div_rem(&divisor)?;
        let twice_rem = rem.shl(1)?;
        let cmp = twice_rem.cmp_mag(&divisor);
        if cmp == Ordering::Greater || (cmp == Ordering::Equal && !sig_big.is_even()) {
            sig_big = sig_big.add(&BigUint::one())?;
        }

        let mut sig = sig_big.to_u64();
        if exponent < -1022 {
            return Ok(f64::from_bits(sign_bit | sig));
        }
        if sig == (1u64 << 53) {
            sig >>= 1;
            exponent += 1;
        }
        if exponent > 1023 {
            return Err(DxfError::InvalidValue(
                "The exact periodic SPLINE sample rounds outside the finite binary64 range."
                    .to_string(),
            ));
        }
        let fraction = sig - (1u64 << 52);
        let biased = ((exponent + 1023) as u64) << 52;
        Ok(f64::from_bits(sign_bit | biased | fraction))
    }
}
