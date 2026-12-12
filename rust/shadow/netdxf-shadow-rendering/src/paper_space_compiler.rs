use crate::{
    PaperItemProjection, PaperSpaceOptions, PaperViewportProjection, PerspectiveCamera,
    PerspectiveItemProjection, PerspectiveOptions, RenderClip, RenderItem, RenderScene,
    StrokePattern, ViewportLayerOverride, ViewportLayerProfile, ViewportOverrideCatalog,
};
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
use std::collections::{BTreeMap, BTreeSet};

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
        self.compose_with_overrides(
            snapshot,
            layout_name,
            model_scene,
            paper_scene,
            options,
            None,
            &BTreeMap::new(),
        );
    }

    /// Composes model-space items into paper-space viewports with full perspective projection
    /// and per-viewport layer overrides (`ViewportOverrideCatalog` and fallback layer map).
    #[allow(clippy::too_many_arguments)]
    pub fn compose_with_overrides(
        &self,
        snapshot: &ShadowSnapshot,
        layout_name: &str,
        model_scene: &RenderScene,
        paper_scene: &mut RenderScene,
        options: &PaperSpaceOptions,
        catalog: Option<&ViewportOverrideCatalog>,
        layer_overrides: &BTreeMap<String, ViewportLayerOverride>,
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
        let ps_lt_field = snapshot.document().field("PsLtScale");
        let ps_lt_scale = if ps_lt_field.exists() {
            ps_lt_field.boolean(ps_lt_field.number(1.0) != 0.0)
        } else {
            true
        };
        let for_plot = catalog.is_some_and(|c| c.for_plot);
        let fallback_profile = if layer_overrides.is_empty() {
            None
        } else {
            Some(ViewportLayerProfile {
                overrides: layer_overrides.clone(),
            })
        };

        // Hoist non-plotting layers once if plotting
        let mut non_plot_layers: BTreeSet<String> = BTreeSet::new();
        if for_plot {
            for layer in snapshot.document().field("Layers").items() {
                if !layer.field("Plot").boolean(true) {
                    let name = layer.field("Name").text().to_ascii_lowercase();
                    if !name.is_empty() {
                        non_plot_layers.insert(name);
                    }
                }
            }
        }

        // Cache linetype dash lookups across all viewports and items
        let mut linetype_dashes_cache: std::collections::HashMap<String, Option<Vec<f64>>> =
            std::collections::HashMap::new();

        let mut projected_items = Vec::new();
        for vp in &viewports {
            let vp_profile = if options.respect_layer_overrides
                || catalog.is_some()
                || fallback_profile.is_some()
            {
                catalog
                    .and_then(|c| c.for_viewport(&vp.entity))
                    .or(fallback_profile.as_ref())
            } else {
                None
            };

            // Apply viewport-local thaw/freeze and plot overrides to a local frozen set
            let mut effective_frozen = vp.frozen_layers.clone();
            if for_plot {
                effective_frozen.extend(non_plot_layers.iter().cloned());
            }
            if let Some(profile) = vp_profile {
                for (layer_name, ov) in profile.layers() {
                    let key = if ov.layer.is_empty() {
                        layer_name.to_ascii_lowercase()
                    } else {
                        ov.layer.to_ascii_lowercase()
                    };
                    match ov.frozen {
                        Some(true) => {
                            effective_frozen.insert(key.clone());
                        }
                        Some(false) => {
                            effective_frozen.remove(&key);
                        }
                        None => {}
                    }
                    if for_plot {
                        match ov.plot {
                            Some(false) => {
                                effective_frozen.insert(key.clone());
                            }
                            Some(true) => {
                                if ov.frozen != Some(true) && !vp.frozen_layers.contains(&key) {
                                    effective_frozen.remove(&key);
                                }
                            }
                            None => {}
                        }
                    }
                    if let Some(ref lt_name) = ov.linetype {
                        let lt_key = lt_name.to_ascii_lowercase();
                        linetype_dashes_cache
                            .entry(lt_key)
                            .or_insert_with(|| lookup_linetype_dashes(snapshot, lt_name));
                    }
                }
            }

            for item in &model_scene.items {
                if projected_items.len() + paper_scene.items.len() >= max_items {
                    break;
                }
                if is_frozen(snapshot, item, &effective_frozen) {
                    continue;
                }

                // Apply per-viewport visual overrides (color, lineweight, transparency, linetype)
                // ONLY when the entity's effective source property is ByLayer.
                let mut overridden_buf: Option<RenderItem> = None;
                if let Some(profile) = vp_profile {
                    if let Some(ov) = profile.lookup(&item.layer) {
                        let by_layer = resolve_item_by_layer_flags(snapshot, item);
                        let mut cloned = item.clone();
                        ov.apply_to_paint_selective(
                            &mut cloned.paint,
                            by_layer.color,
                            by_layer.transparency,
                            by_layer.lineweight,
                        );
                        if by_layer.linetype {
                            if let Some(ref lt_name) = ov.linetype {
                                let lt_key = lt_name.to_ascii_lowercase();
                                if let Some(Some(dashes)) = linetype_dashes_cache.get(&lt_key) {
                                    cloned.paint.pattern = if dashes.is_empty() {
                                        None
                                    } else {
                                        Some(StrokePattern {
                                            dashes: dashes.clone(),
                                            phase: 0.0,
                                        })
                                    };
                                }
                            }
                        }
                        overridden_buf = Some(cloned);
                    }
                }
                let src_item = overridden_buf.as_ref().unwrap_or(item);

                let projected_opt = if vp.projection.perspective.is_some() {
                    PerspectiveItemProjection::project(
                        src_item,
                        &vp.projection,
                        vp.back,
                        vp.front,
                        ps_lt_scale,
                    )
                } else {
                    PaperItemProjection::project_with_psltscale(
                        src_item,
                        &vp.projection,
                        vp.back,
                        vp.front,
                        ps_lt_scale,
                    )
                };

                if let Some(projected) = projected_opt {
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
            let mut view_height = r.field("ViewHeight").number(height).max(1e-9);
            let is_perspective = (status & 1) != 0;
            let raw_dir = r.field("ViewDirection").vector(Vec3::UNIT_Z);
            let raw_dir_len = raw_dir.length();
            let view_dir = if raw_dir_len > 1e-12 {
                raw_dir / raw_dir_len
            } else {
                Vec3::UNIT_Z
            };
            let eye_dist = if raw_dir_len > 1e-6 {
                raw_dir_len
            } else {
                view_height.max(1.0)
            };
            if is_perspective {
                let lens = r.field("LensLength").number(0.0);
                if lens > 1e-6 && lens.is_finite() {
                    let lens_h = eye_dist * (24.0 / lens);
                    if lens_h > 1e-9 && lens_h.is_finite() {
                        view_height = lens_h;
                    }
                }
            }
            let scale = height / view_height;
            let view_center = r.field("ViewCenter").vector(Vec3::ZERO);
            let view_target = r.field("ViewTarget").vector(Vec3::ZERO);
            let twist_rad = r.field("TwistAngle").number(0.0).to_radians();
            let cam_basis = Affine3::object_coordinates(view_dir) * Affine3::rotate_z(-twist_rad);
            let world_to_view = cam_basis.try_inverse(1e-10).unwrap_or(Affine3::IDENTITY)
                * Affine3::move_by(-view_target);
            // Keep Z unscaled (world units along view direction) so back/front clip planes and
            // perspective homogeneous depth W = 1 - z / eye_dist operate in exact model depth.
            let model_to_paper = Affine3::move_by(Vec3::new(
                center.x - view_center.x * scale,
                center.y - view_center.y * scale,
                0.0,
            )) * Affine3::scale(Vec3::new(scale, scale, 1.0))
                * world_to_view;
            let paper_to_model = model_to_paper.try_inverse(1e-10).unwrap_or(Affine3::IDENTITY);

            let perspective = if is_perspective {
                let fov_deg = (2.0 * (view_height / (2.0 * eye_dist)).atan())
                    .to_degrees()
                    .clamp(1.0, 175.0);
                Some(PerspectiveCamera {
                    eye: view_target + view_dir * eye_dist,
                    target: view_target,
                    up: cam_basis.y,
                    options: PerspectiveOptions {
                        fov_degrees: fov_deg,
                        near_plane: (eye_dist * 0.01).max(1e-4),
                        far_plane: (eye_dist * 1000.0).max(100_000.0),
                        ..Default::default()
                    },
                })
            } else {
                None
            };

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

            // Non-rectangular polygonal ClippingBoundary support strictly gated on
            // ViewportStatusFlags::NonRectangularClipping (65536) when Status is present.
            let has_non_rect_clip = (status & 65_536) != 0 || !r.field("Status").exists();
            if has_non_rect_clip {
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

            // Gate depth clip planes strictly on ViewportStatusFlags:
            // FrontClipping = 2, BackClipping = 4, FrontClipNotAtEye = 16
            let back = if (status & 4) != 0 && r.field("BackClipPlane").exists() {
                r.field("BackClipPlane").number(f64::NEG_INFINITY)
            } else {
                f64::NEG_INFINITY
            };
            let front = if (status & 2) != 0 {
                if (status & 16) != 0 && r.field("FrontClipPlane").exists() {
                    r.field("FrontClipPlane").number(f64::INFINITY)
                } else {
                    eye_dist
                }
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
                        perspective,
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

struct ItemByLayerFlags {
    color: bool,
    transparency: bool,
    lineweight: bool,
    linetype: bool,
}

fn resolve_item_by_layer_flags(snapshot: &ShadowSnapshot, item: &RenderItem) -> ItemByLayerFlags {
    let ent = snapshot.read(item.entity.clone());
    if !ent.exists() {
        // Synthetic test items not backed by a snapshot entity default to ByLayer.
        return ItemByLayerFlags {
            color: true,
            transparency: true,
            lineweight: true,
            linetype: true,
        };
    }

    fn check_chain<F>(
        snapshot: &ShadowSnapshot,
        ent: &netdxf_shadow::ShadowReader<'_>,
        insert_path: &[ObjectId],
        mut f: F,
    ) -> bool
    where
        F: FnMut(&netdxf_shadow::ShadowReader<'_>) -> Option<bool>,
    {
        if let Some(res) = f(ent) {
            return res;
        }
        for anc_id in insert_path.iter().rev() {
            let anc = snapshot.read(anc_id.clone());
            if !anc.exists() {
                continue;
            }
            if let Some(res) = f(&anc) {
                return res;
            }
        }
        false
    }

    let color = check_chain(snapshot, &ent, &item.insert_path, |r| {
        let c = r.field("Color");
        if !c.exists() || c.field("IsByLayer").boolean(false) {
            Some(true)
        } else if c.field("IsByBlock").boolean(false) {
            None
        } else {
            Some(false)
        }
    });

    let transparency = check_chain(snapshot, &ent, &item.insert_path, |r| {
        let t = r.field("Transparency").number(-1.0) as i16;
        if t == -1 {
            Some(true)
        } else if t == -2 {
            None
        } else {
            Some(false)
        }
    });

    let lineweight = check_chain(snapshot, &ent, &item.insert_path, |r| {
        let lw = r.field("Lineweight").number(-1.0) as i16;
        if lw == -1 {
            Some(true)
        } else if lw == -2 {
            None
        } else {
            Some(false)
        }
    });

    let linetype = check_chain(snapshot, &ent, &item.insert_path, |r| {
        let lt_f = r.field("Linetype");
        let lt = lt_f.text();
        if lt.is_empty() || lt.eq_ignore_ascii_case("ByLayer") {
            Some(true)
        } else if lt.eq_ignore_ascii_case("ByBlock") {
            None
        } else {
            Some(false)
        }
    });

    ItemByLayerFlags {
        color,
        transparency,
        lineweight,
        linetype,
    }
}

fn lookup_linetype_dashes(snapshot: &ShadowSnapshot, linetype_name: &str) -> Option<Vec<f64>> {
    if linetype_name.eq_ignore_ascii_case("Continuous") {
        return Some(Vec::new());
    }
    let lt_scale = snapshot.document().field("LtScale").number(1.0).max(1e-6);
    for lt in snapshot.document().field("Linetypes").items() {
        if lt.field("Name").text().eq_ignore_ascii_case(linetype_name) {
            let mut dashes = Vec::new();
            for seg in lt.field("Segments").items() {
                let len = if seg.field("Length").exists() {
                    seg.field("Length").number(0.0)
                } else {
                    seg.number(0.0)
                };
                dashes.push(len * lt_scale);
            }
            return Some(dashes);
        }
    }
    None
}
