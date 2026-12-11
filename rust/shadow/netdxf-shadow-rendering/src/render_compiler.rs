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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RenderCompilerStatistics {
    pub items_compiled: usize,
    pub items_reused: usize,
    pub geometry_compilations: usize,
    pub item_hits: usize,
}

/// Compiles a [`CadScene`] into a flat backend-agnostic [`RenderScene`].
#[derive(Debug, Default)]
pub struct RenderCompiler {
    pub statistics: RenderCompilerStatistics,
}

impl RenderCompiler {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn cache_statistics(&self) -> RenderCompilerStatistics {
        self.statistics
    }

    pub fn hit_test(scene: &RenderScene, point: Vec3, tolerance: f64) -> Vec<ObjectId> {
        RenderHitTesting::hit_test(scene, point, tolerance)
    }

    pub fn compile(&mut self, scene: &CadScene, options: &RenderCompileOptions) -> RenderScene {
        let sample_opts = SamplingOptions {
            tolerance: options.curve_tolerance,
            ..Default::default()
        };
        let text_engine = ApproximateTextLayoutEngine;
        let mut items = Vec::with_capacity(scene.occurrences.len().min(options.maximum_items));
        let mut scene_bounds = Bounds2::EMPTY;
        for occ in scene.occurrences.iter().take(options.maximum_items) {
            let mut compiled =
                RenderGeometryCompiler::compile(&occ.geometry, &sample_opts, &text_engine);
            // Substitute background-mask sentinel (Wipeout / MText UseBackgroundColor) with active canvas background
            for region in &mut compiled.regions {
                if region.argb == Some(netdxf_shadow_geometry::BACKGROUND_MASK_ARGB) {
                    region.argb = Some(options.background_argb);
                }
            }
            self.statistics.geometry_compilations += 1;
            let cad_text = occ
                .geometry
                .texts
                .first()
                .filter(|t| !t.content.is_empty())
                .cloned();
            let text = cad_text.as_ref().map(|t| t.content.clone());
            let image = occ
                .geometry
                .images
                .first()
                .filter(|img| img.visible)
                .map(|img| img.file_name.clone())
                .filter(|s| !s.is_empty());
            let clips: Vec<RenderClip> = occ
                .clip_polygons
                .iter()
                .filter(|poly| poly.len() >= 3)
                .map(|poly| {
                    let mut cb = Bounds2::EMPTY;
                    for &p in poly {
                        cb = cb.include(p);
                    }
                    RenderClip {
                        bounds: cb,
                        polygon: poly.clone(),
                    }
                })
                .collect();
            let first_clip = clips.first().cloned();
            let item_bounds = if !compiled.bounds.is_empty() {
                compiled.bounds
            } else {
                occ.bounds
            };
            scene_bounds = scene_bounds.union(item_bounds);
            items.push(RenderItem {
                key: occ.key.clone(),
                entity: occ.entity.clone(),
                layer: occ.style.layer.clone(),
                source_to_world: occ.transform,
                paint: RenderPaint {
                    argb: occ.style.argb,
                    lineweight: occ.style.lineweight,
                    pattern: (!occ.style.dashes.is_empty()).then(|| StrokePattern {
                        dashes: occ.style.dashes.clone(),
                        phase: 0.0,
                    }),
                    gradient: None,
                },
                contours: compiled.contours,
                regions: compiled.regions,
                stroke_groups: compiled.strokes,
                filled: occ.geometry.filled,
                text,
                cad_text,
                text_layout: compiled.text_layout,
                image,
                bounds: item_bounds,
                clip: first_clip,
                clips,
                ..Default::default()
            });
            self.statistics.items_compiled += 1;
        }

        RenderScene {
            document_id: scene.document_id.clone(),
            revision: scene.revision,
            layout: scene.layout.clone(),
            items,
            diagnostics: Vec::new(),
            bounds: if !scene_bounds.is_empty() {
                scene_bounds
            } else {
                scene.bounds
            },
        }
    }
}

