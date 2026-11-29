use crate::{
    PaperItemProjection, PaperSpaceOptions, PaperViewportProjection, RenderClip, RenderItem,
    RenderScene,
};
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
use std::collections::BTreeSet;

/// Active paper-space viewport descriptor extracted from a [`ShadowSnapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct PaperViewport {
    pub entity: ObjectId,
    pub projection: PaperViewportProjection,
    pub back: f64,
    pub front: f64,
    pub frozen_layers: BTreeSet<String>,
}

/// Composes model-space [`RenderScene`] items into paper-space viewports while respecting
/// per-viewport frozen layers and clipping planes (`PaperSpaceCompiler.cs`).
#[derive(Debug, Default)]
pub struct PaperSpaceCompiler;

impl PaperSpaceCompiler {
    pub fn new() -> Self {
        Self
    }

    /// Reads active viewports from `snapshot` and projects `model_scene` items into `paper_scene`.
    pub fn compose(
        &self,
        snapshot: &ShadowSnapshot,
        model_scene: &RenderScene,
        paper_scene: &mut RenderScene,
        options: &PaperSpaceOptions,
    ) {
        let max_vp = if options.maximum_viewports > 0 {
            options.maximum_viewports
        } else {
            64
        };
        let max_items = if options.maximum_items > 0 {
            options.maximum_items
        } else {
            100_000
        };

        let viewports = self.read_viewports(snapshot, max_vp);
        for vp in &viewports {
            for item in &model_scene.items {
                if paper_scene.items.len() >= max_items {
                    return;
                }
                if is_frozen(snapshot, item, &vp.frozen_layers) {
                    continue;
                }
                if let Some(projected) =
                    PaperItemProjection::project(item, &vp.projection, vp.back, vp.front)
                {
                    if !projected.bounds.is_empty() {
                        paper_scene.bounds = paper_scene.bounds.union(projected.bounds);
                    }
                    paper_scene.items.push(projected);
                }
            }
        }
    }

    pub fn read_viewports(&self, snapshot: &ShadowSnapshot, max_viewports: usize) -> Vec<PaperViewport> {
        let mut out = Vec::new();
        for obj in snapshot.objects.values() {
            if out.len() >= max_viewports {
                break;
            }
            if obj.short_type() != "Viewport" {
                continue;
            }
            let r = snapshot.read(obj.id.clone());
            let stacking = r.field("Stacking").number(2.0);
            if stacking <= 1.0 {
                continue;
            }
            let center = r.field("Center").vector(Vec3::ZERO);
            let width = r.field("Width").number(0.0);
            let height = r.field("Height").number(0.0);
            if width <= 0.0 || height <= 0.0 {
                continue;
            }
            let view_height = r.field("ViewHeight").number(height).max(1e-9);
            let scale = height / view_height;
            let view_center = r.field("ViewCenter").vector(Vec3::ZERO);
            let model_to_paper = Affine3::move_by(center)
                * Affine3::scale(Vec3::new(scale, scale, scale))
                * Affine3::move_by(view_center * -1.0);
            let paper_to_model = model_to_paper.try_inverse(1e-10).unwrap_or(Affine3::IDENTITY);

            let half_w = width * 0.5;
            let half_h = height * 0.5;
            let clip_bounds = Bounds2 {
                min_x: center.x - half_w,
                min_y: center.y - half_h,
                max_x: center.x + half_w,
                max_y: center.y + half_h,
            };
            let clip_poly = vec![
                Vec3::xy(clip_bounds.min_x, clip_bounds.min_y),
                Vec3::xy(clip_bounds.max_x, clip_bounds.min_y),
                Vec3::xy(clip_bounds.max_x, clip_bounds.max_y),
                Vec3::xy(clip_bounds.min_x, clip_bounds.max_y),
            ];

            let mut frozen_layers = BTreeSet::new();
            for item in r.field("FrozenLayers").items() {
                let name = item.field("Name").text().to_string();
                if !name.is_empty() {
                    frozen_layers.insert(name.to_ascii_lowercase());
                } else {
                    let t = item.text().to_string();
                    if !t.is_empty() {
                        frozen_layers.insert(t.to_ascii_lowercase());
                    }
                }
            }

            let back = if r.field("BackClipPlane").exists() {
                r.field("BackClipPlane").number(f64::NEG_INFINITY)
            } else {
                f64::NEG_INFINITY
            };
            let front = if r.field("FrontClipPlane").exists() {
                r.field("FrontClipPlane").number(f64::INFINITY)
            } else {
                f64::INFINITY
            };

            out.push(PaperViewport {
                entity: obj.id.clone(),
                projection: PaperViewportProjection {
                    viewport_entity: Some(obj.id.clone()),
                    transform: model_to_paper,
                    model_to_paper,
                    paper_to_model,
                    scale,
                    perspective: None,
                    clip: RenderClip {
                        bounds: clip_bounds,
                        polygon: clip_poly,
                    },
                },
                back,
                front,
                frozen_layers,
            });
        }
        out
    }
}

fn is_frozen(snapshot: &ShadowSnapshot, item: &RenderItem, frozen: &BTreeSet<String>) -> bool {
    if frozen.is_empty() {
        return false;
    }
    if frozen.contains(&item.layer.to_ascii_lowercase()) {
        return true;
    }
    let mut inherited = String::from("0");
    for id in &item.insert_path {
        let mut layer = snapshot
            .read(id.clone())
            .field("Layer")
            .field("Name")
            .text()
            .to_string();
        if layer.is_empty() || layer == "0" {
            layer = inherited.clone();
        }
        if frozen.contains(&layer.to_ascii_lowercase()) {
            return true;
        }
        inherited = layer;
    }
    false
}
