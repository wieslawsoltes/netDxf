#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowReader, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

/// Neutral ACI index 7 dark-background color matching C# `CadStyle.Default.Argb`.
const DEFAULT_NEUTRAL_ARGB: u32 = 0xFFE4_E8EF;

/// Builds a [`CadScene`] from a [`ShadowSnapshot`].
pub struct CadSceneBuilder {
    projectors: Vec<Box<dyn IEntityProjector>>,
    pub cache_options: ProjectionCacheOptions,
    pub cache_stats: ProjectionCacheStatistics,
    pub build_stats: SceneBuildStatistics,
}

impl Default for CadSceneBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl CadSceneBuilder {
    pub fn new() -> Self {
        Self {
            projectors: vec![
                Box::new(StandardEntityProjector),
                Box::new(ViewportEntityProjector),
            ],
            cache_options: ProjectionCacheOptions::default(),
            cache_stats: ProjectionCacheStatistics::default(),
            build_stats: SceneBuildStatistics::default(),
        }
    }

    pub fn add_projector(&mut self, projector: Box<dyn IEntityProjector>) {
        self.projectors.push(projector);
    }

    #[inline]
    pub fn projectors(&self) -> &[Box<dyn IEntityProjector>] {
        &self.projectors
    }

    #[inline]
    pub fn cache_statistics(&self) -> ProjectionCacheStatistics {
        self.cache_stats
    }

    #[inline]
    pub fn last_build_statistics(&self) -> SceneBuildStatistics {
        self.build_stats
    }

    #[inline]
    pub fn projection_version(&self) -> u64 {
        2
    }

    #[inline]
    pub fn is_snapshot_cacheable(snapshot: &ShadowSnapshot) -> bool {
        !snapshot.document_id.is_empty()
    }

    /// Resolves the ordered list of root entity IDs to project for `options`
    /// (honoring `root_entities`, `root_block`, and `layout -> AssociatedBlock -> Entities`
    /// in original DXF draw order, with fallback to `snapshot.entity_ids`).
    fn resolve_root_entities(snapshot: &ShadowSnapshot, options: &SceneOptions) -> Vec<ObjectId> {
        let ids = if !options.root_entities.is_empty() {
            options.root_entities.clone()
        } else if let Some(ref blk_name) = options.root_block {
            let blk_id = ObjectId::new(format!("O:Block:{blk_name}"));
            let blk = snapshot.read(blk_id);
            if blk.exists() {
                blk.field("Entities")
                    .items()
                    .iter()
                    .filter_map(|r| r.id().cloned())
                    .collect()
            } else {
                Vec::new()
            }
        } else {
            // Look up layout by name (case-insensitive)
            let target_layout = if options.layout.is_empty() {
                "Model"
            } else {
                options.layout.as_str()
            };
            let doc = snapshot.document();
            let mut resolved = None;
            for layout_ref in doc.field("Layouts").items() {
                if layout_ref.field("Name").text().eq_ignore_ascii_case(target_layout) {
                    let assoc = layout_ref.field("AssociatedBlock");
                    if assoc.exists() {
                        let list: Vec<ObjectId> = assoc
                            .field("Entities")
                            .items()
                            .iter()
                            .filter_map(|r| r.id().cloned())
                            .collect();
                        if !list.is_empty() || !target_layout.eq_ignore_ascii_case("Model") {
                            resolved = Some(list);
                            break;
                        }
                    }
                }
            }
            if let Some(list) = resolved {
                list
            } else if target_layout.eq_ignore_ascii_case("Model") {
                let mb = snapshot.read(ObjectId::new("O:Block:*Model_Space"));
                let list: Vec<ObjectId> = if mb.exists() {
                    mb.field("Entities")
                        .items()
                        .iter()
                        .filter_map(|r| r.id().cloned())
                        .collect()
                } else {
                    Vec::new()
                };
                if !list.is_empty() {
                    list
                } else {
                    snapshot.entity_ids.iter().cloned().collect()
                }
            } else {
                snapshot.entity_ids.iter().cloned().collect()
            }
        };

        Self::apply_sortents_order(snapshot, options, ids)
    }

    /// Applies `ACAD_SORTENTS` (`SORTENTSTABLE`) draw-order sorting when captured on the document
    /// or layout block, preserving original order for any entity absent from the sort table.
    fn apply_sortents_order(
        snapshot: &ShadowSnapshot,
        options: &SceneOptions,
        mut ids: Vec<ObjectId>,
    ) -> Vec<ObjectId> {
        if ids.len() <= 1 {
            return ids;
        }
        let target_layout = if options.layout.is_empty() {
            "Model"
        } else {
            options.layout.as_str()
        };
        let mut rank: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
        let doc = snapshot.document();
        // Check layout block DrawOrder / SortOrder list, or document-level SortentsTable entries
        for layout_ref in doc.field("Layouts").items() {
            if layout_ref.field("Name").text().eq_ignore_ascii_case(target_layout) {
                let assoc = layout_ref.field("AssociatedBlock");
                for (pos, entry) in assoc.field("DrawOrder").items().iter().enumerate() {
                    if let Some(id) = entry.id() {
                        rank.insert(id.as_str().to_string(), pos as u64);
                    } else if entry.field("Entity").exists() {
                        if let Some(id) = entry.field("Entity").id() {
                            let order = entry.field("SortOrder").number(pos as f64) as u64;
                            rank.insert(id.as_str().to_string(), order);
                        }
                    } else {
                        let h = entry.text();
                        if !h.is_empty() {
                            rank.insert(h.to_ascii_uppercase(), pos as u64);
                        }
                    }
                }
                break;
            }
        }
        if rank.is_empty() {
            for (pos, entry) in doc.field("DrawOrder").items().iter().enumerate() {
                let h_field = entry.field("EntityHandle");
                let h = h_field.text();
                if !h.is_empty() {
                    let order = entry.field("SortHandle").number(pos as f64) as u64;
                    rank.insert(h.to_ascii_uppercase(), order);
                } else if let Some(id) = entry.id() {
                    rank.insert(id.as_str().to_string(), pos as u64);
                }
            }
        }
        if rank.is_empty() {
            return ids;
        }
        let mut indexed: Vec<(usize, u64, ObjectId)> = ids
            .drain(..)
            .enumerate()
            .map(|(orig, id)| {
                let id_str = id.as_str();
                let r = rank
                    .get(id_str)
                    .copied()
                    .or_else(|| {
                        id_str
                            .strip_prefix("H:")
                            .and_then(|h| rank.get(&h.to_ascii_uppercase()).copied())
                    })
                    .or_else(|| {
                        let handle = snapshot.read(id.clone()).field("Handle").text().to_ascii_uppercase();
                        if handle.is_empty() { None } else { rank.get(&handle).copied() }
                    })
                    .unwrap_or(u64::MAX);
                (orig, r, id)
            })
            .collect();
        indexed.sort_by_key(|&(orig, r, _)| (r, orig));
        indexed.into_iter().map(|(_, _, id)| id).collect()
    }

    fn resolve_color_from_struct(color_reader: &ShadowReader<'_>, fallback_argb: u32) -> Option<u32> {
        if !color_reader.exists() {
            return None;
        }
        let use_true = color_reader.field("UseTrueColor").boolean(false);
        let idx = color_reader.field("Index").number(7.0) as i16;
        if !use_true && (idx == 256 || idx == 0) {
            return None; // ByLayer / ByBlock
        }
        if !use_true && idx == 7 {
            return Some(DEFAULT_NEUTRAL_ARGB);
        }
        let r = color_reader.field("R").number(((fallback_argb >> 16) & 0xFF) as f64) as u32;
        let g = color_reader.field("G").number(((fallback_argb >> 8) & 0xFF) as f64) as u32;
        let b = color_reader.field("B").number((fallback_argb & 0xFF) as f64) as u32;
        Some(0xFF00_0000 | ((r & 0xFF) << 16) | ((g & 0xFF) << 8) | (b & 0xFF))
    }

    fn resolve_style(
        snapshot: &ShadowSnapshot,
        reader: &ShadowReader<'_>,
        parent: Option<&CadStyle>,
        doc_lt_scale: f64,
    ) -> CadStyle {
        let mut layer_name = reader.field("Layer").text().to_string();
        if layer_name.is_empty() {
            layer_name = "0".to_string();
        }
        // AutoCAD rule: entities on layer "0" inside a Block inherit the Insert's layer!
        let effective_layer = if layer_name == "0" {
            if let Some(p) = parent {
                p.layer.clone()
            } else {
                layer_name
            }
        } else {
            layer_name
        };

        let layer_obj = {
            let direct = snapshot.read(ObjectId::new(format!("O:Layer:{effective_layer}")));
            if direct.exists() {
                direct
            } else {
                reader.field("LayerRef")
            }
        };

        let entity_visible = reader.field("IsVisible").boolean(true);
        let layer_visible = if layer_obj.exists() {
            layer_obj.field("IsVisible").boolean(true) && !layer_obj.field("IsFrozen").boolean(false)
        } else {
            true
        };
        let parent_visible = parent.map_or(true, |p| p.visible);
        let visible = entity_visible && layer_visible && parent_visible;

        // Color resolution: explicit -> ByBlock (parent) -> ByLayer (layer) -> default neutral
        let ent_color = reader.field("Color");
        let is_by_block = ent_color.exists() && ent_color.field("IsByBlock").boolean(false);
        let is_by_layer = !ent_color.exists() || ent_color.field("IsByLayer").boolean(false);

        let mut argb = if is_by_block {
            parent.map_or(DEFAULT_NEUTRAL_ARGB, |p| p.argb)
        } else if is_by_layer {
            if layer_obj.exists() {
                Self::resolve_color_from_struct(
                    &layer_obj.field("Color"),
                    layer_obj.field("ColorArgb").number(DEFAULT_NEUTRAL_ARGB as f64) as u32,
                )
                .unwrap_or_else(|| {
                    let raw = layer_obj.field("ColorArgb").number(DEFAULT_NEUTRAL_ARGB as f64) as u32;
                    if (raw & 0x00FF_FFFF) == 0x00FF_FFFF {
                        DEFAULT_NEUTRAL_ARGB
                    } else {
                        raw
                    }
                })
            } else {
                let raw = reader.field("ColorArgb").number(DEFAULT_NEUTRAL_ARGB as f64) as u32;
                if (raw & 0x00FF_FFFF) == 0x00FF_FFFF {
                    DEFAULT_NEUTRAL_ARGB
                } else {
                    raw
                }
            }
        } else {
            Self::resolve_color_from_struct(
                &ent_color,
                reader.field("ColorArgb").number(DEFAULT_NEUTRAL_ARGB as f64) as u32,
            )
            .unwrap_or(DEFAULT_NEUTRAL_ARGB)
        };

        // Transparency resolution (-1 ByLayer, -2 ByBlock, 0..=90 percent)
        let ent_trans = reader.field("Transparency").number(-1.0) as i16;
        let trans_pct = if ent_trans == -2 {
            // ByBlock: extract alpha from parent
            let pa = ((parent.map_or(0xFF, |p| (p.argb >> 24) & 0xFF)) as f64) / 255.0;
            ((1.0 - pa) * 100.0).round() as i16
        } else if ent_trans < 0 {
            if layer_obj.exists() {
                layer_obj.field("Transparency").number(0.0) as i16
            } else {
                0
            }
        } else {
            ent_trans
        };
        if trans_pct > 0 {
            let clamped = trans_pct.clamp(0, 90) as f64;
            let alpha = ((1.0 - clamped / 100.0) * 255.0).round().clamp(16.0, 255.0) as u32;
            argb = (alpha << 24) | (argb & 0x00FF_FFFF);
        }
        // Locked-layer fade: attenuate alpha by 50% (matching CAD standard LAYLOCKFADECTL=50)
        if layer_obj.exists() && layer_obj.field("IsLocked").boolean(false) {
            let cur_a = ((argb >> 24) & 0xFF).max(1);
            let faded_a = cur_a.div_ceil(2).max(64);
            argb = (faded_a << 24) | (argb & 0x00FF_FFFF);
        }

        // Lineweight resolution (-1 ByLayer, -2 ByBlock, -3 Default 0.25mm, >=0 hundredths mm)
        let ent_lw = reader.field("Lineweight").number(-1.0) as i16;
        let lineweight = if ent_lw == -2 {
            parent.map_or(0.25, |p| p.lineweight)
        } else if ent_lw == -1 {
            let llw = if layer_obj.exists() {
                layer_obj.field("Lineweight").number(-3.0) as i16
            } else {
                -3
            };
            if llw >= 0 {
                (llw as f64) / 100.0
            } else {
                0.25
            }
        } else if ent_lw >= 0 {
            (ent_lw as f64) / 100.0
        } else {
            0.25
        };

        // Linetype resolution (ByLayer / ByBlock / named)
        let ent_lt_field = reader.field("Linetype");
        let ent_lt = ent_lt_field.text();
        let ent_lt_scale = reader.field("LinetypeScale").number(1.0).abs().max(1e-6);
        let eff_scale = ent_lt_scale * doc_lt_scale.abs().max(1e-6);
        let dashes = if ent_lt.eq_ignore_ascii_case("ByBlock") {
            parent.map_or_else(Vec::new, |p| {
                p.dashes.iter().map(|&d| d * ent_lt_scale).collect()
            })
        } else {
            let lt_name = if ent_lt.is_empty() || ent_lt.eq_ignore_ascii_case("ByLayer") {
                if layer_obj.exists() {
                    layer_obj.field("Linetype").text().to_string()
                } else {
                    String::new()
                }
            } else {
                ent_lt.to_string()
            };
            if lt_name.is_empty() || lt_name.eq_ignore_ascii_case("Continuous") {
                Vec::new()
            } else {
                let lt_obj = snapshot.read(ObjectId::new(format!("O:Linetype:{lt_name}")));
                if lt_obj.exists() {
                    lt_obj
                        .field("Segments")
                        .items()
                        .iter()
                        .map(|s| s.number(0.0) * eff_scale)
                        .collect()
                } else {
                    Vec::new()
                }
            }
        };

        CadStyle {
            argb,
            lineweight,
            dashes,
            layer: effective_layer,
            visible,
            ..Default::default()
        }
    }

    pub fn build(&mut self, snapshot: &ShadowSnapshot, options: &SceneOptions) -> CadScene {
        let mut occurrences = Vec::new();
        let mut scene_bounds = Bounds2::EMPTY;
        let doc_lt_scale = snapshot.document().field("LtScale").number(1.0)
            * if options.linetype_scale.is_finite() && options.linetype_scale > 0.0 {
                options.linetype_scale
            } else {
                1.0
            };
        let doc_units = snapshot.document().field("InsUnits").number(0.0).round() as i32;
        let mirr_text_field = snapshot.document().field("MirrText");
        let mirr_text = mirr_text_field.boolean(false) || mirr_text_field.number(0.0) != 0.0;
        let root_ids = Self::resolve_root_entities(snapshot, options);
        let mut active_blocks = Vec::new();

        for entity_id in &root_ids {
            if occurrences.len() >= options.maximum_occurrences {
                break;
            }
            self.emit_entity(
                snapshot,
                entity_id,
                Affine3::IDENTITY,
                None,
                &[],
                "",
                &[],
                &[],
                &mut active_blocks,
                0,
                doc_lt_scale,
                doc_units,
                mirr_text,
                options,
                &mut occurrences,
                &mut scene_bounds,
            );
        }

        CadScene {
            document_id: snapshot.document_id.clone(),
            revision: snapshot.revision,
            layout: options.layout.clone(),
            occurrences,
            bounds: scene_bounds,
        }
    }

    fn swap_horizontal_alignment(alignment: &str) -> String {
        if alignment.contains("Left") {
            alignment.replace("Left", "Right")
        } else if alignment.contains("Right") {
            alignment.replace("Right", "Left")
        } else {
            alignment.to_string()
        }
    }

    fn swap_vertical_alignment(alignment: &str) -> String {
        if alignment.contains("Top") {
            alignment.replace("Top", "Bottom")
        } else if alignment.contains("Bottom") {
            alignment.replace("Bottom", "Top")
        } else if alignment.contains("Baseline") {
            alignment.replace("Baseline", "Top")
        } else {
            alignment.to_string()
        }
    }

    fn transform_geometry(geom: &mut CadGeometry, transform: Affine3, mirr_text: bool) {
        if transform == Affine3::IDENTITY {
            return;
        }
        for c in &mut geom.contours {
            for curve in &mut c.curves {
                *curve = curve.transform(transform);
            }
        }
        for region in &mut geom.regions {
            for c in &mut region.contours {
                for curve in &mut c.curves {
                    *curve = curve.transform(transform);
                }
            }
            if let Some(grad) = &mut region.gradient {
                grad.frame = transform * grad.frame;
            }
        }
        for group in &mut geom.stroke_groups {
            for c in &mut group.contours {
                for curve in &mut c.curves {
                    *curve = curve.transform(transform);
                }
            }
        }
        let t_origin = transform.point(Vec3::ZERO);
        for text in &mut geom.texts {
            text.origin = transform.point(text.origin);
            text.x_axis = transform.point(text.x_axis) - t_origin;
            text.y_axis = transform.point(text.y_axis) - t_origin;
            // Honor $MIRRTEXT == 0: keep mirrored text legible by restoring right-handed basis
            // and flipping the anchor edge so the text occupies the mirrored bounding box.
            if !mirr_text {
                let det_2d = text.x_axis.x * text.y_axis.y - text.x_axis.y * text.y_axis.x;
                if det_2d < -1e-12 {
                    if text.y_axis.y < 0.0 && text.x_axis.x >= 0.0 {
                        text.y_axis = -text.y_axis;
                        text.alignment = Self::swap_vertical_alignment(&text.alignment);
                    } else {
                        text.x_axis = -text.x_axis;
                        text.alignment = Self::swap_horizontal_alignment(&text.alignment);
                    }
                }
            }
        }
        for img in &mut geom.images {
            for corner in &mut img.corners {
                *corner = transform.point(*corner);
            }
            for pt in &mut img.clip_polygon {
                *pt = transform.point(*pt);
            }
        }
        for pt in &mut geom.points {
            *pt = transform.point(*pt);
        }
        for comp in &mut geom.components {
            Self::transform_geometry(&mut comp.geometry, transform, mirr_text);
        }
    }

    fn compute_geometry_bounds(geom: &CadGeometry) -> Bounds2 {
        let mut bounds = Bounds2::EMPTY;
        let opts = SamplingOptions::default();
        for pt in &geom.points {
            bounds = bounds.include(*pt);
        }
        for c in &geom.contours {
            for curve in &c.curves {
                for p in CurveSampler::sample(curve, &opts) {
                    bounds = bounds.include(p);
                }
            }
        }
        for region in &geom.regions {
            for c in &region.contours {
                for curve in &c.curves {
                    for p in CurveSampler::sample(curve, &opts) {
                        bounds = bounds.include(p);
                    }
                }
            }
        }
        for grp in &geom.stroke_groups {
            for c in &grp.contours {
                for curve in &c.curves {
                    for p in CurveSampler::sample(curve, &opts) {
                        bounds = bounds.include(p);
                    }
                }
            }
        }
        for img in &geom.images {
            for &c in &img.corners {
                bounds = bounds.include(c);
            }
        }
        for txt in &geom.texts {
            let h = txt.height.max(1e-3);
            let approx_w = (txt.content.chars().count().min(80) as f64) * h * 0.6 * txt.width_factor;
            bounds = bounds.include(txt.origin);
            bounds = bounds.include(txt.origin + txt.x_axis * approx_w);
            bounds = bounds.include(txt.origin + txt.y_axis * h);
        }
        bounds
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_entity(
        &mut self,
        snapshot: &ShadowSnapshot,
        entity_id: &ObjectId,
        transform: Affine3,
        parent_style: Option<&CadStyle>,
        insert_path: &[ObjectId],
        key_prefix: &str,
        clip_polygons: &[Vec<Vec3>],
        clip_inversions: &[bool],
        active_blocks: &mut Vec<ObjectId>,
        depth: usize,
        doc_lt_scale: f64,
        parent_units: i32,
        mirr_text: bool,
        options: &SceneOptions,
        occurrences: &mut Vec<CadOccurrence>,
        scene_bounds: &mut Bounds2,
    ) {
        if occurrences.len() >= options.maximum_occurrences || depth > options.maximum_depth {
            return;
        }
        let reader = snapshot.read(entity_id.clone());
        if !reader.exists() {
            return;
        }
        let style = Self::resolve_style(snapshot, &reader, parent_style, doc_lt_scale);
        if !style.visible && !options.include_invisible {
            return;
        }

        let ty = reader.type_name();

        // 1. Insert expansion (with OCS Normal, DrawingUnitConversion, MInsert row/column arrays,
        // cycle guard, and per-cell Attributes)
        if ty == "Insert" {
            let pos = reader.field("Position").vector(Vec3::ZERO);
            let raw_scale = reader.field("Scale").vector(Vec3::new(1.0, 1.0, 1.0));
            let rot = reader.field("Rotation").number(0.0).to_radians();
            let raw_n = reader.field("Normal").vector(Vec3::UNIT_Z);
            let normal = if raw_n.length() > 1e-12 {
                raw_n.normalized()
            } else {
                Vec3::UNIT_Z
            };
            let basis = Affine3::object_coordinates(normal);
            let block_reader = reader.field("Block");
            let block_origin = block_reader.field("Origin").vector(Vec3::ZERO);
            let block_units = block_reader.field("Units").number(0.0).round() as i32;
            let unit_factor = DrawingUnitConversion::convert_factor(block_units, parent_units);
            let scale = raw_scale * unit_factor;
            let child_units = if block_units > 0 { block_units } else { parent_units };
            let cols = (reader.field("ColumnCount").number(1.0).round() as usize).clamp(1, 256);
            let rows = (reader.field("RowCount").number(1.0).round() as usize).clamp(1, 256);
            let col_sp = reader.field("ColumnSpacing").number(0.0);
            let row_sp = reader.field("RowSpacing").number(0.0);
            let rot_m = Affine3::rotate_z(rot);
            let attrs = reader.field("Attributes").items();

            let mut next_path = insert_path.to_vec();
            next_path.push(entity_id.clone());

            // Read optional Insert XCLIP / SPATIAL_FILTER clip boundary polygon (including Inverted flag)
            let mut insert_clip_local: Option<(Vec<Vec3>, bool)> = None;
            let sf = reader.field("SpatialFilter");
            if sf.exists() && sf.field("Enabled").boolean(true) {
                let inverted = sf.field("Inverted").boolean(false);
                let raw_pts: Vec<Vec3> = sf
                    .field("Boundary")
                    .items()
                    .iter()
                    .map(|p| p.vector(Vec3::ZERO))
                    .collect();
                if raw_pts.len() == 2 {
                    let a = raw_pts[0];
                    let b = raw_pts[1];
                    insert_clip_local = Some((
                        vec![
                            Vec3::xy(a.x, a.y),
                            Vec3::xy(b.x, a.y),
                            Vec3::xy(b.x, b.y),
                            Vec3::xy(a.x, b.y),
                        ],
                        inverted,
                    ));
                } else if raw_pts.len() >= 3 {
                    insert_clip_local = Some((raw_pts, inverted));
                }
            }

            if let Some(block_id) = block_reader.id() {
                if !active_blocks.contains(block_id) {
                    active_blocks.push(block_id.clone());
                    let children = block_reader.field("Entities").items();

                    for r in 0..rows {
                        for c in 0..cols {
                            let grid_offset_ocs =
                                Vec3::xy(c as f64 * col_sp, r as f64 * row_sp);
                            let grid_offset_world =
                                (basis * rot_m).point(grid_offset_ocs) - (basis * rot_m).point(Vec3::ZERO);
                            let local = Affine3::move_by(pos + grid_offset_world)
                                * basis
                                * rot_m
                                * Affine3::scale(scale)
                                * Affine3::move_by(-block_origin);
                            let combined = transform * local;
                            let mut child_clips = clip_polygons.to_vec();
                            let mut child_clip_inv = clip_inversions.to_vec();
                            if let Some((ref clip_local, inverted)) = insert_clip_local {
                                let clip_world: Vec<Vec3> =
                                    clip_local.iter().map(|&p| combined.point(p)).collect();
                                child_clips.push(clip_world);
                                child_clip_inv.push(inverted);
                            }
                            let cell_prefix = if rows > 1 || cols > 1 {
                                if key_prefix.is_empty() {
                                    format!("{}[{r},{c}]/", entity_id.as_str())
                                } else {
                                    format!("{key_prefix}{}[{r},{c}]/", entity_id.as_str())
                                }
                            } else if key_prefix.is_empty() {
                                format!("{}/", entity_id.as_str())
                            } else {
                                format!("{key_prefix}{}/", entity_id.as_str())
                            };
                            for child in &children {
                                if let Some(child_id) = child.id() {
                                    self.emit_entity(
                                        snapshot,
                                        child_id,
                                        combined,
                                        Some(&style),
                                        &next_path,
                                        &cell_prefix,
                                        &child_clips,
                                        &child_clip_inv,
                                        active_blocks,
                                        depth + 1,
                                        doc_lt_scale,
                                        child_units,
                                        mirr_text,
                                        options,
                                        occurrences,
                                        scene_bounds,
                                    );
                                }
                            }
                            let attr_xform = if r == 0 && c == 0 {
                                transform
                            } else {
                                transform * Affine3::move_by(grid_offset_world)
                            };
                            for attr in &attrs {
                                if let Some(attr_id) = attr.id() {
                                    self.emit_entity(
                                        snapshot,
                                        attr_id,
                                        attr_xform,
                                        Some(&style),
                                        &next_path,
                                        &cell_prefix,
                                        &child_clips,
                                        &child_clip_inv,
                                        active_blocks,
                                        depth + 1,
                                        doc_lt_scale,
                                        parent_units,
                                        mirr_text,
                                        options,
                                        occurrences,
                                        scene_bounds,
                                    );
                                }
                            }
                        }
                    }
                    active_blocks.pop();
                    return;
                }
            }

            // Fallback: emit attributes even if block definition wasn't found
            let attr_prefix = if key_prefix.is_empty() {
                format!("{}/", entity_id.as_str())
            } else {
                format!("{key_prefix}{}/", entity_id.as_str())
            };
            for attr in &attrs {
                if let Some(attr_id) = attr.id() {
                    self.emit_entity(
                        snapshot,
                        attr_id,
                        transform,
                        Some(&style),
                        &next_path,
                        &attr_prefix,
                        clip_polygons,
                        clip_inversions,
                        active_blocks,
                        depth + 1,
                        doc_lt_scale,
                        parent_units,
                        mirr_text,
                        options,
                        occurrences,
                        scene_bounds,
                    );
                }
            }
            return;
        }

        // 2. Dimension (`*D...`) & Table (`*T...`) anonymous block expansion
        if ty == "Dimension" || ty.ends_with("Dimension") || ty == "Table" || ty == "StoredTable" {
            let block_reader = reader.field("Block");
            if let Some(block_id) = block_reader.id() {
                if !active_blocks.contains(block_id) {
                    let children = block_reader.field("Entities").items();
                    if !children.is_empty() {
                        active_blocks.push(block_id.clone());
                        let mut next_path = insert_path.to_vec();
                        next_path.push(entity_id.clone());
                        let dim_prefix = if key_prefix.is_empty() {
                            format!("{}/", entity_id.as_str())
                        } else {
                            format!("{key_prefix}{}/", entity_id.as_str())
                        };
                        for child in &children {
                            if let Some(child_id) = child.id() {
                                self.emit_entity(
                                    snapshot,
                                    child_id,
                                    transform,
                                    Some(&style),
                                    &next_path,
                                    &dim_prefix,
                                    clip_polygons,
                                    clip_inversions,
                                    active_blocks,
                                    depth + 1,
                                    doc_lt_scale,
                                    parent_units,
                                    mirr_text,
                                    options,
                                    occurrences,
                                    scene_bounds,
                                );
                            }
                        }
                        active_blocks.pop();
                        return;
                    }
                }
            }
        }

        // 3. Standard / custom projector pipeline (prioritize styled `geom.components` when present
        // so projectors like DimensionEntityProjector preserve per-component colors/lineweights)
        for projector in self.projectors.iter().rev() {
            if let Some(mut geom) = projector.project(snapshot, entity_id) {
                Self::transform_geometry(&mut geom, transform, mirr_text);
                let has_primary = !geom.contours.is_empty()
                    || !geom.regions.is_empty()
                    || !geom.stroke_groups.is_empty()
                    || !geom.texts.is_empty()
                    || !geom.images.is_empty()
                    || !geom.points.is_empty();
                let key = if key_prefix.is_empty() {
                    entity_id.as_str().to_string()
                } else {
                    format!("{key_prefix}{}", entity_id.as_str())
                };
                if !geom.components.is_empty() {
                    let comps = std::mem::take(&mut geom.components);
                    Self::emit_components(
                        comps,
                        entity_id,
                        insert_path,
                        transform,
                        &style,
                        &key,
                        clip_polygons,
                        clip_inversions,
                        options,
                        occurrences,
                        scene_bounds,
                    );
                } else if has_primary {
                    let bounds = Self::compute_geometry_bounds(&geom);
                    *scene_bounds = scene_bounds.union(bounds);
                    occurrences.push(CadOccurrence {
                        key: key.clone(),
                        entity: entity_id.clone(),
                        insert_path: insert_path.to_vec(),
                        transform,
                        style: style.clone(),
                        geometry: geom,
                        bounds,
                        components: Vec::new(),
                        clip_polygons: clip_polygons.to_vec(),
                        clip_inversions: clip_inversions.to_vec(),
                    });
                }
                self.cache_stats.projections += 1;
                self.build_stats.roots_projected += 1;
                break;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_components(
        components: Vec<CadComponent>,
        entity_id: &ObjectId,
        insert_path: &[ObjectId],
        transform: Affine3,
        parent_style: &CadStyle,
        key_prefix: &str,
        clip_polygons: &[Vec<Vec3>],
        clip_inversions: &[bool],
        options: &SceneOptions,
        occurrences: &mut Vec<CadOccurrence>,
        scene_bounds: &mut Bounds2,
    ) {
        for (idx, mut comp) in components.into_iter().enumerate() {
            if occurrences.len() >= options.maximum_occurrences {
                break;
            }
            let comp_style = comp
                .style
                .as_ref()
                .map(|cs| cs.resolve(parent_style))
                .unwrap_or_else(|| parent_style.clone());
            if !comp_style.visible && !options.include_invisible {
                continue;
            }
            let comp_key = if comp.key.is_empty() {
                format!("{key_prefix}/c{idx}")
            } else {
                format!("{key_prefix}/{}", comp.key)
            };
            let sub_comps = std::mem::take(&mut comp.geometry.components);
            let has_primary = !comp.geometry.contours.is_empty()
                || !comp.geometry.regions.is_empty()
                || !comp.geometry.stroke_groups.is_empty()
                || !comp.geometry.texts.is_empty()
                || !comp.geometry.images.is_empty()
                || !comp.geometry.points.is_empty();
            if has_primary {
                let bounds = Self::compute_geometry_bounds(&comp.geometry);
                *scene_bounds = scene_bounds.union(bounds);
                occurrences.push(CadOccurrence {
                    key: comp_key.clone(),
                    entity: entity_id.clone(),
                    insert_path: insert_path.to_vec(),
                    transform,
                    style: comp_style.clone(),
                    geometry: comp.geometry,
                    bounds,
                    components: Vec::new(),
                    clip_polygons: clip_polygons.to_vec(),
                    clip_inversions: clip_inversions.to_vec(),
                });
            }
            if !sub_comps.is_empty() {
                Self::emit_components(
                    sub_comps,
                    entity_id,
                    insert_path,
                    transform,
                    &comp_style,
                    &comp_key,
                    clip_polygons,
                    clip_inversions,
                    options,
                    occurrences,
                    scene_bounds,
                );
            }
        }
    }
}
