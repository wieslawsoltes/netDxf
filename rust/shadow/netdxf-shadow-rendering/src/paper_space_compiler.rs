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
        self.compose_for_layout(snapshot, &paper_scene.layout.clone(), model_scene, paper_scene, options);
    }

    /// Reads active viewports belonging to `layout_name` and prepends projected `model_scene`
    /// items into `paper_scene` (so paper-space annotations draw on top of model viewports).
    pub fn compose_for_layout(
        &self,
        snapshot: &ShadowSnapshot,
        layout_name: &str,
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

        let viewports = self.read_layout_viewports(snapshot, layout_name, max_vp);
        if viewports.is_empty() {
            return;
        }
        let ps_lt_scale = snapshot.document().field("PsLtScale").boolean(false);
        let mut projected_items = Vec::new();
        for vp in &viewports {
            for item in &model_scene.items {
                if projected_items.len() + paper_scene.items.len() >= max_items {
                    break;
                }
                if is_frozen(snapshot, item, &vp.frozen_layers) {
                    continue;
                }
                if let Some(projected) = PaperItemProjection::project_with_psltscale(
                    item,
                    &vp.projection,
                    vp.back,
                    vp.front,
                    ps_lt_scale,
                ) {
                    if !projected.bounds.is_empty() {
                        paper_scene.bounds = paper_scene.bounds.union(projected.bounds);
                    }
                    projected_items.push(projected);
                }
            }
        }
        if !projected_items.is_empty() {
            let existing = std::mem::take(&mut paper_scene.items);
            projected_items.extend(existing);
            paper_scene.items = projected_items;
        }
    }

    pub fn read_viewports(&self, snapshot: &ShadowSnapshot, max_viewports: usize) -> Vec<PaperViewport> {
        self.read_layout_viewports(snapshot, "", max_viewports)
    }

    pub fn read_layout_viewports(
        &self,
        snapshot: &ShadowSnapshot,
        layout_name: &str,
        max_viewports: usize,
    ) -> Vec<PaperViewport> {
        let mut candidate_ids: Vec<ObjectId> = Vec::new();
        if !layout_name.is_empty() {
            for layout in snapshot.document().field("Layouts").items() {
                if layout.field("Name").text().eq_ignore_ascii_case(layout_name) {
                    for ent in layout.field("AssociatedBlock").field("Entities").items() {
                        if let Some(id) = ent.id() {
                            candidate_ids.push(id.clone());
                        }
                    }
                    break;
                }
            }
        }
        if candidate_ids.is_empty() && layout_name.is_empty() {
            candidate_ids.extend(snapshot.objects.keys().cloned());
        }

        let max_vp = max_viewports.max(1);
        let mut out: Vec<(f64, PaperViewport)> = Vec::new();
        for id in candidate_ids {
            if out.len() >= max_vp {
                break;
            }
            let Some(obj) = snapshot.objects.get(&id) else {
                continue;
            };
            if obj.short_type() != "Viewport" {
                continue;
            }
            let r = snapshot.read(id.clone());
            let stacking = r.field("Stacking").number(2.0);
            let vp_id = r.field("Id").number(2.0);
            if stacking <= 1.0 || vp_id <= 1.0 {
                continue;
            }
            // ViewportStatusFlags::Off = 131072 (0x20000)
            let status = r.field("Status").number(0.0) as i32;
            if (status & 131_072) != 0 {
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
            let view_target = r.field("ViewTarget").vector(Vec3::ZERO);
            let raw_dir = r.field("ViewDirection").vector(Vec3::UNIT_Z);
            let view_dir = if raw_dir.length() > 1e-12 {
                raw_dir.normalized()
            } else {
                Vec3::UNIT_Z
            };
            let twist_rad = r.field("TwistAngle").number(0.0).to_radians();
            let cam_basis = Affine3::object_coordinates(view_dir) * Affine3::rotate_z(-twist_rad);
            let world_to_view = cam_basis.try_inverse(1e-10).unwrap_or(Affine3::IDENTITY)
                * Affine3::move_by(-view_target);
            let model_to_paper = Affine3::move_by(center)
                * Affine3::scale(Vec3::new(scale, scale, scale))
                * Affine3::move_by(-view_center)
                * world_to_view;
            let paper_to_model = model_to_paper.try_inverse(1e-10).unwrap_or(Affine3::IDENTITY);

            let half_w = width * 0.5;
            let half_h = height * 0.5;
            let mut clip_bounds = Bounds2 {
                min_x: center.x - half_w,
                min_y: center.y - half_h,
                max_x: center.x + half_w,
                max_y: center.y + half_h,
            };
            let mut clip_poly = vec![
                Vec3::xy(clip_bounds.min_x, clip_bounds.min_y),
                Vec3::xy(clip_bounds.max_x, clip_bounds.min_y),
                Vec3::xy(clip_bounds.max_x, clip_bounds.max_y),
                Vec3::xy(clip_bounds.min_x, clip_bounds.max_y),
            ];

            // Non-rectangular polygonal ClippingBoundary support (NonRectangularClipping = 65536)
            if let Some(clip_ent_id) = r.field("ClippingBoundary").id() {
                if let Some(poly) = project_clipping_boundary_polygon(snapshot, clip_ent_id) {
                    if poly.len() >= 3 {
                        let mut cb = Bounds2::EMPTY;
                        for &p in &poly {
                            cb = cb.include(p);
                        }
                        if !cb.is_empty() {
                            clip_bounds = cb;
                            clip_poly = poly;
                        }
                    }
                }
            }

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

            // Gate depth clip planes strictly on ViewportStatusFlags (FrontClipping = 2, BackClipping = 4)
            let back = if (status & 4) != 0 && r.field("BackClipPlane").exists() {
                r.field("BackClipPlane").number(f64::NEG_INFINITY)
            } else {
                f64::NEG_INFINITY
            };
            let front = if (status & 2) != 0 && r.field("FrontClipPlane").exists() {
                r.field("FrontClipPlane").number(f64::INFINITY)
            } else {
                f64::INFINITY
            };

            out.push((
                stacking,
                PaperViewport {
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
                            inverted: false,
                        },
                    },
                    back,
                    front,
                    frozen_layers,
                },
            ));
        }
        // Sort viewports by Stacking descending (matches DXF viewport draw order)
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().map(|(_, vp)| vp).collect()
    }
}

fn project_clipping_boundary_polygon(
    snapshot: &ShadowSnapshot,
    clip_id: &ObjectId,
) -> Option<Vec<Vec3>> {
    use netdxf_shadow_geometry::{CurveSampler, IEntityProjector, SamplingOptions, StandardEntityProjector};
    let geom = StandardEntityProjector.project(snapshot, clip_id)?;
    let opts = SamplingOptions {
        tolerance: 0.1,
        ..Default::default()
    };
    let mut pts = Vec::new();
    for contour in geom
        .contours
        .iter()
        .chain(geom.regions.iter().flat_map(|r| r.contours.iter()))
    {
        for cv in &contour.curves {
            for (i, p) in CurveSampler::sample(cv, &opts).into_iter().enumerate() {
                if i == 0 && !pts.is_empty() {
                    continue;
                }
                pts.push(p);
            }
        }
        if pts.len() >= 3 {
            return Some(pts);
        }
    }
    None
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
        let layer_field = snapshot.read(id.clone()).field("Layer");
        let mut layer = layer_field.field("Name").text().to_string();
        if layer.is_empty() {
            layer = layer_field.text().to_string();
        }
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
