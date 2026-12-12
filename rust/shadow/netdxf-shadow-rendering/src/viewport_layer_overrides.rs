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
pub struct ViewportLayerOverride {
    pub layer: String,
    pub frozen: Option<bool>,
    pub plot: Option<bool>,
    pub argb: Option<u32>,
    pub rgb: Option<u32>,
    pub linetype: Option<String>,
    pub lineweight: Option<f64>,
    pub lineweight_millimeters: Option<f64>,
    pub transparency_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ViewportLayerProfile {
    pub overrides: BTreeMap<String, ViewportLayerOverride>,
}

impl ViewportLayerOverride {
    /// Applies visual overrides (color, transparency, lineweight) to a [`RenderPaint`].
    pub fn apply_to_paint(&self, paint: &mut RenderPaint) {
        self.apply_to_paint_selective(paint, true, true, true);
    }

    /// Applies visual overrides selectively depending on whether each property is effectively `ByLayer`.
    pub fn apply_to_paint_selective(
        &self,
        paint: &mut RenderPaint,
        color_by_layer: bool,
        transparency_by_layer: bool,
        lineweight_by_layer: bool,
    ) {
        if color_by_layer {
            if let Some(argb) = self.argb {
                paint.argb = argb;
            } else if let Some(rgb) = self.rgb {
                let alpha = paint.argb & 0xFF00_0000;
                let a = if alpha == 0 { 0xFF00_0000 } else { alpha };
                paint.argb = a | (rgb & 0x00FF_FFFF);
            }
        }
        if transparency_by_layer {
            if let Some(tp) = self.transparency_percent {
                let clamped = tp.min(90) as u32;
                let alpha = ((100 - clamped) * 255 / 100) & 0xFF;
                paint.argb = (paint.argb & 0x00FF_FFFF) | (alpha << 24);
            }
        }
        if lineweight_by_layer {
            if let Some(lw) = self.lineweight_millimeters.or(self.lineweight) {
                if lw.is_finite() && lw >= 0.0 {
                    paint.lineweight = lw;
                }
            }
        }
    }
}

impl ViewportLayerProfile {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn layers(&self) -> &BTreeMap<String, ViewportLayerOverride> {
        &self.overrides
    }

    pub fn lookup(&self, layer_name: &str) -> Option<&ViewportLayerOverride> {
        if let Some(ov) = self.overrides.get(layer_name) {
            return Some(ov);
        }
        let lower = layer_name.to_ascii_lowercase();
        self.overrides
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == lower)
            .map(|(_, v)| v)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportOverrideLimits {
    pub maximum_viewports: usize,
    pub maximum_profiles: usize,
    pub maximum_overrides_per_viewport: usize,
    pub maximum_layer_entries: usize,
}

impl Default for ViewportOverrideLimits {
    fn default() -> Self {
        Self {
            maximum_viewports: 1_024,
            maximum_profiles: 1_024,
            maximum_overrides_per_viewport: 8_192,
            maximum_layer_entries: 8_192,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ViewportOverrideCatalog {
    pub document_id: String,
    pub limits: ViewportOverrideLimits,
    pub profiles: BTreeMap<ObjectId, ViewportLayerProfile>,
    pub for_plot: bool,
}

impl ViewportOverrideCatalog {
    pub fn for_plot(&self, viewport: &ObjectId) -> Option<&ViewportLayerProfile> {
        self.profiles.get(viewport)
    }

    pub fn for_viewport(&self, viewport: &ObjectId) -> Option<&ViewportLayerProfile> {
        self.profiles.get(viewport)
    }
}

