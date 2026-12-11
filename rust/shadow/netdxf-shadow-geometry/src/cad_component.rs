#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CadStyleSource {
    #[default]
    Explicit,
    ByLayer,
    ByBlock,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadComponentStyle {
    pub value: CadStyle,
    pub color: CadStyleSource,
    pub lineweight: CadStyleSource,
    pub linetype: CadStyleSource,
    pub alpha: Option<u8>,
    pub dashes: Vec<f64>,
    pub dash_scale: f64,
    pub inherit_layer: bool,
}

impl CadComponentStyle {
    pub fn resolve(&self, parent: &CadStyle) -> CadStyle {
        let mut out = self.value.clone();
        if self.inherit_layer && (out.layer.is_empty() || out.layer == "0") {
            out.layer = parent.layer.clone();
        }
        if matches!(self.color, CadStyleSource::ByBlock)
            || (self.inherit_layer && matches!(self.color, CadStyleSource::ByLayer))
        {
            out.argb = parent.argb;
        }
        if let Some(a) = self.alpha {
            out.argb = ((a as u32) << 24) | (out.argb & 0x00FF_FFFF);
        }
        if matches!(self.lineweight, CadStyleSource::ByBlock)
            || (self.inherit_layer && matches!(self.lineweight, CadStyleSource::ByLayer))
        {
            out.lineweight = parent.lineweight;
        }
        if matches!(self.linetype, CadStyleSource::ByBlock)
            || (self.inherit_layer && matches!(self.linetype, CadStyleSource::ByLayer))
        {
            let scale = if self.dash_scale.is_finite() && self.dash_scale > 1e-6 {
                self.dash_scale
            } else {
                1.0
            };
            out.dashes = parent.dashes.iter().map(|&d| d * scale).collect();
            out.linetype = parent.linetype.as_ref().map(|lt| lt.multiply_scale(scale));
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadComponent {
    pub key: String,
    pub geometry: CadGeometry,
    pub style: Option<CadComponentStyle>,
}

