use crate::DimensionSnapshotReader;
use netdxf::entities::DimensionBlock;
use netdxf::DxfDocument;
use netdxf_shadow::{Affine3, ObjectId, ShadowReader, ShadowSnapshot, Vec3};
use netdxf_shadow_geometry::{
    CadComponent, CadComponentStyle, CadGeometry, CadSceneBuilder, CadStyleSource,
    ICacheableEntityProjector, IEntityProjector, SceneOptions,
};
use netdxf_shadow_netdxf::{ShadowCaptureOptions, ShadowSession};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DimensionProjectionOptions {
    pub maximum_source_objects: usize,
    pub maximum_source_values: usize,
    pub maximum_depth: usize,
    pub maximum_generated_occurrences: usize,
    pub maximum_text_length: usize,
    pub culture_name: String,
    pub regenerate_missing_blocks: bool,
}

impl Default for DimensionProjectionOptions {
    fn default() -> Self {
        Self {
            maximum_source_objects: 4_096,
            maximum_source_values: 131_072,
            maximum_depth: 16,
            maximum_generated_occurrences: 16_384,
            maximum_text_length: 1_024,
            culture_name: "en-US".into(),
            regenerate_missing_blocks: true,
        }
    }
}

/// Projects DXF dimension entities into [`CadGeometry`] using existing or freshly synthesized
/// anonymous `*D` dimension block definitions (`netDxf.Shadow.Dimensions.DimensionEntityProjector`).
#[derive(Debug, Clone, Default)]
pub struct DimensionEntityProjector {
    pub options: DimensionProjectionOptions,
}

impl DimensionEntityProjector {
    pub fn new(options: DimensionProjectionOptions) -> Self {
        Self { options }
    }

    #[inline]
    pub fn revision(&self) -> i64 {
        1
    }

    pub fn try_project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        self.project(snapshot, entity_id)
    }
}

impl IEntityProjector for DimensionEntityProjector {
    fn project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        let reader = snapshot.read(entity_id.clone());
        if !reader.exists() || !DimensionSnapshotReader::is_dimension_type(reader.type_name()) {
            return None;
        }

        // First: if the snapshot already has a populated Block reference, project its entities directly.
        if let Some(block_id) = reader.field("Block").id() {
            let block_reader = snapshot.read(block_id.clone());
            let block_entities = block_reader.field("Entities").items();
            if !block_entities.is_empty() {
                let mut builder = CadSceneBuilder::new();
                let mut components = Vec::new();
                for (idx, ent) in block_entities
                    .iter()
                    .take(self.options.maximum_generated_occurrences)
                    .enumerate()
                {
                    if let Some(child_id) = ent.id() {
                        let scene = builder.build(
                            snapshot,
                            &SceneOptions {
                                root_entities: vec![child_id.clone()],
                                maximum_depth: self.options.maximum_depth,
                                maximum_occurrences: 64,
                                ..Default::default()
                            },
                        );
                        let child_reader = snapshot.read(child_id.clone());
                        let (color_src, lw_src, lt_src, inherit_layer) =
                            classify_style_sources(&child_reader);
                        for occ in scene.occurrences {
                            components.push(CadComponent {
                                key: format!("{}:block:{idx}", entity_id.0),
                                geometry: occ.geometry,
                                style: Some(CadComponentStyle {
                                    value: occ.style,
                                    color: color_src,
                                    lineweight: lw_src,
                                    linetype: lt_src,
                                    alpha: None,
                                    dashes: Vec::new(),
                                    dash_scale: 1.0,
                                    inherit_layer,
                                }),
                            });
                        }
                    }
                }
                if !components.is_empty() {
                    return Some(CadGeometry {
                        components,
                        ..Default::default()
                    });
                }
            }
        }

        // Second: if regenerate_missing_blocks is enabled, rehydrate the Dimension + DimensionStyle,
        // synthesize its anonymous block with `DimensionBlock::build`, capture via `ShadowSession`,
        // and project into `CadComponent`s.
        if !self.options.regenerate_missing_blocks {
            return Some(CadGeometry::default());
        }

        let (dim, style) = DimensionSnapshotReader::read(snapshot, &reader, &self.options)?;
        let block = DimensionBlock::build(&dim, &style, "*D_REGEN");
        let mut temp_doc = DxfDocument::new();
        for ent in block.entities {
            temp_doc.add_entity(ent);
        }

        let captured = ShadowSession::capture(
            &temp_doc,
            format!("dim:{}", entity_id.0),
            ShadowCaptureOptions::default(),
        );
        let mut builder = CadSceneBuilder::new();
        let scene = builder.build(
            &captured,
            &SceneOptions {
                maximum_depth: self.options.maximum_depth,
                maximum_occurrences: self.options.maximum_generated_occurrences,
                ..Default::default()
            },
        );

        let normal = Vec3::new(dim.common.normal.x, dim.common.normal.y, dim.common.normal.z);
        let ocs_to_wcs = if (normal - Vec3::UNIT_Z).length() > 1e-9 || dim.elevation.abs() > 1e-12 {
            let n = if normal.length() > 1e-12 {
                normal.normalized()
            } else {
                Vec3::UNIT_Z
            };
            Some(Affine3::object_coordinates(n) * Affine3::move_by(Vec3::new(0.0, 0.0, dim.elevation)))
        } else {
            None
        };

        let mut out = CadGeometry::default();
        for (idx, mut occ) in scene.occurrences.into_iter().enumerate() {
            if let Some(xf) = ocs_to_wcs {
                transform_cad_geometry(&mut occ.geometry, xf);
            }
            let src_reader = captured.read(occ.entity.clone());
            let (color_src, lw_src, lt_src, inherit_layer) = classify_style_sources(&src_reader);
            out.contours.extend(occ.geometry.contours.clone());
            out.regions.extend(occ.geometry.regions.clone());
            out.texts.extend(occ.geometry.texts.clone());
            out.points.extend(occ.geometry.points.clone());
            out.components.push(CadComponent {
                key: format!("{}:regen:{idx}", entity_id.0),
                geometry: occ.geometry,
                style: Some(CadComponentStyle {
                    value: occ.style,
                    color: color_src,
                    lineweight: lw_src,
                    linetype: lt_src,
                    alpha: None,
                    dashes: Vec::new(),
                    dash_scale: 1.0,
                    inherit_layer,
                }),
            });
        }
        Some(out)
    }
}

fn classify_style_sources(
    reader: &ShadowReader<'_>,
) -> (CadStyleSource, CadStyleSource, CadStyleSource, bool) {
    let color_field = reader.field("Color");
    let color_src = if color_field.exists() && color_field.field("IsByBlock").boolean(false) {
        CadStyleSource::ByBlock
    } else if !color_field.exists() || color_field.field("IsByLayer").boolean(false) {
        CadStyleSource::ByLayer
    } else {
        CadStyleSource::Explicit
    };

    let lw_raw = reader.field("Lineweight").number(-1.0).round() as i16;
    let lw_src = match lw_raw {
        -2 => CadStyleSource::ByBlock,
        -1 => CadStyleSource::ByLayer,
        _ => CadStyleSource::Explicit,
    };

    let lt_f = reader.field("Linetype");
    let lt_txt = lt_f.text();
    let lt_src = if lt_txt.eq_ignore_ascii_case("ByBlock") {
        CadStyleSource::ByBlock
    } else if lt_txt.is_empty() || lt_txt.eq_ignore_ascii_case("ByLayer") {
        CadStyleSource::ByLayer
    } else {
        CadStyleSource::Explicit
    };

    let layer_f = reader.field("Layer");
    let layer_txt = layer_f.text();
    let inherit_layer = layer_txt.is_empty() || layer_txt == "0";
    (color_src, lw_src, lt_src, inherit_layer)
}

fn transform_cad_geometry(geom: &mut CadGeometry, m: Affine3) {
    for c in &mut geom.contours {
        for curve in &mut c.curves {
            *curve = curve.transform(m);
        }
    }
    for r in &mut geom.regions {
        for c in &mut r.contours {
            for curve in &mut c.curves {
                *curve = curve.transform(m);
            }
        }
        if let Some(ref mut grad) = r.gradient {
            grad.frame = m * grad.frame;
        }
    }
    for sg in &mut geom.stroke_groups {
        for c in &mut sg.contours {
            for curve in &mut c.curves {
                *curve = curve.transform(m);
            }
        }
    }
    for t in &mut geom.texts {
        t.origin = m.point(t.origin);
        t.x_axis = m.direction(t.x_axis);
        t.y_axis = m.direction(t.y_axis);
    }
    for img in &mut geom.images {
        for c in &mut img.corners {
            *c = m.point(*c);
        }
        for p in &mut img.clip_polygon {
            *p = m.point(*p);
        }
    }
    for p in &mut geom.points {
        *p = m.point(*p);
    }
}

impl ICacheableEntityProjector for DimensionEntityProjector {
    fn projector_key(&self) -> &str {
        "dimensions"
    }
}
