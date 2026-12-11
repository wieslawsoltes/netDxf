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
        self.compile_with_text_engine(scene, options, &ApproximateTextLayoutEngine)
    }

    pub fn compile_with_text_engine(
        &mut self,
        scene: &CadScene,
        options: &RenderCompileOptions,
        text_engine: &dyn ITextLayoutEngine,
    ) -> RenderScene {
        let sample_opts = SamplingOptions {
            tolerance: options.curve_tolerance,
            ..Default::default()
        };
        let mut items = Vec::with_capacity(scene.occurrences.len().min(options.maximum_items));
        let mut scene_bounds = Bounds2::EMPTY;
        for occ in scene.occurrences.iter().take(options.maximum_items) {
            if items.len() >= options.maximum_items {
                break;
            }
            let mut compiled =
                RenderGeometryCompiler::compile(&occ.geometry, &sample_opts, text_engine);
            // Substitute background-mask sentinel (Wipeout / MText UseBackgroundColor) with active canvas background
            for region in &mut compiled.regions {
                if region.argb == Some(netdxf_shadow_geometry::BACKGROUND_MASK_ARGB) {
                    region.argb = Some(options.background_argb);
                    region.is_background_mask = true;
                }
            }
            self.statistics.geometry_compilations += 1;
            let first_text_idx = occ
                .geometry
                .texts
                .iter()
                .position(|t| !t.content.is_empty());
            let cad_text = first_text_idx.map(|i| occ.geometry.texts[i].clone());
            let first_layout = first_text_idx
                .and_then(|i| compiled.text_layouts.get(i).and_then(|l| l.clone()))
                .or_else(|| compiled.text_layout.clone());
            let text = cad_text.as_ref().map(|t| t.content.clone());
            let cad_image = occ
                .geometry
                .images
                .first()
                .filter(|img| img.visible)
                .cloned();
            let image = cad_image
                .as_ref()
                .map(|img| img.file_name.clone())
                .filter(|s| !s.is_empty());
            let clips: Vec<RenderClip> = occ
                .clip_polygons
                .iter()
                .enumerate()
                .filter(|(_, poly)| poly.len() >= 3)
                .map(|(idx, poly)| {
                    let mut cb = Bounds2::EMPTY;
                    for &p in poly {
                        cb = cb.include(p);
                    }
                    RenderClip {
                        bounds: cb,
                        polygon: poly.clone(),
                        inverted: occ.clip_inversions.get(idx).copied().unwrap_or(false),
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
            let base_paint = RenderPaint {
                argb: occ.style.argb,
                lineweight: occ.style.lineweight,
                pattern: (!occ.style.dashes.is_empty()).then(|| StrokePattern {
                    dashes: occ.style.dashes.clone(),
                    phase: 0.0,
                }),
                gradient: None,
            };
            items.push(RenderItem {
                key: occ.key.clone(),
                entity: occ.entity.clone(),
                layer: occ.style.layer.clone(),
                insert_path: occ.insert_path.clone(),
                source_to_world: occ.transform,
                paint: base_paint.clone(),
                contours: compiled.contours,
                regions: compiled.regions,
                stroke_groups: compiled.strokes,
                filled: occ.geometry.filled,
                text,
                cad_text,
                text_layout: first_layout,
                image,
                cad_image,
                bounds: item_bounds,
                clip: first_clip.clone(),
                clips: clips.clone(),
                ..Default::default()
            });
            self.statistics.items_compiled += 1;

            // Emit sibling RenderItems for multi-text geometries (Tolerance cells, StoredTable cells, etc.)
            if let Some(first_idx) = first_text_idx {
                for (t_idx, extra_text) in occ.geometry.texts.iter().enumerate() {
                    if t_idx == first_idx || extra_text.content.is_empty() {
                        continue;
                    }
                    if items.len() >= options.maximum_items {
                        break;
                    }
                    let extra_layout = compiled
                        .text_layouts
                        .get(t_idx)
                        .and_then(|l| l.clone());
                    let mut tb = Bounds2::EMPTY;
                    if let Some(ref lay) = extra_layout {
                        if !lay.bounds.is_empty() {
                            let b = lay.bounds;
                            for x in [b.min_x, b.max_x] {
                                for y in [b.min_y, b.max_y] {
                                    tb = tb.include(
                                        extra_text.origin + extra_text.x_axis * x + extra_text.y_axis * y,
                                    );
                                }
                            }
                        }
                    }
                    if tb.is_empty() {
                        tb = Bounds2::EMPTY.include(extra_text.origin);
                    }
                    scene_bounds = scene_bounds.union(tb);
                    items.push(RenderItem {
                        key: format!("{}/text/{t_idx}", occ.key),
                        entity: occ.entity.clone(),
                        layer: occ.style.layer.clone(),
                        insert_path: occ.insert_path.clone(),
                        source_to_world: occ.transform,
                        paint: RenderPaint {
                            argb: base_paint.argb,
                            lineweight: base_paint.lineweight,
                            pattern: None,
                            gradient: None,
                        },
                        text: Some(extra_text.content.clone()),
                        cad_text: Some(extra_text.clone()),
                        text_layout: extra_layout,
                        bounds: tb,
                        clip: first_clip.clone(),
                        clips: clips.clone(),
                        ..Default::default()
                    });
                    self.statistics.items_compiled += 1;
                }
            }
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

