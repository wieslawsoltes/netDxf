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
pub struct RenderClip {
    pub bounds: Bounds2,
    pub polygon: Vec<Vec3>,
    #[serde(default)]
    pub contours: Vec<RenderContour>,
    #[serde(default)]
    pub inverted: bool,
}

impl RenderClip {
    pub fn contours(&self) -> Vec<RenderContour> {
        if self.contours.iter().any(|c| c.points.len() >= 3) {
            self.contours.clone()
        } else if self.polygon.len() >= 3 {
            vec![RenderContour {
                points: self.polygon.clone(),
                closed: true,
            }]
        } else {
            Vec::new()
        }
    }

    /// Returns true if this clip carries any multi-contour or single-polygon geometry.
    pub fn has_polygon_geometry(&self) -> bool {
        self.contours.iter().any(|c| c.points.len() >= 3) || self.polygon.len() >= 3
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PaperViewportProjection {
    pub viewport_entity: Option<ObjectId>,
    pub transform: Affine3,
    pub model_to_paper: Affine3,
    pub paper_to_model: Affine3,
    pub scale: f64,
    pub perspective: Option<PerspectiveCamera>,
    #[serde(default)]
    pub principal_point: Option<Vec3>,
    pub clip: RenderClip,
    #[serde(default)]
    pub clip_contours: Vec<RenderClip>,
}

fn default_film_height_millimeters() -> f64 {
    24.0
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PaperSpaceOptions {
    pub include_viewport_borders: bool,
    pub respect_layer_overrides: bool,
    pub perspective: bool,
    #[serde(default)]
    pub perspective_fov: PerspectiveFieldOfView,
    #[serde(default = "default_film_height_millimeters")]
    pub film_height_millimeters: f64,
    pub maximum_viewports: usize,
    pub maximum_items: usize,
    pub maximum_candidates: usize,
    pub maximum_clip_points: usize,
    pub maximum_pattern_scales: usize,
}

impl Default for PaperSpaceOptions {
    fn default() -> Self {
        Self {
            include_viewport_borders: false,
            respect_layer_overrides: false,
            perspective: false,
            perspective_fov: PerspectiveFieldOfView::default(),
            film_height_millimeters: default_film_height_millimeters(),
            maximum_viewports: 0,
            maximum_items: 0,
            maximum_candidates: 0,
            maximum_clip_points: 0,
            maximum_pattern_scales: 0,
        }
    }
}

