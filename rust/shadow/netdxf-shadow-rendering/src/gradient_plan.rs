#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadFillRule, CadGradient, CadScene, CurveSampler, SamplingOptions};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GradientPlan {
    pub kind: String,
    pub color1: u32,
    pub color2: u32,
    pub colors: Vec<u32>,
    pub positions: Vec<f64>,
    pub start: Vec3,
    pub end: Vec3,
    pub shift: f64,
    pub radial: bool,
    pub radius: f64,
}

impl GradientPlan {
    pub fn create(start: Vec3, end: Vec3, color1: u32, color2: u32) -> Self {
        Self {
            kind: "Linear".into(),
            color1,
            color2,
            colors: vec![color1, color2],
            positions: vec![0.0, 1.0],
            start,
            end,
            shift: 0.0,
            radial: false,
            radius: Vec3::distance(start, end),
        }
    }

    /// Deterministic display mapping for CAD gradient fills matching C# `GradientPlan.Create`.
    pub fn from_cad_gradient(gradient: &CadGradient, alpha: u8) -> Self {
        let apply_alpha = |color: u32| -> u32 {
            let a = (((color >> 24) * u32::from(alpha) + 127) / 255).min(255);
            (color & 0x00FF_FFFF) | (a << 24)
        };
        let mut a = apply_alpha(gradient.color1);
        let mut b = apply_alpha(gradient.color2);
        let raw_kind = gradient.kind.as_str();
        let kind = if let Some(rest) = raw_kind.strip_prefix("Inv") {
            std::mem::swap(&mut a, &mut b);
            rest
        } else if let Some(rest) = raw_kind.strip_prefix("INV") {
            std::mem::swap(&mut a, &mut b);
            rest
        } else {
            raw_kind
        };
        let shift = if gradient.shift.is_finite() {
            gradient.shift.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match kind.to_ascii_lowercase().as_str() {
            "cylinder" => Self {
                kind: gradient.kind.clone(),
                color1: a,
                color2: b,
                colors: vec![a, b, a],
                positions: vec![0.0, 0.5, 1.0],
                start: Vec3::xy(-shift * 0.5, 0.0),
                end: Vec3::xy(1.0 - shift * 0.5, 0.0),
                shift,
                radial: false,
                radius: 0.0,
            },
            "spherical" => Self {
                kind: gradient.kind.clone(),
                color1: a,
                color2: b,
                colors: vec![b, a],
                positions: vec![0.0, 1.0],
                start: Vec3::xy(0.5 * (1.0 - shift), 0.5),
                end: Vec3::ZERO,
                shift,
                radial: true,
                radius: 0.5,
            },
            "hemispherical" => Self {
                kind: gradient.kind.clone(),
                color1: a,
                color2: b,
                colors: vec![b, a],
                positions: vec![0.0, 1.0],
                start: Vec3::xy(-shift * 0.5, 0.5),
                end: Vec3::ZERO,
                shift,
                radial: true,
                radius: 1.0,
            },
            "curved" => Self {
                kind: gradient.kind.clone(),
                color1: a,
                color2: b,
                colors: vec![b, a],
                positions: vec![0.0, 1.0],
                start: Vec3::xy(-shift * 0.5, 0.0),
                end: Vec3::ZERO,
                shift,
                radial: true,
                radius: std::f64::consts::SQRT_2,
            },
            _ => Self {
                kind: gradient.kind.clone(),
                color1: a,
                color2: b,
                colors: vec![a, b],
                positions: vec![0.0, 1.0],
                start: Vec3::xy(-shift * 0.5, 0.0),
                end: Vec3::xy(1.0 - shift * 0.5, 0.0),
                shift,
                radial: false,
                radius: 0.0,
            },
        }
    }
}

