use crate::{
    PaperItemProjection, PaperSpaceOptions, PaperViewportProjection, PerspectiveCamera,
    PerspectiveFieldOfView, PerspectiveItemProjection, PerspectiveOptions, RenderClip, RenderItem,
    RenderScene, StrokePattern, ViewportLayerOverride, ViewportLayerProfile,
    ViewportOverrideCatalog,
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

        let viewports =
            self.read_layout_viewports_with_options(snapshot, layout_name, max_vp, options);
        if viewports.is_empty() {
            return;
        }
        let model_index = model_scene.spatial_index();
        let empty_bound_indices: Vec<usize> = if model_index.len() < model_scene.items.len() {
            model_scene
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.bounds.is_empty())
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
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

            // Use BVH spatial index to cull model items outside orthographic Z-aligned viewports.
            let candidate_indices: Option<Vec<usize>> = if vp.projection.perspective.is_none()
                && vp.projection.model_to_paper.z.x.abs() <= 1e-14
                && vp.projection.model_to_paper.z.y.abs() <= 1e-14
                && !vp.projection.clip.bounds.is_empty()
            {
                let cb = vp.projection.clip.bounds;
                let mut model_region = Bounds2::EMPTY;
                for x in [cb.min_x, cb.max_x] {
                    for y in [cb.min_y, cb.max_y] {
                        model_region = model_region
                            .include(vp.projection.paper_to_model.point(Vec3::xy(x, y)));
                    }
                }
                let pad = 0.05 / vp.projection.scale.abs().max(1e-6);
                let query_region = Bounds2::new(
                    model_region.min_x - pad,
                    model_region.min_y - pad,
                    model_region.max_x + pad,
                    model_region.max_y + pad,
                );
                let mut hits = model_index.query_bounds(query_region);
                if !empty_bound_indices.is_empty() {
                    hits.extend_from_slice(&empty_bound_indices);
                }
                hits.sort_unstable();
                hits.dedup();
                Some(hits)
            } else {
                None
            };

            let iter_len = candidate_indices
                .as_ref()
                .map_or(model_scene.items.len(), Vec::len);
            for pos in 0..iter_len {
                let item_idx = match candidate_indices {
                    Some(ref idxs) => idxs[pos],
                    None => pos,
                };
                let item = &model_scene.items[item_idx];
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
        self.read_layout_viewports_with_options(
            snapshot,
            layout_name,
            max_viewports,
            &PaperSpaceOptions::default(),
        )
    }

    pub fn read_layout_viewports_with_options(
        &self,
        snapshot: &ShadowSnapshot,
        layout_name: &str,
        max_viewports: usize,
        options: &PaperSpaceOptions,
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
                match options.perspective_fov {
                    PerspectiveFieldOfView::ViewHeight
                    | PerspectiveFieldOfView::TargetPlaneHeight => {
                        // Honor authored ViewHeight directly without lens-length override.
                    }
                    PerspectiveFieldOfView::LensLength
                    | PerspectiveFieldOfView::Vertical
                    | PerspectiveFieldOfView::Horizontal => {
                        let lens = r.field("LensLength").number(0.0);
                        if lens > 1e-6 && lens.is_finite() {
                            let lens_h = eye_dist * (24.0 / lens);
                            if lens_h > 1e-9 && lens_h.is_finite() {
                                view_height = lens_h;
                            }
                        }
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
                        fov_mode: options.perspective_fov,
                        field_of_view: options.perspective_fov,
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
            let mut clip_contours: Vec<RenderClip> = Vec::new();

            // Non-rectangular polygonal / multi-contour ClippingBoundary support strictly gated on
            // ViewportStatusFlags::NonRectangularClipping (65536) when Status is present.
            let has_non_rect_clip = (status & 65_536) != 0 || !r.field("Status").exists();
            let max_clip_pts = if options.maximum_clip_points > 0 {
                options.maximum_clip_points
            } else {
                262_144
            };
            if has_non_rect_clip {
                if let Some(clip_ent_id) = r.field("ClippingBoundary").id() {
                    let polys =
                        project_clipping_boundary_contours(snapshot, clip_ent_id, max_clip_pts);
                    if !polys.is_empty() {
                        let built = build_multi_contour_clips(polys);
                        if !built.is_empty() {
                            let mut union_b = Bounds2::EMPTY;
                            for c in &built {
                                union_b = union_b.union(c.bounds);
                            }
                            if !union_b.is_empty() {
                                clip_bounds = union_b;
                                clip_poly = built[0].polygon.clone();
                                clip_contours = built;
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

            let primary_clip = RenderClip {
                bounds: clip_bounds,
                polygon: clip_poly,
                inverted: false,
            };
            if clip_contours.is_empty() {
                clip_contours.push(primary_clip.clone());
            }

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
                        clip: primary_clip,
                        clip_contours,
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

fn project_clipping_boundary_contours(
    snapshot: &ShadowSnapshot,
    clip_id: &ObjectId,
    max_points: usize,
) -> Vec<Vec<Vec3>> {
    use netdxf_shadow_geometry::{
        CurveSampler, IEntityProjector, SamplingOptions, StandardEntityProjector,
    };
    let Some(geom) = StandardEntityProjector.project(snapshot, clip_id) else {
        return Vec::new();
    };
    let opts = SamplingOptions {
        tolerance: 0.1,
        ..Default::default()
    };
    let mut result = Vec::new();
    let mut total_pts = 0usize;
    for contour in geom
        .contours
        .iter()
        .chain(geom.regions.iter().flat_map(|r| r.contours.iter()))
    {
        let mut pts = Vec::new();
        for cv in &contour.curves {
            for (i, p) in CurveSampler::sample(cv, &opts).into_iter().enumerate() {
                if i == 0 && !pts.is_empty() {
                    continue;
                }
                if total_pts >= max_points {
                    break;
                }
                pts.push(Vec3::xy(p.x, p.y));
                total_pts += 1;
            }
        }
        if pts.len() >= 2 {
            let first = pts[0];
            let last = *pts.last().unwrap();
            if (first.x - last.x).abs() <= 1e-12 && (first.y - last.y).abs() <= 1e-12 {
                pts.pop();
            }
        }
        if pts.len() >= 3 {
            result.push(pts);
        }
        if total_pts >= max_points {
            break;
        }
    }
    result
}

fn build_multi_contour_clips(polys: Vec<Vec<Vec3>>) -> Vec<RenderClip> {
    if polys.is_empty() {
        return Vec::new();
    }
    let areas: Vec<f64> = polys
        .iter()
        .map(|p| {
            let mut s = 0.0;
            for i in 0..p.len() {
                let a = p[i];
                let b = p[(i + 1) % p.len()];
                s += a.x * b.y - b.x * a.y;
            }
            (0.5 * s).abs()
        })
        .collect();
    let bounds: Vec<Bounds2> = polys
        .iter()
        .map(|p| {
            let mut b = Bounds2::EMPTY;
            for &pt in p {
                b = b.include(pt);
            }
            b
        })
        .collect();

    let mut out = Vec::with_capacity(polys.len());
    for (i, poly) in polys.iter().enumerate() {
        if bounds[i].is_empty() || poly.len() < 3 {
            continue;
        }
        let probe = poly[0];
        let mut depth = 0usize;
        for (j, other) in polys.iter().enumerate() {
            if i == j || areas[j] <= areas[i] + 1e-9 || !bounds[j].contains(probe) {
                continue;
            }
            if crate::RenderHitTesting::polygon_contains(other, probe) {
                depth += 1;
            }
        }
        out.push(RenderClip {
            bounds: bounds[i],
            polygon: poly.clone(),
            inverted: (depth & 1) != 0,
        });
    }
    // Ensure outer (non-inverted) contours precede inverted cutout holes.
    out.sort_by_key(|c| c.inverted);
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RenderContour, RenderPaint};
    use netdxf_shadow::{ShadowObject, ShadowObjectKind, ShadowValue};
    use std::sync::Arc;

    fn make_vp_snapshot(vp_props: BTreeMap<String, ShadowValue>) -> ShadowSnapshot {
        let root_id = ObjectId::new("O:Document");
        let vp_id = ObjectId::new("E:VP:1");
        let mut doc = ShadowObject::new(root_id.clone(), "netDxf.DxfDocument");
        doc.kind = ShadowObjectKind::DOCUMENT;
        let mut vp = ShadowObject::new(vp_id.clone(), "netDxf.Entities.Viewport");
        vp.kind = ShadowObjectKind::ENTITY;
        vp.properties = vp_props;
        let mut objects = BTreeMap::new();
        objects.insert(root_id.clone(), Arc::new(doc));
        objects.insert(vp_id.clone(), Arc::new(vp));
        let mut eids = BTreeSet::new();
        eids.insert(vp_id);
        ShadowSnapshot::new("vp-test", 1, root_id, objects, eids, Vec::new())
    }

    #[test]
    fn bvh_culling_projects_only_model_items_intersecting_viewport() {
        let mut vp_props = BTreeMap::new();
        vp_props.insert("Stacking".into(), ShadowValue::from_f64(2.0));
        vp_props.insert("Id".into(), ShadowValue::from_f64(2.0));
        vp_props.insert("Status".into(), ShadowValue::from_f64(0.0));
        vp_props.insert("Center".into(), ShadowValue::from_vec3(Vec3::xy(25.0, 25.0), false));
        vp_props.insert("Width".into(), ShadowValue::from_f64(50.0));
        vp_props.insert("Height".into(), ShadowValue::from_f64(50.0));
        vp_props.insert("ViewCenter".into(), ShadowValue::from_vec3(Vec3::xy(25.0, 25.0), true));
        vp_props.insert("ViewHeight".into(), ShadowValue::from_f64(50.0));
        vp_props.insert("ViewDirection".into(), ShadowValue::from_vec3(Vec3::UNIT_Z, false));
        let snap = make_vp_snapshot(vp_props);

        // 200 lines at x = 0, 10, 20, ..., 1990 (length 5). Only indices 0..=5 intersect x in [0, 50].
        let mut items = Vec::with_capacity(200);
        for i in 0..200 {
            let x0 = i as f64 * 10.0;
            let x1 = x0 + 5.0;
            items.push(RenderItem {
                key: format!("item-{i}"),
                entity: ObjectId::new(format!("E:{i}")),
                layer: "0".into(),
                paint: RenderPaint::default(),
                contours: vec![RenderContour {
                    points: vec![Vec3::xy(x0, 25.0), Vec3::xy(x1, 25.0)],
                    closed: false,
                }],
                bounds: Bounds2::new(x0, 25.0, x1, 25.0),
                ..RenderItem::default()
            });
        }
        let model_scene = RenderScene {
            document_id: "vp-test".into(),
            revision: 1,
            layout: "Model".into(),
            items,
            diagnostics: Vec::new(),
            bounds: Bounds2::new(0.0, 25.0, 1995.0, 25.0),
        };
        assert_eq!(
            model_scene.query_bounds(Bounds2::new(0.0, 0.0, 50.0, 50.0)).len(),
            6
        );

        let mut paper_scene = RenderScene {
            document_id: "vp-test".into(),
            revision: 1,
            layout: String::new(),
            items: Vec::new(),
            diagnostics: Vec::new(),
            bounds: Bounds2::EMPTY,
        };
        PaperSpaceCompiler::new().compose(
            &snap,
            &model_scene,
            &mut paper_scene,
            &PaperSpaceOptions::default(),
        );
        assert_eq!(paper_scene.items.len(), 6);
    }

    #[test]
    fn perspective_fov_policy_honors_view_height_vs_lens_length() {
        let mut vp_props = BTreeMap::new();
        vp_props.insert("Stacking".into(), ShadowValue::from_f64(2.0));
        vp_props.insert("Id".into(), ShadowValue::from_f64(2.0));
        vp_props.insert("Status".into(), ShadowValue::from_f64(1.0)); // PerspectiveMode
        vp_props.insert("Center".into(), ShadowValue::from_vec3(Vec3::xy(50.0, 50.0), false));
        vp_props.insert("Width".into(), ShadowValue::from_f64(100.0));
        vp_props.insert("Height".into(), ShadowValue::from_f64(100.0));
        vp_props.insert("ViewHeight".into(), ShadowValue::from_f64(100.0));
        vp_props.insert("LensLength".into(), ShadowValue::from_f64(50.0));
        vp_props.insert("ViewDirection".into(), ShadowValue::from_vec3(Vec3::new(0.0, 0.0, 100.0), false));
        let snap = make_vp_snapshot(vp_props);

        let compiler = PaperSpaceCompiler::new();
        let vh_vps = compiler.read_layout_viewports_with_options(
            &snap,
            "",
            8,
            &PaperSpaceOptions {
                perspective: true,
                perspective_fov: PerspectiveFieldOfView::ViewHeight,
                ..Default::default()
            },
        );
        assert_eq!(vh_vps.len(), 1);
        assert!((vh_vps[0].projection.scale - 1.0).abs() < 1e-6);

        let lens_vps = compiler.read_layout_viewports_with_options(
            &snap,
            "",
            8,
            &PaperSpaceOptions {
                perspective: true,
                perspective_fov: PerspectiveFieldOfView::LensLength,
                ..Default::default()
            },
        );
        assert_eq!(lens_vps.len(), 1);
        // eye_dist = 100, film = 24, lens = 50 -> view_height = 48 -> scale = 100 / 48
        assert!((lens_vps[0].projection.scale - (100.0 / 48.0)).abs() < 1e-6);
    }

    #[test]
    fn multi_contour_clip_classifies_outer_and_hole_contours() {
        let outer = vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(100.0, 0.0),
            Vec3::xy(100.0, 100.0),
            Vec3::xy(0.0, 100.0),
        ];
        let hole = vec![
            Vec3::xy(30.0, 30.0),
            Vec3::xy(70.0, 30.0),
            Vec3::xy(70.0, 70.0),
            Vec3::xy(30.0, 70.0),
        ];
        let clips = build_multi_contour_clips(vec![hole, outer]);
        assert_eq!(clips.len(), 2);
        assert!(!clips[0].inverted, "outer contour must come first and be non-inverted");
        assert!(clips[1].inverted, "inner hole contour must be inverted");
    }
}
