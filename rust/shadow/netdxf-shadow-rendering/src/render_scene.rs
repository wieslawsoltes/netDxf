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
pub struct RenderContour {
    pub points: Vec<Vec3>,
    pub closed: bool,
}

impl RenderContour {
    pub fn pattern_breaks(&self) -> &[usize] {
        &[]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderRegion {
    pub contours: Vec<RenderContour>,
    pub fill_rule: CadFillRule,
    pub argb: Option<u32>,
    pub gradient: Option<CadGradient>,
    #[serde(default)]
    pub is_background_mask: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderStrokeGroup {
    pub contours: Vec<RenderContour>,
    pub argb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RenderItem {
    pub key: String,
    pub entity: ObjectId,
    pub layer: String,
    pub insert_path: Vec<ObjectId>,
    pub paint: RenderPaint,
    pub contours: Vec<RenderContour>,
    pub strokes: Vec<RenderContour>,
    pub regions: Vec<RenderRegion>,
    pub stroke_groups: Vec<RenderStrokeGroup>,
    pub filled: bool,
    pub is_presentation_only: bool,
    pub bounds: Bounds2,
    pub clip: Option<RenderClip>,
    pub clips: Vec<RenderClip>,
    pub image: Option<String>,
    #[serde(default)]
    pub cad_image: Option<netdxf_shadow_geometry::CadImage>,
    pub image_clip: Option<RenderClip>,
    pub style: Option<String>,
    pub text: Option<String>,
    pub cad_text: Option<netdxf_shadow_geometry::CadText>,
    pub text_clip: Option<RenderClip>,
    pub text_layout: Option<RichTextLayoutResult>,
    pub source_to_world: Affine3,
    pub pattern_to_world: Affine3,
    pub projection: Option<String>,
}

static NEXT_RENDER_SCENE_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

/// Returns a globally unique monotonic generation id for each compiled [`RenderScene`].
pub fn next_render_scene_generation() -> u64 {
    NEXT_RENDER_SCENE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RenderScene {
    pub document_id: String,
    pub revision: i64,
    pub layout: String,
    pub items: Vec<RenderItem>,
    pub diagnostics: Vec<String>,
    pub bounds: Bounds2,
    /// Monotonic compile generation distinguishing scenes that share `(document_id, revision, layout)`
    /// after projection/scale/font/REGEN recompilation without a snapshot edit.
    #[serde(skip)]
    pub scene_generation: u64,
}

impl PartialEq for RenderScene {
    fn eq(&self, other: &Self) -> bool {
        self.document_id == other.document_id
            && self.revision == other.revision
            && self.layout == other.layout
            && self.items == other.items
            && self.diagnostics == other.diagnostics
            && self.bounds == other.bounds
    }
}

impl RenderScene {
    pub fn index(&self) -> usize {
        self.items.len()
    }

    /// Builds a 2D AABB BVH [`SpatialIndex`](netdxf_shadow_geometry::SpatialIndex) over all
    /// render items with non-empty bounds for fast viewport culling and pick-box queries.
    pub fn spatial_index(&self) -> netdxf_shadow_geometry::SpatialIndex {
        netdxf_shadow_geometry::SpatialIndex::from_bounds(
            self.items
                .iter()
                .enumerate()
                .filter(|(_, item)| !item.bounds.is_empty())
                .map(|(i, item)| (item.bounds, i)),
        )
    }

    /// Queries indices of render items whose bounds intersect `region` via BVH acceleration.
    pub fn query_bounds(&self, region: Bounds2) -> Vec<usize> {
        if self.items.is_empty() || region.is_empty() {
            return Vec::new();
        }
        self.spatial_index().query_bounds(region)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderCompileOptions {
    pub curve_tolerance: f64,
    pub tolerance: f64,
    pub maximum_items: usize,
    pub background_argb: u32,
    pub layout: Option<String>,
    pub root_block: Option<String>,
    pub root_entities: Vec<ObjectId>,
    pub include_paper_viewports: bool,
    pub paper_space: bool,
    pub linetype_scale: f64,
    pub linetype_alignment: bool,
    pub model_annotation: Option<ModelAnnotationContext>,
    pub viewport_overrides: BTreeMap<String, ViewportLayerOverride>,
}

impl Default for RenderCompileOptions {
    fn default() -> Self {
        Self {
            curve_tolerance: 0.05,
            tolerance: 0.05,
            maximum_items: 1_000_000,
            background_argb: 0xFF18_1A1F,
            layout: None,
            root_block: None,
            root_entities: Vec::new(),
            include_paper_viewports: true,
            paper_space: false,
            linetype_scale: 1.0,
            linetype_alignment: true,
            model_annotation: None,
            viewport_overrides: BTreeMap::new(),
        }
    }
}
