#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowReader, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[allow(unused_imports)]
use std::f64::consts::TAU;
use std::sync::Arc;

/// Neutral ACI index 7 dark-background color matching C# `CadStyle.Default.Argb`.
const DEFAULT_NEUTRAL_ARGB: u32 = 0xFFE4_E8EF;

#[derive(Clone)]
struct CachedLayerInfo {
    visible: bool,
    argb: u32,
    transparency: i16,
    is_locked: bool,
    lineweight: i16,
    linetype: String,
}

#[derive(Clone)]
struct CachedLinetypeInfo {
    base_dashes: Vec<f64>,
    elements: Vec<CadLinetypeElement>,
    has_decorations: bool,
}

#[derive(Default)]
struct BuildCaches {
    layers: HashMap<String, Option<CachedLayerInfo>>,
    linetypes: HashMap<String, CachedLinetypeInfo>,
    block_geometries: HashMap<ObjectId, Option<Arc<CadGeometry>>>,
}

fn parse_matrix4x3(reader: &ShadowReader<'_>) -> Option<Affine3> {
    let items = reader.items();
    if items.len() < 12 {
        return None;
    }
    let mut m = [0.0f64; 12];
    for (i, item) in items.iter().take(12).enumerate() {
        let v = item.number(f64::NAN);
        if !v.is_finite() {
            return None;
        }
        m[i] = v;
    }
    Some(Affine3::new(
        Vec3::new(m[0], m[4], m[8]),
        Vec3::new(m[1], m[5], m[9]),
        Vec3::new(m[2], m[6], m[10]),
        Vec3::new(m[3], m[7], m[11]),
    ))
}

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

    fn resolve_layer_cached<'snap>(
        snapshot: &'snap ShadowSnapshot,
        effective_layer: &str,
        fallback_ref: &ShadowReader<'snap>,
        caches: &mut BuildCaches,
    ) -> Option<CachedLayerInfo> {
        if let Some(cached) = caches.layers.get(effective_layer) {
            return cached.clone();
        }
        let direct = snapshot.read(ObjectId::new(format!("O:Layer:{effective_layer}")));
        let layer_obj = if direct.exists() {
            direct
        } else {
            fallback_ref.clone()
        };
        let info = if layer_obj.exists() {
            let visible =
                layer_obj.field("IsVisible").boolean(true) && !layer_obj.field("IsFrozen").boolean(false);
            let raw_argb = layer_obj.field("ColorArgb").number(DEFAULT_NEUTRAL_ARGB as f64) as u32;
            let fallback_argb = if (raw_argb & 0x00FF_FFFF) == 0x00FF_FFFF {
                DEFAULT_NEUTRAL_ARGB
            } else {
                raw_argb
            };
            let argb = Self::resolve_color_from_struct(&layer_obj.field("Color"), raw_argb)
                .unwrap_or(fallback_argb);
            let transparency = layer_obj.field("Transparency").number(0.0) as i16;
            let is_locked = layer_obj.field("IsLocked").boolean(false);
            let lineweight = layer_obj.field("Lineweight").number(-3.0) as i16;
            let linetype = layer_obj.field("Linetype").text().to_string();
            Some(CachedLayerInfo {
                visible,
                argb,
                transparency,
                is_locked,
                lineweight,
                linetype,
            })
        } else {
            None
        };
        caches
            .layers
            .insert(effective_layer.to_string(), info.clone());
        info
    }

    fn resolve_linetype_cached(
        snapshot: &ShadowSnapshot,
        lt_name: &str,
        caches: &mut BuildCaches,
    ) -> CachedLinetypeInfo {
        if let Some(cached) = caches.linetypes.get(lt_name) {
            return cached.clone();
        }
        let lt_obj = snapshot.read(ObjectId::new(format!("O:Linetype:{lt_name}")));
        let info = if lt_obj.exists() {
            let segs = lt_obj.field("Segments").items();
            let mut base_dashes = Vec::with_capacity(segs.len());
            let mut elements = Vec::with_capacity(segs.len());
            let mut has_decorations = false;
            for seg in segs {
                let length = if seg.field("Length").exists() {
                    seg.field("Length").number(0.0)
                } else {
                    seg.number(0.0)
                };
                base_dashes.push(length);
                let decoration = match seg.type_name() {
                    "LinetypeTextSegment" => {
                        has_decorations = true;
                        let style = seg.field("Style");
                        let rot_field = seg.field("RotationType");
                        let rot_text = rot_field.text();
                        let rotation = if rot_text.eq_ignore_ascii_case("Absolute") {
                            CadLinetypeRotation::Absolute
                        } else if rot_text.eq_ignore_ascii_case("Relative") {
                            CadLinetypeRotation::Relative
                        } else {
                            CadLinetypeRotation::Upright
                        };
                        Some(CadLinetypeDecoration {
                            kind: CadLinetypeDecorationKind::Text,
                            content: seg.field("Text").text().to_string(),
                            resource: style.field("FontFile").text().to_string(),
                            big_font: style.field("BigFont").text().to_string(),
                            font_family: style.field("FontFamilyName").text().to_string(),
                            shape_number: 0,
                            rotation,
                            angle: seg.field("Rotation").number(0.0),
                            scale: seg.field("Scale").number(1.0),
                            offset: seg.field("Offset").vector(Vec3::ZERO),
                            style_height: style.field("Height").number(0.0),
                            width_factor: style.field("WidthFactor").number(1.0),
                            oblique_angle: style.field("ObliqueAngle").number(0.0),
                            is_backward: style.field("IsBackward").boolean(false),
                            is_upside_down: style.field("IsUpsideDown").boolean(false),
                            is_vertical: style.field("IsVertical").boolean(false),
                        })
                    }
                    "LinetypeShapeSegment" => {
                        has_decorations = true;
                        let style = seg.field("Style");
                        let rot_field = seg.field("RotationType");
                        let rot_text = rot_field.text();
                        let rotation = if rot_text.eq_ignore_ascii_case("Absolute") {
                            CadLinetypeRotation::Absolute
                        } else if rot_text.eq_ignore_ascii_case("Upright") {
                            CadLinetypeRotation::Upright
                        } else {
                            CadLinetypeRotation::Relative
                        };
                        Some(CadLinetypeDecoration {
                            kind: CadLinetypeDecorationKind::Shape,
                            content: seg.field("Name").text().to_string(),
                            resource: style.field("File").text().to_string(),
                            big_font: String::new(),
                            font_family: String::new(),
                            shape_number: seg.field("ShapeNumber").number(0.0) as i16,
                            rotation,
                            angle: seg.field("Rotation").number(0.0),
                            scale: seg.field("Scale").number(1.0),
                            offset: seg.field("Offset").vector(Vec3::ZERO),
                            style_height: 0.0,
                            width_factor: 1.0,
                            oblique_angle: 0.0,
                            is_backward: false,
                            is_upside_down: false,
                            is_vertical: false,
                        })
                    }
                    _ => None,
                };
                elements.push(CadLinetypeElement { length, decoration });
            }
            CachedLinetypeInfo {
                base_dashes,
                elements,
                has_decorations,
            }
        } else {
            CachedLinetypeInfo {
                base_dashes: Vec::new(),
                elements: Vec::new(),
                has_decorations: false,
            }
        };
        caches.linetypes.insert(lt_name.to_string(), info.clone());
        info
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_style<'snap>(
        snapshot: &'snap ShadowSnapshot,
        reader: &ShadowReader<'snap>,
        parent: Option<&CadStyle>,
        doc_lt_scale: f64,
        att_mode: i32,
        doc_plinegen: bool,
        default_alignment: CadLinetypeAlignment,
        caches: &mut BuildCaches,
    ) -> CadStyle {
        let mut layer_name = reader.field("Layer").text().to_string();
        if layer_name.is_empty() {
            layer_name = "0".to_string();
        }
        // CAD rule: entities on layer "0" inside a Block inherit the Insert's layer.
        let effective_layer = if layer_name == "0" {
            if let Some(p) = parent {
                p.layer.clone()
            } else {
                layer_name
            }
        } else {
            layer_name
        };

        let layer_info = Self::resolve_layer_cached(
            snapshot,
            &effective_layer,
            &reader.field("LayerRef"),
            caches,
        );

        let ty = reader.type_name();
        let entity_visible = if ty == "Attribute" {
            match att_mode {
                0 => false, // $ATTMODE = 0 (None): hide all attributes
                2 => true,  // $ATTMODE = 2 (All): show all attributes including hidden
                _ => reader.field("IsVisible").boolean(true) && !reader.field("IsHidden").boolean(false),
            }
        } else {
            reader.field("IsVisible").boolean(true)
        };
        let layer_visible = layer_info.as_ref().map_or(true, |li| li.visible);
        let parent_visible = parent.map_or(true, |p| p.visible);
        let visible = entity_visible && layer_visible && parent_visible;

        // Color resolution: explicit -> ByBlock (parent) -> ByLayer (layer) -> default neutral
        let ent_color = reader.field("Color");
        let is_by_block = ent_color.exists() && ent_color.field("IsByBlock").boolean(false);
        let is_by_layer = !ent_color.exists() || ent_color.field("IsByLayer").boolean(false);

        let mut argb = if is_by_block {
            parent.map_or(DEFAULT_NEUTRAL_ARGB, |p| p.argb)
        } else if is_by_layer {
            if let Some(ref li) = layer_info {
                li.argb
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
            layer_info.as_ref().map_or(0, |li| li.transparency)
        } else {
            ent_trans
        };
        if trans_pct > 0 {
            let clamped = trans_pct.clamp(0, 90) as f64;
            let alpha = ((1.0 - clamped / 100.0) * 255.0).round().clamp(16.0, 255.0) as u32;
            argb = (alpha << 24) | (argb & 0x00FF_FFFF);
        }
        // Locked-layer fade: attenuate alpha by 50% (matching CAD standard LAYLOCKFADECTL=50)
        if layer_info.as_ref().is_some_and(|li| li.is_locked) {
            let cur_a = ((argb >> 24) & 0xFF).max(1);
            let faded_a = cur_a.div_ceil(2).max(64);
            argb = (faded_a << 24) | (argb & 0x00FF_FFFF);
        }

        // Lineweight resolution (-1 ByLayer, -2 ByBlock, -3 Default 0.25mm, >=0 hundredths mm)
        let ent_lw = reader.field("Lineweight").number(-1.0) as i16;
        let lineweight = if ent_lw == -2 {
            parent.map_or(0.25, |p| p.lineweight)
        } else if ent_lw == -1 {
            let llw = layer_info.as_ref().map_or(-3, |li| li.lineweight);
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

        // Linetype resolution (ByLayer / ByBlock / named, including complex text/shape segments)
        let ent_lt_field = reader.field("Linetype");
        let ent_lt = ent_lt_field.text();
        let ent_lt_scale = reader.field("LinetypeScale").number(1.0).abs().max(1e-6);
        let eff_scale = ent_lt_scale * doc_lt_scale.abs().max(1e-6);
        let raw_n = reader.field("Normal").vector(Vec3::UNIT_Z);
        let ent_normal = if raw_n.length() > 1e-12 {
            raw_n.normalized()
        } else {
            Vec3::UNIT_Z
        };
        let (dashes, linetype) = if ent_lt.eq_ignore_ascii_case("ByBlock") {
            let d = parent.map_or_else(Vec::new, |p| {
                p.dashes.iter().map(|&d| d * ent_lt_scale).collect()
            });
            let lt = parent
                .and_then(|p| p.linetype.as_ref())
                .map(|lt| lt.multiply_scale(ent_lt_scale));
            (d, lt)
        } else {
            let lt_name = if ent_lt.is_empty() || ent_lt.eq_ignore_ascii_case("ByLayer") {
                layer_info
                    .as_ref()
                    .map(|li| li.linetype.clone())
                    .unwrap_or_default()
            } else {
                ent_lt.to_string()
            };
            if lt_name.is_empty() || lt_name.eq_ignore_ascii_case("Continuous") {
                (Vec::new(), None)
            } else {
                let lt_info = Self::resolve_linetype_cached(snapshot, &lt_name, caches);
                let scaled_dashes: Vec<f64> = lt_info
                    .base_dashes
                    .iter()
                    .map(|&d| d * eff_scale)
                    .collect();
                let cad_lt = if lt_info.has_decorations || !lt_info.elements.is_empty() {
                    Some(CadLinetype {
                        elements: lt_info.elements,
                        scale: eff_scale,
                        normal: ent_normal,
                    })
                } else {
                    None
                };
                (scaled_dashes, cad_lt)
            }
        };

        let alignment = if ty == "Polyline2D" || ty == "Polyline3D" {
            let lt_gen = if reader.field("LinetypeGeneration").exists() {
                reader.field("LinetypeGeneration").boolean(doc_plinegen)
            } else {
                doc_plinegen
            };
            if lt_gen {
                CadLinetypeAlignment::Continuous
            } else {
                CadLinetypeAlignment::PerSegment
            }
        } else {
            default_alignment
        };

        CadStyle {
            argb,
            lineweight,
            dashes,
            layer: effective_layer,
            visible,
            linetype,
            alignment,
        }
    }

    pub fn build(&mut self, snapshot: &ShadowSnapshot, options: &SceneOptions) -> CadScene {
        let mut occurrences = Vec::new();
        let mut scene_bounds = Bounds2::EMPTY;
        let doc = snapshot.document();
        let doc_lt_scale = doc.field("LtScale").number(1.0)
            * if options.linetype_scale.is_finite() && options.linetype_scale > 0.0 {
                options.linetype_scale
            } else {
                1.0
            };
        let doc_units = doc.field("InsUnits").number(0.0).round() as i32;
        let mirr_text_field = doc.field("MirrText");
        let mirr_text = mirr_text_field.boolean(false) || mirr_text_field.number(0.0) != 0.0;
        let att_mode = doc.field("AttMode").number(1.0).round() as i32;
        let plinegen_field = doc.field("PLineGen");
        let doc_plinegen = plinegen_field.boolean(false) || plinegen_field.number(0.0) != 0.0;
        let root_ids = Self::resolve_root_entities(snapshot, options);
        let mut active_blocks = Vec::new();
        let mut caches = BuildCaches::default();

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
                att_mode,
                doc_plinegen,
                options,
                &mut caches,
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
        let insert_det_2d = transform.x.x * transform.y.y - transform.x.y * transform.y.x;
        let insert_mirrored = insert_det_2d < -1e-12;
        for text in &mut geom.texts {
            text.origin = transform.point(text.origin);
            text.x_axis = transform.point(text.x_axis) - t_origin;
            text.y_axis = transform.point(text.y_axis) - t_origin;
            // Honor $MIRRTEXT == 0: keep text mirrored by an insert transform legible by restoring
            // right-handed basis and flipping the anchor edge, while preserving explicitly authored
            // IsBackward/IsUpsideDown text when the insert transform itself is not mirrored.
            if !mirr_text && insert_mirrored {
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
        for pt in &geom.points {
            bounds = bounds.include(*pt);
        }
        for c in &geom.contours {
            for curve in &c.curves {
                bounds = bounds.union(curve.bounds());
            }
        }
        for region in &geom.regions {
            for c in &region.contours {
                for curve in &c.curves {
                    bounds = bounds.union(curve.bounds());
                }
            }
        }
        for grp in &geom.stroke_groups {
            for c in &grp.contours {
                for curve in &c.curves {
                    bounds = bounds.union(curve.bounds());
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
            let approx_w = if txt.width > 1e-6 {
                txt.width
            } else {
                (txt.content.chars().count().clamp(1, 80) as f64)
                    * h
                    * 0.6
                    * txt.width_factor.max(0.1)
            };
            let al = txt.alignment.to_ascii_lowercase();
            let (x0, x1) = if al.contains("center") {
                (-approx_w * 0.5, approx_w * 0.5)
            } else if al.contains("right") {
                (-approx_w, 0.0)
            } else {
                (0.0, approx_w)
            };
            let (y0, y1) = if al.contains("top") {
                (-h, 0.0)
            } else if al.contains("middle") {
                (-h * 0.5, h * 0.5)
            } else {
                (0.0, h)
            };
            for x in [x0, x1] {
                for y in [y0, y1] {
                    bounds = bounds.include(txt.origin + txt.x_axis * x + txt.y_axis * y);
                }
            }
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
        att_mode: i32,
        doc_plinegen: bool,
        options: &SceneOptions,
        caches: &mut BuildCaches,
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
        let style = Self::resolve_style(
            snapshot,
            &reader,
            parent_style,
            doc_lt_scale,
            att_mode,
            doc_plinegen,
            options.linetype_alignment,
            caches,
        );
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
            let max_occ = options.maximum_occurrences.max(1);
            let raw_cols = reader.field("ColumnCount").number(1.0).round();
            let raw_rows = reader.field("RowCount").number(1.0).round();
            let cols = if raw_cols.is_finite() && raw_cols >= 1.0 {
                (raw_cols as usize).min(max_occ)
            } else {
                1
            };
            let rows = if raw_rows.is_finite() && raw_rows >= 1.0 {
                (raw_rows as usize).min(max_occ)
            } else {
                1
            };
            let col_sp = reader.field("ColumnSpacing").number(0.0);
            let row_sp = reader.field("RowSpacing").number(0.0);
            let rot_m = Affine3::rotate_z(rot);
            let attrs = reader.field("Attributes").items();

            let mut next_path = insert_path.to_vec();
            next_path.push(entity_id.clone());

            // Read optional Insert XCLIP / SPATIAL_FILTER clip boundary polygon (including
            // Origin, Normal, ClipBoundaryTransform, InverseInsertTransform, Inverted, and DisplayBoundary / $XCLIPFRAME)
            let mut insert_clip_local: Option<(Vec<Vec3>, bool, bool)> = None;
            let sf = reader.field("SpatialFilter");
            if sf.exists() && sf.field("Enabled").boolean(sf.field("IsClippingEnabled").boolean(true)) {
                let inverted = sf
                    .field("Inverted")
                    .boolean(sf.field("IsInverted").boolean(false));
                let xclip_frame_field = snapshot.document().field("XClipFrame");
                let display_boundary = if xclip_frame_field.exists() {
                    xclip_frame_field.number(0.0).round() as i32 != 0
                } else {
                    sf.field("DisplayBoundary").boolean(false)
                };
                let sf_origin = sf.field("Origin").vector(Vec3::ZERO);
                let sf_raw_n = sf.field("Normal").vector(Vec3::UNIT_Z);
                let sf_normal = if sf_raw_n.length() > 1e-12 {
                    sf_raw_n.normalized()
                } else {
                    Vec3::UNIT_Z
                };
                let sf_frame = Affine3::move_by(sf_origin) * Affine3::object_coordinates(sf_normal);
                let clip_xf = parse_matrix4x3(&sf.field("ClipBoundaryTransform"))
                    .or_else(|| parse_matrix4x3(&sf.field("BlockTransform")))
                    .unwrap_or(Affine3::IDENTITY);
                let inv_ins_xf = parse_matrix4x3(&sf.field("InverseInsertTransform"))
                    .unwrap_or(Affine3::IDENTITY);
                let clip_to_block = inv_ins_xf * clip_xf * sf_frame;
                let raw_pts: Vec<Vec3> = sf
                    .field("Boundary")
                    .items()
                    .iter()
                    .map(|p| p.vector(Vec3::ZERO))
                    .collect();
                let expanded_pts = if raw_pts.len() == 2 {
                    let a = raw_pts[0];
                    let b = raw_pts[1];
                    vec![
                        Vec3::xy(a.x, a.y),
                        Vec3::xy(b.x, a.y),
                        Vec3::xy(b.x, b.y),
                        Vec3::xy(a.x, b.y),
                    ]
                } else if raw_pts.len() >= 3 {
                    raw_pts
                } else {
                    Vec::new()
                };
                if expanded_pts.len() >= 3 {
                    let local_pts: Vec<Vec3> = expanded_pts
                        .into_iter()
                        .map(|p| clip_to_block.point(Vec3::xy(p.x, p.y)))
                        .collect();
                    insert_clip_local = Some((local_pts, inverted, display_boundary));
                }
            }

            if let Some(block_id) = block_reader.id() {
                if !active_blocks.contains(block_id) {
                    active_blocks.push(block_id.clone());
                    let children = block_reader.field("Entities").items();

                    let max_cells = max_occ;
                    let mut cell_iters = 0usize;
                    'minsert_cells: for r in 0..rows {
                        if occurrences.len() >= max_occ || cell_iters >= max_cells {
                            break;
                        }
                        for c in 0..cols {
                            if occurrences.len() >= max_occ || cell_iters >= max_cells {
                                break 'minsert_cells;
                            }
                            cell_iters += 1;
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
                            let mut child_clips = clip_polygons.to_vec();
                            let mut child_clip_inv = clip_inversions.to_vec();
                            if let Some((ref clip_local, inverted, display_boundary)) =
                                insert_clip_local
                            {
                                let clip_world: Vec<Vec3> =
                                    clip_local.iter().map(|&p| combined.point(p)).collect();
                                if display_boundary
                                    && clip_world.len() >= 3
                                    && occurrences.len() < max_occ
                                {
                                    let mut curves = Vec::with_capacity(clip_world.len());
                                    let mut cb = Bounds2::EMPTY;
                                    for i in 0..clip_world.len() {
                                        let a = clip_world[i];
                                        let b = clip_world[(i + 1) % clip_world.len()];
                                        cb = cb.include(a);
                                        curves.push(Curve3::Line(LineCurve { a, b }));
                                    }
                                    *scene_bounds = scene_bounds.union(cb);
                                    occurrences.push(CadOccurrence {
                                        key: format!("{cell_prefix}xclip-boundary"),
                                        entity: entity_id.clone(),
                                        insert_path: next_path.clone(),
                                        transform: Affine3::IDENTITY,
                                        style: style.clone(),
                                        geometry: CadGeometry {
                                            contours: vec![CadContour {
                                                curves,
                                                closed: true,
                                                restart_linetype_at_curves: false,
                                            }],
                                            ..Default::default()
                                        },
                                        bounds: cb,
                                        components: Vec::new(),
                                        clip_polygons: clip_polygons.to_vec(),
                                        clip_inversions: clip_inversions.to_vec(),
                                    });
                                }
                                child_clips.push(clip_world);
                                child_clip_inv.push(inverted);
                            }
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
                                        att_mode,
                                        doc_plinegen,
                                        options,
                                        caches,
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
                                        att_mode,
                                        doc_plinegen,
                                        options,
                                        caches,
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
                        att_mode,
                        doc_plinegen,
                        options,
                        caches,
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
                                    att_mode,
                                    doc_plinegen,
                                    options,
                                    caches,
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
            // Fallback: expand block-type table cells (`CellType == 2` / `BlockName`) scaled and
            // positioned into their cell bounds when no `*T` anonymous block was expanded above.
            if ty == "Table" || ty == "StoredTable" {
                let row_heights: Vec<f64> = reader
                    .field("RowHeights")
                    .items()
                    .iter()
                    .map(|r| r.number(5.0).max(0.5))
                    .collect();
                let col_widths: Vec<f64> = reader
                    .field("ColumnWidths")
                    .items()
                    .iter()
                    .map(|r| r.number(20.0).max(1.0))
                    .collect();
                let nrows = row_heights.len();
                let ncols = col_widths.len();
                if nrows > 0 && ncols > 0 {
                    let raw_n = reader.field("Normal").vector(Vec3::UNIT_Z);
                    let normal = if raw_n.length() > 1e-12 {
                        raw_n.normalized()
                    } else {
                        Vec3::UNIT_Z
                    };
                    let basis = Affine3::object_coordinates(normal);
                    let pos = reader.field("Position").vector(Vec3::ZERO);
                    let h_dir_raw = reader.field("HorizontalDirection").vector(basis.x);
                    let mut x_dir = if h_dir_raw.length() > 1e-12 {
                        h_dir_raw.normalized()
                    } else {
                        basis.x
                    };
                    let raw_y = Vec3::cross(basis.z, x_dir);
                    let y_dir = if raw_y.length() > 1e-9 {
                        raw_y.normalized()
                    } else {
                        x_dir = basis.x;
                        basis.y
                    };
                    let cell_basis = Affine3::new(x_dir, y_dir, basis.z, Vec3::ZERO);

                    let mut row_y = Vec::with_capacity(nrows + 1);
                    row_y.push(0.0);
                    for &rh in &row_heights {
                        row_y.push(*row_y.last().unwrap() + rh);
                    }
                    let mut col_x = Vec::with_capacity(ncols + 1);
                    col_x.push(0.0);
                    for &cw in &col_widths {
                        col_x.push(*col_x.last().unwrap() + cw);
                    }

                    let cell_items = reader.field("Cells").items();
                    let mut cell_grid: Vec<Option<usize>> = vec![None; nrows * ncols];
                    for (idx, cell) in cell_items.iter().enumerate() {
                        let (r, c) = if cell.field("Row").exists() || cell.field("Column").exists() {
                            (
                                cell.field("Row").number(0.0).round().max(0.0) as usize,
                                cell.field("Column").number(0.0).round().max(0.0) as usize,
                            )
                        } else {
                            (idx / ncols, idx % ncols)
                        };
                        if r < nrows && c < ncols {
                            cell_grid[r * ncols + c] = Some(idx);
                        }
                    }

                    let mut covered = vec![false; nrows * ncols];
                    let mut next_path = insert_path.to_vec();
                    next_path.push(entity_id.clone());

                    for r in 0..nrows {
                        for c in 0..ncols {
                            if covered[r * ncols + c] {
                                continue;
                            }
                            let Some(cell) = cell_grid[r * ncols + c].and_then(|i| cell_items.get(i))
                            else {
                                continue;
                            };
                            let r_span = (cell.field("RowSpan").number(1.0).round() as usize)
                                .max(1)
                                .min(nrows - r);
                            let c_span = (cell.field("ColumnSpan").number(1.0).round() as usize)
                                .max(1)
                                .min(ncols - c);
                            for dr in 0..r_span {
                                for dc in 0..c_span {
                                    if dr != 0 || dc != 0 {
                                        covered[(r + dr) * ncols + (c + dc)] = true;
                                    }
                                }
                            }
                            let cell_type = cell.field("CellType").number(1.0).round() as i32;
                            let block_name = cell.field("BlockName").text().to_string();
                            let block_field = cell.field("Block");
                            if cell_type != 2 && block_name.is_empty() && block_field.id().is_none()
                            {
                                continue;
                            }
                            let resolved_block_id = block_field.id().cloned().or_else(|| {
                                if block_name.is_empty() {
                                    None
                                } else {
                                    snapshot.document().field("Blocks").items().into_iter().find_map(
                                        |b| {
                                            if b.field("Name")
                                                .text()
                                                .eq_ignore_ascii_case(&block_name)
                                            {
                                                b.id().cloned()
                                            } else {
                                                None
                                            }
                                        },
                                    )
                                }
                            });
                            let Some(cell_blk_id) = resolved_block_id else {
                                continue;
                            };
                            if active_blocks.contains(&cell_blk_id) {
                                continue;
                            }
                            let blk_reader = snapshot.read(cell_blk_id.clone());
                            let blk_children = blk_reader.field("Entities").items();
                            if blk_children.is_empty() {
                                continue;
                            }

                            // Compute block local bounds to auto-fit and center inside cell rectangle.
                            let mut blk_bounds = Bounds2::EMPTY;
                            for child in &blk_children {
                                if let Some(cid) = child.id() {
                                    for projector in self.projectors.iter().rev() {
                                        if let Some(g) = projector.project(snapshot, cid) {
                                            blk_bounds =
                                                blk_bounds.union(Self::compute_geometry_bounds(&g));
                                            break;
                                        }
                                    }
                                }
                            }
                            let x0 = col_x[c];
                            let x1 = col_x[c + c_span];
                            let y0 = row_y[r];
                            let y1 = row_y[r + r_span];
                            let cw = (x1 - x0).max(1e-6);
                            let rh = (y1 - y0).max(1e-6);
                            let pad = cw.min(rh) * 0.08;
                            let avail_w = (cw - 2.0 * pad).max(1e-6);
                            let avail_h = (rh - 2.0 * pad).max(1e-6);
                            let explicit_scale = cell.field("BlockScale").number(0.0);
                            let auto_fit = cell.field("AutoFit").boolean(explicit_scale <= 1e-9);
                            let fit_scale = if !auto_fit && explicit_scale > 1e-9 && explicit_scale.is_finite() {
                                explicit_scale
                            } else if !blk_bounds.is_empty()
                                && (blk_bounds.width() > 1e-9 || blk_bounds.height() > 1e-9)
                            {
                                let sx = if blk_bounds.width() > 1e-9 {
                                    avail_w / blk_bounds.width()
                                } else {
                                    f64::INFINITY
                                };
                                let sy = if blk_bounds.height() > 1e-9 {
                                    avail_h / blk_bounds.height()
                                } else {
                                    f64::INFINITY
                                };
                                let s = sx.min(sy);
                                if s.is_finite() && s > 1e-9 { s } else { 1.0 }
                            } else {
                                1.0
                            };
                            let blk_center = if !blk_bounds.is_empty() {
                                Vec3::xy(
                                    0.5 * (blk_bounds.min_x + blk_bounds.max_x),
                                    0.5 * (blk_bounds.min_y + blk_bounds.max_y),
                                )
                            } else {
                                blk_reader.field("Origin").vector(Vec3::ZERO)
                            };
                            let cell_center =
                                pos + x_dir * (0.5 * (x0 + x1)) - y_dir * (0.5 * (y0 + y1));
                            let blk_rot = cell.field("BlockRotation").number(0.0);
                            let cell_xform = transform
                                * Affine3::move_by(cell_center)
                                * cell_basis
                                * Affine3::rotate_z(blk_rot)
                                * Affine3::scale(Vec3::new(fit_scale, fit_scale, fit_scale))
                                * Affine3::move_by(-blk_center);
                            let cell_prefix = if key_prefix.is_empty() {
                                format!("{}/cell[{r},{c}]/", entity_id.as_str())
                            } else {
                                format!("{key_prefix}{}/cell[{r},{c}]/", entity_id.as_str())
                            };
                            active_blocks.push(cell_blk_id);
                            for child in &blk_children {
                                if let Some(cid) = child.id() {
                                    self.emit_entity(
                                        snapshot,
                                        cid,
                                        cell_xform,
                                        Some(&style),
                                        &next_path,
                                        &cell_prefix,
                                        clip_polygons,
                                        clip_inversions,
                                        active_blocks,
                                        depth + 1,
                                        doc_lt_scale,
                                        parent_units,
                                        mirr_text,
                                        att_mode,
                                        doc_plinegen,
                                        options,
                                        caches,
                                        occurrences,
                                        scene_bounds,
                                    );
                                }
                            }
                            active_blocks.pop();
                        }
                    }
                }
            }
        }

        // 2b. MultiLeader block content expansion (in addition to leader lines projected below)
        if ty == "MultiLeader"
            && reader
                .field("ContentType")
                .text()
                .eq_ignore_ascii_case("Block")
        {
            let block_reader = reader.field("Block");
            if let Some(block_id) = block_reader.id() {
                if !active_blocks.contains(block_id) {
                    let children = block_reader.field("Entities").items();
                    if !children.is_empty() {
                        active_blocks.push(block_id.clone());
                        let mut next_path = insert_path.to_vec();
                        next_path.push(entity_id.clone());
                        let blk_loc = reader.field("BlockLocation").vector(Vec3::ZERO);
                        let blk_scale = reader
                            .field("BlockScale")
                            .vector(Vec3::new(1.0, 1.0, 1.0));
                        let blk_rot = reader.field("BlockRotation").number(0.0);
                        let raw_n = reader.field("Normal").vector(Vec3::UNIT_Z);
                        let normal = if raw_n.length() > 1e-12 {
                            raw_n.normalized()
                        } else {
                            Vec3::UNIT_Z
                        };
                        let blk_origin = block_reader.field("Origin").vector(Vec3::ZERO);
                        let local = Affine3::move_by(blk_loc)
                            * Affine3::object_coordinates(normal)
                            * Affine3::rotate_z(blk_rot)
                            * Affine3::scale(blk_scale)
                            * Affine3::move_by(-blk_origin);
                        let combined = transform * local;
                        let ml_prefix = if key_prefix.is_empty() {
                            format!("{}/block/", entity_id.as_str())
                        } else {
                            format!("{key_prefix}{}/block/", entity_id.as_str())
                        };
                        for child in &children {
                            if let Some(child_id) = child.id() {
                                self.emit_entity(
                                    snapshot,
                                    child_id,
                                    combined,
                                    Some(&style),
                                    &next_path,
                                    &ml_prefix,
                                    clip_polygons,
                                    clip_inversions,
                                    active_blocks,
                                    depth + 1,
                                    doc_lt_scale,
                                    parent_units,
                                    mirr_text,
                                    att_mode,
                                    doc_plinegen,
                                    options,
                                    caches,
                                    occurrences,
                                    scene_bounds,
                                );
                            }
                        }
                        // Bind MLeaderBlockAttribute values into block AttributeDefinitions
                        let ml_battrs = reader.field("BlockAttributes").items();
                        if !ml_battrs.is_empty() {
                            let mut by_handle: HashMap<String, String> = HashMap::new();
                            let mut by_index: HashMap<i32, String> = HashMap::new();
                            for ba in &ml_battrs {
                                let txt = ba.field("Text").text().to_string();
                                let h = ba.field("AttributeDefinitionHandle").text().to_ascii_uppercase();
                                if !h.is_empty() {
                                    by_handle.insert(h, txt.clone());
                                }
                                if ba.field("Index").exists() {
                                    by_index.insert(ba.field("Index").number(0.0).round() as i32, txt);
                                }
                            }
                            for (aidx, ad_ref) in block_reader.field("AttributeDefinitions").items().iter().enumerate() {
                                if occurrences.len() >= options.maximum_occurrences {
                                    break;
                                }
                                let Some(ad_id) = ad_ref.id() else {
                                    continue;
                                };
                                let ad_handle = ad_ref.field("Handle").text().to_ascii_uppercase();
                                let bound = (!ad_handle.is_empty())
                                    .then(|| by_handle.get(&ad_handle))
                                    .flatten()
                                    .or_else(|| by_index.get(&(aidx as i32)));
                                let Some(bound_text) = bound else {
                                    continue;
                                };
                                if let Some(mut src) = CadTextProjection::read_display_source(snapshot, ad_id) {
                                    src.text.content = bound_text.clone();
                                    let ad_style = Self::resolve_style(
                                        snapshot,
                                        ad_ref,
                                        Some(&style),
                                        doc_lt_scale,
                                        att_mode,
                                        doc_plinegen,
                                        options.linetype_alignment,
                                        caches,
                                    );
                                    if !ad_style.visible && !options.include_invisible {
                                        continue;
                                    }
                                    let mut geom = CadGeometry {
                                        texts: vec![src.text],
                                        ..Default::default()
                                    };
                                    Self::transform_geometry(&mut geom, combined, mirr_text);
                                    let bounds = Self::compute_geometry_bounds(&geom);
                                    *scene_bounds = scene_bounds.union(bounds);
                                    occurrences.push(CadOccurrence {
                                        key: format!("{ml_prefix}att/{}", ad_id.as_str()),
                                        entity: ad_id.clone(),
                                        insert_path: next_path.clone(),
                                        transform: combined,
                                        style: ad_style,
                                        geometry: geom,
                                        bounds,
                                        components: Vec::new(),
                                        clip_polygons: clip_polygons.to_vec(),
                                        clip_inversions: clip_inversions.to_vec(),
                                    });
                                }
                            }
                        }
                        active_blocks.pop();
                    }
                }
            }
        }

        // 3. Standard / custom projector pipeline (with per-build local Arc<CadGeometry> cache
        // for entities inside blocks/Insert/MInsert, eliminating redundant projections across instances)
        let projected: Option<CadGeometry> = if depth > 0 {
            if let Some(cached) = caches.block_geometries.get(entity_id) {
                self.cache_stats.projection_hits += 1;
                cached.as_ref().map(|arc| (**arc).clone())
            } else {
                let mut found = None;
                for projector in self.projectors.iter().rev() {
                    if let Some(geom) = projector.project(snapshot, entity_id) {
                        found = Some(Arc::new(geom));
                        break;
                    }
                }
                let result = found.as_ref().map(|arc| (**arc).clone());
                caches.block_geometries.insert(entity_id.clone(), found);
                self.cache_stats.projections += 1;
                result
            }
        } else {
            let mut found = None;
            for projector in self.projectors.iter().rev() {
                if let Some(geom) = projector.project(snapshot, entity_id) {
                    found = Some(geom);
                    self.cache_stats.projections += 1;
                    break;
                }
            }
            found
        };

        if let Some(mut geom) = projected {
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
            self.build_stats.roots_projected += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrtext_zero_preserves_authored_backward_text_but_unmirrors_mirrored_insert() {
        let mut backward = CadGeometry {
            texts: vec![CadText {
                content: "BACK".into(),
                origin: Vec3::ZERO,
                x_axis: Vec3::new(-1.0, 0.0, 0.0),
                y_axis: Vec3::new(0.0, 1.0, 0.0),
                height: 2.5,
                alignment: "BaselineLeft".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        // Non-mirrored translation must NOT un-mirror authored IsBackward text
        CadSceneBuilder::transform_geometry(&mut backward, Affine3::move_by(Vec3::xy(10.0, 5.0)), false);
        assert!(backward.texts[0].x_axis.x < 0.0, "authored backward text should remain mirrored");

        let mut normal_in_mirrored_insert = CadGeometry {
            texts: vec![CadText {
                content: "NORM".into(),
                origin: Vec3::ZERO,
                x_axis: Vec3::UNIT_X,
                y_axis: Vec3::UNIT_Y,
                height: 2.5,
                alignment: "BaselineLeft".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        // Mirrored insert (negative X scale) MUST un-mirror when MIRRTEXT == 0
        CadSceneBuilder::transform_geometry(
            &mut normal_in_mirrored_insert,
            Affine3::scale(Vec3::new(-1.0, 1.0, 1.0)),
            false,
        );
        assert!(
            normal_in_mirrored_insert.texts[0].x_axis.x > 0.0,
            "insert-mirrored text should be un-mirrored when MIRRTEXT=0"
        );
        assert_eq!(normal_in_mirrored_insert.texts[0].alignment, "BaselineRight");
    }
}
