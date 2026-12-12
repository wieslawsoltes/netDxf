use crate::shadow_capture::ShadowCaptureOptions;
use crate::shadow_source_validation_mode::ShadowSourceValidationMode;
use netdxf::entities::{
    AcisEntityData, Attribute, AttributeFlags, EntityObject, HatchBoundaryPathEdge, HatchFillType,
    HatchStyle, ImageDisplayFlags, MLineFlags, MTextBackgroundFillFlags, SplineTypeFlags,
    UnderlayDisplayFlags, UnderlayType,
};
use netdxf::header::{HeaderVariableValue, HeaderVariables};
use netdxf::objects::{DxfDatabaseObjectPayload, MLineStyleFlags};
use netdxf::tables::{DimensionStyleOverrideValue, LinetypeSegment};
use netdxf::{AciColor, DxfDocument, Lineweight, Transparency, Vector3};
use netdxf_shadow::{
    IShadowGraphStore, IShadowStore, ObjectId, ShadowEditBatch, ShadowGraphPatch,
    ShadowMemoryStore, ShadowObject, ShadowObjectKind, ShadowResult, ShadowSnapshot, ShadowValue,
    Structure, Vec3,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

fn to_v3(v: Vector3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn color_to_argb(c: AciColor) -> u32 {
    let [r, g, b] = c.to_rgb();
    0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn capture_color_struct(c: AciColor) -> ShadowValue {
    let [r, g, b] = c.to_rgb();
    let mut fields = BTreeMap::new();
    fields.insert("Index".into(), ShadowValue::from_f64(c.index as f64));
    fields.insert("R".into(), ShadowValue::from_f64(r as f64));
    fields.insert("G".into(), ShadowValue::from_f64(g as f64));
    fields.insert("B".into(), ShadowValue::from_f64(b as f64));
    fields.insert("UseTrueColor".into(), ShadowValue::from_bool(c.use_true_color));
    fields.insert(
        "IsByLayer".into(),
        ShadowValue::from_bool(!c.use_true_color && c.index == 256),
    );
    fields.insert(
        "IsByBlock".into(),
        ShadowValue::from_bool(!c.use_true_color && c.index == 0),
    );
    ShadowValue::Structure(Structure {
        type_name: "netDxf.AciColor".into(),
        fields,
    })
}

fn lineweight_raw(lw: Lineweight) -> i16 {
    lw as i16
}

fn transparency_raw(t: Transparency) -> i16 {
    t.value()
}

fn read_custom_header_i32(vars: &HeaderVariables, name: &str) -> Option<i32> {
    let hv = vars.try_get_custom_variable(name)?;
    match &hv.value {
        HeaderVariableValue::Int16(v) => Some(*v as i32),
        HeaderVariableValue::Int32(v) => Some(*v),
        HeaderVariableValue::Int64(v) => Some(*v as i32),
        HeaderVariableValue::Float(v) => v.is_finite().then_some(v.round() as i32),
        HeaderVariableValue::Bool(v) => Some(if *v { 1 } else { 0 }),
        HeaderVariableValue::String(s) => s.trim().parse::<i32>().ok(),
        HeaderVariableValue::Vector3(_) => None,
    }
}

fn capture_acis_metadata(acis: &AcisEntityData, props: &mut BTreeMap<String, ShadowValue>) {
    props.insert(
        "ModelerFormatVersion".into(),
        ShadowValue::from_f64(acis.modeler_format_version as f64),
    );
    let sat_lines = acis.sat_lines();
    props.insert("SatLineCount".into(), ShadowValue::from_f64(sat_lines.len() as f64));
    props.insert(
        "HasAcisData".into(),
        ShadowValue::from_bool(!sat_lines.is_empty() || !acis.encoded_sat_chunks().is_empty()),
    );
    // Extract approximate 3D bounding box from ACIS SAT `point` records (`point ... $ x y z #`).
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    let mut found = false;
    for line in sat_lines {
        let trimmed = line.trim_start();
        if !trimmed.starts_with("point ") {
            continue;
        }
        let body = trimmed.trim_end_matches('#').trim();
        let tokens: Vec<&str> = body.split_whitespace().collect();
        if tokens.len() >= 3 {
            let n = tokens.len();
            if let (Ok(x), Ok(y), Ok(z)) = (
                tokens[n - 3].parse::<f64>(),
                tokens[n - 2].parse::<f64>(),
                tokens[n - 1].parse::<f64>(),
            ) {
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    min_z = min_z.min(z);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    max_z = max_z.max(z);
                    found = true;
                }
            }
        }
    }
    if found {
        props.insert(
            "AcisBoundsMin".into(),
            ShadowValue::from_vec3(Vec3::new(min_x, min_y, min_z), false),
        );
        props.insert(
            "AcisBoundsMax".into(),
            ShadowValue::from_vec3(Vec3::new(max_x, max_y, max_z), false),
        );
    }
}

struct MLineStyleCapture {
    elements: Vec<(f64, u32, String)>,
    flags: i16,
    start_angle: f64,
    end_angle: f64,
    fill_on: bool,
    fill_argb: u32,
}

#[derive(Clone)]
struct MLeaderStyleCapture {
    landing_gap: f64,
    arrow_head_name: Option<String>,
}

#[derive(Clone)]
struct SpatialFilterCapture {
    enabled: bool,
    inverted: bool,
    display_boundary: bool,
    origin: Vec3,
    normal: Vec3,
    block_transform: [f64; 12],
    inverse_insert_transform: [f64; 12],
    boundary: Vec<Vec3>,
}

struct CaptureLookup {
    layers: HashMap<String, String>,
    blocks: HashMap<String, String>,
    block_handles: HashMap<String, String>,
    linetypes: HashMap<String, String>,
    text_styles: HashMap<String, String>,
    shape_styles: HashMap<String, (String, String)>,
    dimension_styles: HashMap<String, String>,
    mleader_styles: HashMap<String, MLeaderStyleCapture>,
    image_defs: HashMap<String, (String, f64, f64)>,
    mline_styles: HashMap<String, MLineStyleCapture>,
    spatial_filters: HashMap<String, SpatialFilterCapture>,
    handle_to_object_id: HashMap<String, ObjectId>,
}

impl CaptureLookup {
    fn from_doc(doc: &DxfDocument) -> Self {
        let mut layers = HashMap::new();
        for l in doc.layers.iter() {
            layers.insert(l.table.name.to_ascii_lowercase(), l.table.name.clone());
        }
        let mut blocks = HashMap::new();
        let mut block_handles = HashMap::new();
        for b in doc.blocks.iter() {
            blocks.insert(b.table.name.to_ascii_lowercase(), b.table.name.clone());
            if let Some(ref h) = b.table.object.handle {
                if !h.is_empty() {
                    block_handles.insert(h.to_ascii_uppercase(), b.table.name.clone());
                }
            }
            if let Some(ref h) = b.record.object.handle {
                if !h.is_empty() {
                    block_handles.insert(h.to_ascii_uppercase(), b.table.name.clone());
                }
            }
        }
        let mut linetypes = HashMap::new();
        for lt in doc.linetypes.iter() {
            linetypes.insert(lt.table.name.to_ascii_lowercase(), lt.table.name.clone());
        }
        let mut text_styles = HashMap::new();
        for ts in doc.text_styles.iter() {
            text_styles.insert(ts.table.name.to_ascii_lowercase(), ts.table.name.clone());
        }
        let mut shape_styles = HashMap::new();
        for ss in doc.shape_styles.iter() {
            shape_styles.insert(
                ss.table.name.to_ascii_lowercase(),
                (ss.table.name.clone(), ss.file.clone()),
            );
            if !ss.file.is_empty() {
                shape_styles
                    .entry(ss.file.to_ascii_lowercase())
                    .or_insert_with(|| (ss.table.name.clone(), ss.file.clone()));
            }
        }
        let mut dimension_styles = HashMap::new();
        for ds in doc.dimension_styles.iter() {
            dimension_styles.insert(ds.table.name.to_ascii_lowercase(), ds.table.name.clone());
        }
        let mut mleader_styles = HashMap::new();
        for mls in doc.mleader_styles.iter() {
            let arrow_head_name = mls
                .arrow_head_handle
                .as_deref()
                .and_then(|h| block_handles.get(&h.to_ascii_uppercase()).cloned());
            mleader_styles.insert(
                mls.table.name.to_ascii_lowercase(),
                MLeaderStyleCapture {
                    landing_gap: mls.landing_gap,
                    arrow_head_name,
                },
            );
        }
        let mut image_defs = HashMap::new();
        for idef in doc.image_definitions.iter() {
            image_defs.insert(
                idef.table.name.to_ascii_lowercase(),
                (
                    idef.file.clone(),
                    (idef.width.max(1)) as f64,
                    (idef.height.max(1)) as f64,
                ),
            );
        }
        let mut mline_styles = HashMap::new();
        for ms in doc.mline_styles.iter() {
            let elements: Vec<(f64, u32, String)> = ms
                .elements
                .iter()
                .map(|e| {
                    let argb = if !e.color.use_true_color
                        && (e.color.index == 256 || e.color.index == 0)
                    {
                        0
                    } else {
                        color_to_argb(e.color)
                    };
                    (e.offset, argb, e.linetype.clone())
                })
                .collect();
            let fill_on = ms.flags.contains(MLineStyleFlags::FILL_ON);
            let fill_argb = if !ms.fill_color.use_true_color
                && (ms.fill_color.index == 256 || ms.fill_color.index == 0)
            {
                0
            } else {
                color_to_argb(ms.fill_color)
            };
            mline_styles.insert(
                ms.table.name.to_ascii_lowercase(),
                MLineStyleCapture {
                    elements,
                    flags: ms.flags.bits(),
                    start_angle: ms.start_angle,
                    end_angle: ms.end_angle,
                    fill_on,
                    fill_argb,
                },
            );
        }
        // Pre-map all entity handles (Model Space + Paper Space / Block entities) to their ObjectIds
        // so Viewport.ClippingBoundary and cross-entity references resolve to the exact captured node.
        let mut handle_to_object_id = HashMap::new();
        for block in doc.blocks.iter() {
            if block.table.name.eq_ignore_ascii_case("*Model_Space") {
                continue;
            }
            for (bidx, bent) in block.entities.iter().enumerate() {
                if let Some(h) = bent.common().object.handle.as_deref() {
                    if !h.is_empty() {
                        handle_to_object_id.insert(
                            h.to_ascii_uppercase(),
                            ObjectId::new(format!("O:BlockEntity:{}:{bidx}", block.table.name)),
                        );
                    }
                }
            }
        }
        for entity in doc.entities.iter() {
            if let Some(h) = entity.common().object.handle.as_deref() {
                if !h.is_empty() {
                    handle_to_object_id
                        .entry(h.to_ascii_uppercase())
                        .or_insert_with(|| ObjectId::new(format!("H:{h}")));
                }
            }
        }
        // Index SPATIAL_FILTER objects by owning Insert handle (direct or via extension dictionary)
        let mut owner_map: HashMap<String, String> = HashMap::new();
        for rec in doc.object_database.items() {
            if let Some(ref ow) = rec.owner_handle {
                owner_map.insert(rec.handle.to_ascii_uppercase(), ow.to_ascii_uppercase());
            }
        }
        let mut spatial_filters = HashMap::new();
        for rec in doc.object_database.items() {
            if let DxfDatabaseObjectPayload::SpatialFilter(sf) = &rec.payload {
                let pts: Vec<Vec3> = sf
                    .boundary_points
                    .iter()
                    .map(|p| Vec3::xy(p.x, p.y))
                    .collect();
                if pts.len() >= 2 {
                    let cap = SpatialFilterCapture {
                        enabled: sf.is_clipping_enabled,
                        inverted: sf.is_inverted,
                        display_boundary: sf.display_boundary,
                        origin: to_v3(sf.origin),
                        normal: to_v3(sf.extrusion_direction),
                        block_transform: sf.block_transform,
                        inverse_insert_transform: sf.inverse_block_transform,
                        boundary: pts,
                    };
                    let mut cur = rec.owner_handle.as_deref().map(|s| s.to_ascii_uppercase());
                    for _ in 0..4 {
                        if let Some(ref h) = cur {
                            spatial_filters
                                .entry(h.clone())
                                .or_insert_with(|| cap.clone());
                            cur = owner_map.get(h).cloned();
                        } else {
                            break;
                        }
                    }
                }
            }
        }
        Self {
            layers,
            blocks,
            block_handles,
            linetypes,
            text_styles,
            shape_styles,
            dimension_styles,
            mleader_styles,
            image_defs,
            mline_styles,
            spatial_filters,
            handle_to_object_id,
        }
    }

    fn canonical_dimension_style<'a>(&'a self, name: &'a str) -> &'a str {
        self.dimension_styles
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(name)
    }

    fn canonical_layer<'a>(&'a self, name: &'a str) -> &'a str {
        self.layers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(name)
    }

    fn canonical_block<'a>(&'a self, name: &'a str) -> &'a str {
        self.blocks
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(name)
    }

    fn canonical_linetype<'a>(&'a self, name: &'a str) -> &'a str {
        self.linetypes
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(name)
    }

    fn canonical_text_style<'a>(&'a self, name: &'a str) -> &'a str {
        self.text_styles
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(name)
    }
}

/// Live `netdxf::DxfDocument` session backed by an immutable [`ShadowSnapshot`] store.
pub struct ShadowSession {
    store: ShadowMemoryStore,
    pub validation_mode: ShadowSourceValidationMode,
    pub capture_options: ShadowCaptureOptions,
}

impl ShadowSession {
    pub fn object_factories(&self) -> crate::shadow_object_factories::ShadowObjectFactories {
        crate::shadow_object_factories::ShadowObjectFactories
    }

    pub fn from_document(
        doc: &DxfDocument,
        document_id: impl Into<String>,
        options: ShadowCaptureOptions,
    ) -> Self {
        let snapshot = Self::capture(doc, document_id, options);
        Self {
            store: ShadowMemoryStore::new(snapshot),
            validation_mode: ShadowSourceValidationMode::Strict,
            capture_options: options,
        }
    }

    /// Captures entities, layers, linetypes, text styles, blocks, layouts, and document metadata
    /// from `doc` into an immutable [`ShadowSnapshot`].
    pub fn capture(
        doc: &DxfDocument,
        document_id: impl Into<String>,
        options: ShadowCaptureOptions,
    ) -> ShadowSnapshot {
        let root_id = ObjectId::new("O:Document");
        let mut objects: BTreeMap<ObjectId, Arc<ShadowObject>> = BTreeMap::new();
        let mut entity_ids: BTreeSet<ObjectId> = BTreeSet::new();
        let lookup = CaptureLookup::from_doc(doc);

        // 1a. Capture shape styles
        for ss in doc.shape_styles.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = ObjectId::new(format!("O:ShapeStyle:{}", ss.table.name));
            let mut props = BTreeMap::new();
            props.insert("Name".into(), ShadowValue::from_string(ss.table.name.clone()));
            props.insert("File".into(), ShadowValue::from_string(ss.file.clone()));
            props.insert("Size".into(), ShadowValue::from_f64(ss.size));
            props.insert("WidthFactor".into(), ShadowValue::from_f64(ss.width_factor));
            props.insert("ObliqueAngle".into(), ShadowValue::from_f64(ss.oblique_angle));
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            objects.insert(
                id.clone(),
                Arc::new(ShadowObject {
                    id,
                    type_name: "netDxf.Tables.ShapeStyle".into(),
                    kind: ShadowObjectKind::TABLE,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 1. Capture linetypes (including full Simple / Text / Shape complex segments)
        let mut linetype_refs = Vec::new();
        for lt in doc.linetypes.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = ObjectId::new(format!("O:Linetype:{}", lt.table.name));
            let mut props = BTreeMap::new();
            props.insert("Name".into(), ShadowValue::from_string(lt.table.name.clone()));
            props.insert("Description".into(), ShadowValue::from_string(lt.description.clone()));
            let segs: Vec<ShadowValue> = lt
                .segments
                .iter()
                .map(|s| match s {
                    LinetypeSegment::Simple { length } => {
                        let mut sf = BTreeMap::new();
                        sf.insert("Length".into(), ShadowValue::from_f64(*length));
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Tables.LinetypeSimpleSegment".into(),
                            fields: sf,
                        })
                    }
                    LinetypeSegment::Text {
                        length,
                        text,
                        style,
                        offset,
                        rotation_type,
                        rotation,
                        scale,
                    } => {
                        let mut sf = BTreeMap::new();
                        sf.insert("Length".into(), ShadowValue::from_f64(*length));
                        sf.insert("Text".into(), ShadowValue::from_string(text.clone()));
                        let ts_canon = lookup.canonical_text_style(style);
                        sf.insert(
                            "Style".into(),
                            ShadowValue::reference(ObjectId::new(format!(
                                "O:TextStyle:{ts_canon}"
                            ))),
                        );
                        sf.insert("Scale".into(), ShadowValue::from_f64(*scale));
                        sf.insert(
                            "Offset".into(),
                            ShadowValue::from_vec3(Vec3::xy(offset.x, offset.y), true),
                        );
                        sf.insert("Rotation".into(), ShadowValue::from_f64(*rotation));
                        sf.insert(
                            "RotationType".into(),
                            ShadowValue::from_string(format!("{rotation_type:?}")),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Tables.LinetypeTextSegment".into(),
                            fields: sf,
                        })
                    }
                    LinetypeSegment::Shape {
                        length,
                        name,
                        shape_number,
                        style,
                        offset,
                        rotation_type,
                        rotation,
                        scale,
                    } => {
                        let mut sf = BTreeMap::new();
                        sf.insert("Length".into(), ShadowValue::from_f64(*length));
                        sf.insert("Name".into(), ShadowValue::from_string(name.clone()));
                        sf.insert(
                            "ShapeNumber".into(),
                            ShadowValue::from_f64(*shape_number as f64),
                        );
                        let style_val = if let Some((canon_name, _)) =
                            lookup.shape_styles.get(&style.to_ascii_lowercase())
                        {
                            ShadowValue::reference(ObjectId::new(format!(
                                "O:ShapeStyle:{canon_name}"
                            )))
                        } else {
                            let mut ss_fields = BTreeMap::new();
                            ss_fields.insert("Name".into(), ShadowValue::from_string(style.clone()));
                            ss_fields.insert("File".into(), ShadowValue::from_string(style.clone()));
                            ShadowValue::Structure(Structure {
                                type_name: "netDxf.Tables.ShapeStyle".into(),
                                fields: ss_fields,
                            })
                        };
                        sf.insert("Style".into(), style_val);
                        sf.insert("Scale".into(), ShadowValue::from_f64(*scale));
                        sf.insert(
                            "Offset".into(),
                            ShadowValue::from_vec3(Vec3::xy(offset.x, offset.y), true),
                        );
                        sf.insert("Rotation".into(), ShadowValue::from_f64(*rotation));
                        sf.insert(
                            "RotationType".into(),
                            ShadowValue::from_string(format!("{rotation_type:?}")),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Tables.LinetypeShapeSegment".into(),
                            fields: sf,
                        })
                    }
                })
                .collect();
            props.insert("Segments".into(), ShadowValue::sequence(segs));
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            linetype_refs.push(ShadowValue::reference(id.clone()));
            objects.insert(
                id.clone(),
                Arc::new(ShadowObject {
                    id,
                    type_name: "netDxf.Tables.Linetype".into(),
                    kind: ShadowObjectKind::TABLE,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 2. Capture text styles
        let mut text_style_refs = Vec::new();
        for ts in doc.text_styles.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = ObjectId::new(format!("O:TextStyle:{}", ts.table.name));
            let mut props = BTreeMap::new();
            props.insert("Name".into(), ShadowValue::from_string(ts.table.name.clone()));
            props.insert("FontFile".into(), ShadowValue::from_string(ts.font_file.clone()));
            props.insert(
                "FontFamilyName".into(),
                ShadowValue::from_string(ts.font_family_name.clone()),
            );
            props.insert("BigFont".into(), ShadowValue::from_string(ts.big_font.clone()));
            props.insert("Height".into(), ShadowValue::from_f64(ts.height));
            props.insert("WidthFactor".into(), ShadowValue::from_f64(ts.width_factor));
            props.insert("ObliqueAngle".into(), ShadowValue::from_f64(ts.oblique_angle));
            props.insert("IsBackward".into(), ShadowValue::from_bool(ts.is_backward));
            props.insert("IsUpsideDown".into(), ShadowValue::from_bool(ts.is_upside_down));
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            text_style_refs.push(ShadowValue::reference(id.clone()));
            objects.insert(
                id.clone(),
                Arc::new(ShadowObject {
                    id,
                    type_name: "netDxf.Tables.TextStyle".into(),
                    kind: ShadowObjectKind::TABLE,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 2b. Capture dimension styles
        let mut dim_style_refs = Vec::new();
        for ds in doc.dimension_styles.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = ObjectId::new(format!("O:DimensionStyle:{}", ds.table.name));
            let mut props = BTreeMap::new();
            props.insert("Name".into(), ShadowValue::from_string(ds.table.name.clone()));
            props.insert("DimScaleOverall".into(), ShadowValue::from_f64(ds.dim_scale_overall));
            props.insert("ArrowSize".into(), ShadowValue::from_f64(ds.arrow_size));
            props.insert("TextHeight".into(), ShadowValue::from_f64(ds.text_height));
            props.insert("TextOffset".into(), ShadowValue::from_f64(ds.text_offset));
            props.insert("ExtLineOffset".into(), ShadowValue::from_f64(ds.ext_line_offset));
            props.insert("ExtLineExtend".into(), ShadowValue::from_f64(ds.ext_line_extend));
            props.insert("DimLineExtend".into(), ShadowValue::from_f64(ds.dim_line_extend));
            props.insert("ExtLine1Off".into(), ShadowValue::from_bool(ds.ext_line1_off));
            props.insert("ExtLine2Off".into(), ShadowValue::from_bool(ds.ext_line2_off));
            props.insert("DimLine1Off".into(), ShadowValue::from_bool(ds.dim_line1_off));
            props.insert("DimLine2Off".into(), ShadowValue::from_bool(ds.dim_line2_off));
            props.insert("DimLineColor".into(), capture_color_struct(ds.dim_line_color));
            props.insert("ExtLineColor".into(), capture_color_struct(ds.ext_line_color));
            props.insert("TextColor".into(), capture_color_struct(ds.text_color));
            props.insert(
                "LengthPrecision".into(),
                ShadowValue::from_f64(ds.length_precision as f64),
            );
            props.insert(
                "DimScaleLinear".into(),
                ShadowValue::from_f64(ds.dim_scale_linear),
            );
            props.insert("DimPrefix".into(), ShadowValue::from_string(ds.dim_prefix.clone()));
            props.insert("DimSuffix".into(), ShadowValue::from_string(ds.dim_suffix.clone()));
            if let Some(ref a1) = ds.dim_arrow1 {
                props.insert("DimArrow1".into(), ShadowValue::from_string(a1.clone()));
            }
            if let Some(ref a2) = ds.dim_arrow2 {
                props.insert("DimArrow2".into(), ShadowValue::from_string(a2.clone()));
            }
            if let Some(ref la) = ds.leader_arrow {
                props.insert("LeaderArrow".into(), ShadowValue::from_string(la.clone()));
            }
            props.insert("TickSize".into(), ShadowValue::from_f64(ds.tick_size_value));
            let ts_canon = lookup.canonical_text_style(&ds.text_style);
            props.insert(
                "TextStyle".into(),
                ShadowValue::from_string(ts_canon.to_string()),
            );
            props.insert(
                "TextVerticalPlacement".into(),
                ShadowValue::from_string(format!("{:?}", ds.text_vertical_placement)),
            );
            props.insert(
                "TextHorizontalPlacement".into(),
                ShadowValue::from_string(format!("{:?}", ds.text_horizontal_placement)),
            );
            props.insert(
                "TextInsideHorizontal".into(),
                ShadowValue::from_bool(ds.text_inside_horizontal),
            );
            props.insert(
                "TextOutsideHorizontal".into(),
                ShadowValue::from_bool(ds.text_outside_horizontal),
            );
            if let Some(tfc) = ds.text_fill_color {
                props.insert("TextFillColor".into(), capture_color_struct(tfc));
            }
            props.insert(
                "DimLengthUnits".into(),
                ShadowValue::from_string(format!("{:?}", ds.dim_length_units)),
            );
            props.insert(
                "DimAngularUnits".into(),
                ShadowValue::from_string(format!("{:?}", ds.dim_angular_units)),
            );
            props.insert(
                "AngularPrecision".into(),
                ShadowValue::from_f64(ds.angular_precision as f64),
            );
            props.insert(
                "DecimalSeparator".into(),
                ShadowValue::from_string(ds.decimal_separator.to_string()),
            );
            props.insert(
                "SuppressLinearLeadingZeros".into(),
                ShadowValue::from_bool(ds.suppress_linear_leading_zeros),
            );
            props.insert(
                "SuppressLinearTrailingZeros".into(),
                ShadowValue::from_bool(ds.suppress_linear_trailing_zeros),
            );
            props.insert(
                "SuppressAngularLeadingZeros".into(),
                ShadowValue::from_bool(ds.suppress_angular_leading_zeros),
            );
            props.insert(
                "SuppressAngularTrailingZeros".into(),
                ShadowValue::from_bool(ds.suppress_angular_trailing_zeros),
            );
            props.insert(
                "SuppressZeroFeet".into(),
                ShadowValue::from_bool(ds.suppress_zero_feet),
            );
            props.insert(
                "SuppressZeroInches".into(),
                ShadowValue::from_bool(ds.suppress_zero_inches),
            );
            props.insert("DimRoundoff".into(), ShadowValue::from_f64(ds.dim_roundoff));
            props.insert(
                "CenterMarkSize".into(),
                ShadowValue::from_f64(ds.center_mark_size),
            );
            props.insert(
                "ArcLengthSymbol".into(),
                ShadowValue::from_f64(ds.arc_length_symbol as f64),
            );
            props.insert(
                "DimLineLineweight".into(),
                ShadowValue::from_f64(lineweight_raw(ds.dim_line_lineweight) as f64),
            );
            props.insert(
                "ExtLineLineweight".into(),
                ShadowValue::from_f64(lineweight_raw(ds.ext_line_lineweight) as f64),
            );
            props.insert(
                "DimLineLinetype".into(),
                ShadowValue::from_string(ds.dim_line_linetype.clone()),
            );
            props.insert(
                "ExtLine1Linetype".into(),
                ShadowValue::from_string(ds.ext_line1_linetype.clone()),
            );
            props.insert(
                "ExtLine2Linetype".into(),
                ShadowValue::from_string(ds.ext_line2_linetype.clone()),
            );
            props.insert(
                "ExtLineFixed".into(),
                ShadowValue::from_bool(ds.ext_line_fixed),
            );
            props.insert(
                "ExtLineFixedLength".into(),
                ShadowValue::from_f64(ds.ext_line_fixed_length),
            );
            props.insert(
                "FitDimLineForce".into(),
                ShadowValue::from_bool(ds.fit_dim_line_force),
            );
            props.insert(
                "FitDimLineInside".into(),
                ShadowValue::from_bool(ds.fit_dim_line_inside),
            );
            props.insert(
                "FitTextInside".into(),
                ShadowValue::from_bool(ds.fit_text_inside),
            );
            props.insert(
                "FitOptions".into(),
                ShadowValue::from_string(format!("{:?}", ds.fit_options)),
            );
            props.insert(
                "FitTextMove".into(),
                ShadowValue::from_string(format!("{:?}", ds.fit_text_move)),
            );
            {
                let mut tf = BTreeMap::new();
                tf.insert(
                    "DisplayMethod".into(),
                    ShadowValue::from_string(format!("{:?}", ds.tolerances.display_method)),
                );
                tf.insert(
                    "Precision".into(),
                    ShadowValue::from_f64(ds.tolerances.precision as f64),
                );
                tf.insert(
                    "UpperLimit".into(),
                    ShadowValue::from_f64(ds.tolerances.upper_limit),
                );
                tf.insert(
                    "LowerLimit".into(),
                    ShadowValue::from_f64(ds.tolerances.lower_limit),
                );
                tf.insert(
                    "VerticalPlacement".into(),
                    ShadowValue::from_string(format!("{:?}", ds.tolerances.vertical_placement)),
                );
                tf.insert(
                    "SuppressLinearLeadingZeros".into(),
                    ShadowValue::from_bool(ds.tolerances.suppress_linear_leading_zeros),
                );
                tf.insert(
                    "SuppressLinearTrailingZeros".into(),
                    ShadowValue::from_bool(ds.tolerances.suppress_linear_trailing_zeros),
                );
                tf.insert(
                    "SuppressZeroFeet".into(),
                    ShadowValue::from_bool(ds.tolerances.suppress_zero_feet),
                );
                tf.insert(
                    "SuppressZeroInches".into(),
                    ShadowValue::from_bool(ds.tolerances.suppress_zero_inches),
                );
                tf.insert(
                    "AlternatePrecision".into(),
                    ShadowValue::from_f64(ds.tolerances.alternate_precision as f64),
                );
                props.insert(
                    "Tolerances".into(),
                    ShadowValue::Structure(Structure {
                        type_name: "netDxf.Tables.DimensionStyleTolerances".into(),
                        fields: tf,
                    }),
                );
            }
            {
                let mut af = BTreeMap::new();
                af.insert(
                    "Enabled".into(),
                    ShadowValue::from_bool(ds.alternate_units.enabled),
                );
                af.insert(
                    "LengthUnits".into(),
                    ShadowValue::from_string(format!("{:?}", ds.alternate_units.length_units)),
                );
                af.insert(
                    "StackedUnits".into(),
                    ShadowValue::from_bool(ds.alternate_units.stacked_units),
                );
                af.insert(
                    "LengthPrecision".into(),
                    ShadowValue::from_f64(ds.alternate_units.length_precision as f64),
                );
                af.insert(
                    "Multiplier".into(),
                    ShadowValue::from_f64(ds.alternate_units.multiplier),
                );
                af.insert(
                    "Roundoff".into(),
                    ShadowValue::from_f64(ds.alternate_units.roundoff),
                );
                af.insert(
                    "Prefix".into(),
                    ShadowValue::from_string(ds.alternate_units.prefix.clone()),
                );
                af.insert(
                    "Suffix".into(),
                    ShadowValue::from_string(ds.alternate_units.suffix.clone()),
                );
                af.insert(
                    "SuppressLinearLeadingZeros".into(),
                    ShadowValue::from_bool(ds.alternate_units.suppress_linear_leading_zeros),
                );
                af.insert(
                    "SuppressLinearTrailingZeros".into(),
                    ShadowValue::from_bool(ds.alternate_units.suppress_linear_trailing_zeros),
                );
                af.insert(
                    "SuppressZeroFeet".into(),
                    ShadowValue::from_bool(ds.alternate_units.suppress_zero_feet),
                );
                af.insert(
                    "SuppressZeroInches".into(),
                    ShadowValue::from_bool(ds.alternate_units.suppress_zero_inches),
                );
                af.insert(
                    "SubUnitFactor".into(),
                    ShadowValue::from_f64(ds.alternate_units.sub_unit_factor),
                );
                af.insert(
                    "SubUnitSuffix".into(),
                    ShadowValue::from_string(ds.alternate_units.sub_unit_suffix.clone()),
                );
                props.insert(
                    "AlternateUnits".into(),
                    ShadowValue::Structure(Structure {
                        type_name: "netDxf.Tables.DimensionStyleAlternateUnits".into(),
                        fields: af,
                    }),
                );
            }
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            dim_style_refs.push(ShadowValue::reference(id.clone()));
            objects.insert(
                id.clone(),
                Arc::new(ShadowObject {
                    id,
                    type_name: "netDxf.Tables.DimensionStyle".into(),
                    kind: ShadowObjectKind::TABLE,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 3. Capture layers
        let mut layer_refs = Vec::new();
        for layer in doc.layers.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = ObjectId::new(format!("O:Layer:{}", layer.table.name));
            let mut props = BTreeMap::new();
            props.insert(
                "Name".into(),
                ShadowValue::from_string(layer.table.name.clone()),
            );
            props.insert("IsVisible".into(), ShadowValue::from_bool(layer.is_visible));
            props.insert("IsFrozen".into(), ShadowValue::from_bool(layer.is_frozen));
            props.insert("IsLocked".into(), ShadowValue::from_bool(layer.is_locked));
            props.insert("Plot".into(), ShadowValue::from_bool(layer.plot));
            props.insert("Color".into(), capture_color_struct(layer.color));
            props.insert(
                "ColorArgb".into(),
                ShadowValue::from_f64(color_to_argb(layer.color) as f64),
            );
            props.insert(
                "Linetype".into(),
                ShadowValue::from_string(lookup.canonical_linetype(&layer.linetype).to_string()),
            );
            props.insert(
                "Lineweight".into(),
                ShadowValue::from_f64(lineweight_raw(layer.lineweight) as f64),
            );
            props.insert(
                "Transparency".into(),
                ShadowValue::from_f64(transparency_raw(layer.transparency) as f64),
            );
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            layer_refs.push(ShadowValue::reference(id.clone()));
            objects.insert(
                id.clone(),
                Arc::new(ShadowObject {
                    id,
                    type_name: "netDxf.Tables.Layer".into(),
                    kind: ShadowObjectKind::TABLE,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 4. Capture blocks (excluding *Model_Space which we populate from doc.entities below)
        let mut block_refs = Vec::new();
        for block in doc.blocks.iter() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            if block.table.name.eq_ignore_ascii_case("*Model_Space") {
                continue;
            }
            let block_id = ObjectId::new(format!("O:Block:{}", block.table.name));
            let mut blk_entity_refs = Vec::new();
            for (bidx, bent) in block.entities.iter().enumerate() {
                if objects.len() >= options.maximum_objects {
                    break;
                }
                let eid = ObjectId::new(format!("O:BlockEntity:{}:{bidx}", block.table.name));
                let obj = Self::capture_entity(
                    eid.clone(),
                    bent,
                    &lookup,
                    &mut objects,
                    options.maximum_objects,
                );
                blk_entity_refs.push(ShadowValue::reference(eid.clone()));
                objects.insert(eid, Arc::new(obj));
            }
            let mut attdef_refs = Vec::new();
            for (aidx, (_, ad)) in block.attribute_definitions.iter().enumerate() {
                if objects.len() >= options.maximum_objects {
                    break;
                }
                let aid = ObjectId::new(format!("O:BlockAttDef:{}:{aidx}", block.table.name));
                let mut ap = BTreeMap::new();
                if let Some(ref h) = ad.object.handle {
                    ap.insert("Handle".into(), ShadowValue::from_string(h.to_ascii_uppercase()));
                }
                ap.insert("Tag".into(), ShadowValue::from_string(ad.tag.clone()));
                ap.insert("Value".into(), ShadowValue::from_string(ad.value.clone()));
                ap.insert("Prompt".into(), ShadowValue::from_string(ad.prompt.clone()));
                ap.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(ad.position), false),
                );
                ap.insert("Height".into(), ShadowValue::from_f64(ad.height));
                ap.insert("Rotation".into(), ShadowValue::from_f64(ad.rotation));
                ap.insert("WidthFactor".into(), ShadowValue::from_f64(ad.width_factor));
                ap.insert("ObliqueAngle".into(), ShadowValue::from_f64(ad.oblique_angle));
                ap.insert(
                    "Alignment".into(),
                    ShadowValue::from_string(format!("{:?}", ad.alignment)),
                );
                ap.insert(
                    "Normal".into(),
                    ShadowValue::from_vec3(to_v3(ad.normal), false),
                );
                ap.insert(
                    "Layer".into(),
                    ShadowValue::from_string(lookup.canonical_layer(&ad.layer).to_string()),
                );
                ap.insert("Color".into(), capture_color_struct(ad.color));
                ap.insert(
                    "ColorArgb".into(),
                    ShadowValue::from_f64(color_to_argb(ad.color) as f64),
                );
                ap.insert(
                    "IsVisible".into(),
                    ShadowValue::from_bool(!ad.flags.contains(AttributeFlags::HIDDEN)),
                );
                let style_canon = lookup.canonical_text_style(&ad.style);
                ap.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{style_canon}"))),
                );
                let writable: BTreeSet<String> = ap.keys().cloned().collect();
                attdef_refs.push(ShadowValue::reference(aid.clone()));
                objects.insert(
                    aid.clone(),
                    Arc::new(ShadowObject {
                        id: aid,
                        type_name: "netDxf.Entities.AttributeDefinition".into(),
                        kind: ShadowObjectKind::ENTITY,
                        properties: ap,
                        writable_properties: writable,
                    }),
                );
            }

            let mut props = BTreeMap::new();
            props.insert(
                "Name".into(),
                ShadowValue::from_string(block.table.name.clone()),
            );
            props.insert(
                "Origin".into(),
                ShadowValue::from_vec3(to_v3(block.origin), false),
            );
            props.insert(
                "Units".into(),
                ShadowValue::from_f64(block.record.units as i16 as f64),
            );
            props.insert("Entities".into(), ShadowValue::sequence(blk_entity_refs));
            props.insert(
                "AttributeDefinitions".into(),
                ShadowValue::sequence(attdef_refs),
            );
            let writable: BTreeSet<String> = props.keys().cloned().collect();
            block_refs.push(ShadowValue::reference(block_id.clone()));
            objects.insert(
                block_id.clone(),
                Arc::new(ShadowObject {
                    id: block_id,
                    type_name: "netDxf.Blocks.Block".into(),
                    kind: ShadowObjectKind::BLOCK,
                    properties: props,
                    writable_properties: writable,
                }),
            );
        }

        // 5. Capture top-level Model Space entities in exact DXF draw order
        let mut model_entity_refs = Vec::new();
        for (idx, entity) in doc.entities.iter().enumerate() {
            if objects.len() >= options.maximum_objects {
                break;
            }
            let id = match entity.common().object.handle.as_deref() {
                Some(h) if !h.is_empty() && !objects.contains_key(&ObjectId::new(format!("H:{h}"))) => {
                    ObjectId::new(format!("H:{h}"))
                }
                _ => ObjectId::new(format!("O:Entity:{idx}")),
            };
            let obj = Self::capture_entity(
                id.clone(),
                entity,
                &lookup,
                &mut objects,
                options.maximum_objects,
            );
            entity_ids.insert(id.clone());
            model_entity_refs.push(ShadowValue::reference(id.clone()));
            objects.insert(id, Arc::new(obj));
        }

        // Always populate *Model_Space block with exact ordered top-level model entities
        let model_block_id = ObjectId::new("O:Block:*Model_Space");
        {
            let mut props = BTreeMap::new();
            props.insert("Name".into(), ShadowValue::from_string("*Model_Space"));
            props.insert("Origin".into(), ShadowValue::from_vec3(Vec3::ZERO, false));
            props.insert("Entities".into(), ShadowValue::sequence(model_entity_refs));
            block_refs.push(ShadowValue::reference(model_block_id.clone()));
            objects.insert(
                model_block_id.clone(),
                Arc::new(ShadowObject {
                    id: model_block_id.clone(),
                    type_name: "netDxf.Blocks.Block".into(),
                    kind: ShadowObjectKind::BLOCK,
                    properties: props,
                    writable_properties: BTreeSet::new(),
                }),
            );
        }

        // 6. Capture all layouts (Model + Paper Space layouts)
        let mut layout_refs = Vec::new();
        let mut has_model_layout = false;
        for layout in doc.layouts.iter() {
            let lname = layout.table.name.clone();
            let is_model = lname.eq_ignore_ascii_case("Model");
            if is_model {
                has_model_layout = true;
            }
            let lid = ObjectId::new(format!("O:Layout:{lname}"));
            let assoc_block = if is_model {
                model_block_id.clone()
            } else {
                let canon = lookup.canonical_block(&layout.associated_block_name);
                ObjectId::new(format!("O:Block:{canon}"))
            };
            let mut lp = BTreeMap::new();
            lp.insert("Name".into(), ShadowValue::from_string(lname));
            lp.insert("AssociatedBlock".into(), ShadowValue::reference(assoc_block));
            lp.insert("TabOrder".into(), ShadowValue::from_f64(layout.tab_order as f64));
            lp.insert("IsPaperSpace".into(), ShadowValue::from_bool(!is_model));
            lp.insert(
                "MinLimit".into(),
                ShadowValue::from_vec3(Vec3::xy(layout.min_limit.x, layout.min_limit.y), true),
            );
            lp.insert(
                "MaxLimit".into(),
                ShadowValue::from_vec3(Vec3::xy(layout.max_limit.x, layout.max_limit.y), true),
            );
            let ps = &layout.plot_settings;
            let mut margin_fields = BTreeMap::new();
            margin_fields.insert("Left".into(), ShadowValue::from_f64(ps.paper_margin.left));
            margin_fields.insert("Bottom".into(), ShadowValue::from_f64(ps.paper_margin.bottom));
            margin_fields.insert("Right".into(), ShadowValue::from_f64(ps.paper_margin.right));
            margin_fields.insert("Top".into(), ShadowValue::from_f64(ps.paper_margin.top));
            let mut ps_fields = BTreeMap::new();
            ps_fields.insert(
                "PageSetupName".into(),
                ShadowValue::from_string(ps.page_setup_name.clone()),
            );
            ps_fields.insert(
                "PlotterName".into(),
                ShadowValue::from_string(ps.plotter_name.clone()),
            );
            ps_fields.insert(
                "PaperSizeName".into(),
                ShadowValue::from_string(ps.paper_size_name.clone()),
            );
            ps_fields.insert(
                "PaperSize".into(),
                ShadowValue::from_vec3(Vec3::xy(ps.paper_size.x, ps.paper_size.y), true),
            );
            ps_fields.insert(
                "PaperMargin".into(),
                ShadowValue::Structure(Structure {
                    type_name: "netDxf.Objects.PaperMargin".into(),
                    fields: margin_fields,
                }),
            );
            ps_fields.insert(
                "Origin".into(),
                ShadowValue::from_vec3(Vec3::xy(ps.origin.x, ps.origin.y), true),
            );
            ps_fields.insert(
                "PaperUnits".into(),
                ShadowValue::from_string(format!("{:?}", ps.paper_units)),
            );
            ps_fields.insert(
                "PaperRotation".into(),
                ShadowValue::from_string(format!("{:?}", ps.paper_rotation)),
            );
            ps_fields.insert(
                "PaperRotationCode".into(),
                ShadowValue::from_f64(ps.paper_rotation as i16 as f64),
            );
            ps_fields.insert(
                "PlotType".into(),
                ShadowValue::from_string(format!("{:?}", ps.plot_type)),
            );
            ps_fields.insert("PrintScale".into(), ShadowValue::from_f64(ps.print_scale()));
            ps_fields.insert(
                "PrintScaleNumerator".into(),
                ShadowValue::from_f64(ps.print_scale_numerator),
            );
            ps_fields.insert(
                "PrintScaleDenominator".into(),
                ShadowValue::from_f64(ps.print_scale_denominator),
            );
            ps_fields.insert("ScaleToFit".into(), ShadowValue::from_bool(ps.scale_to_fit));
            lp.insert(
                "PlotSettings".into(),
                ShadowValue::Structure(Structure {
                    type_name: "netDxf.Objects.PlotSettings".into(),
                    fields: ps_fields,
                }),
            );
            layout_refs.push(ShadowValue::reference(lid.clone()));
            objects.insert(
                lid.clone(),
                Arc::new(ShadowObject {
                    id: lid,
                    type_name: "netDxf.Objects.Layout".into(),
                    kind: ShadowObjectKind::LAYOUT,
                    properties: lp,
                    writable_properties: BTreeSet::new(),
                }),
            );
        }
        if !has_model_layout {
            let model_layout_id = ObjectId::new("O:Layout:Model");
            let mut layout_props = BTreeMap::new();
            layout_props.insert("Name".into(), ShadowValue::from_string("Model"));
            layout_props.insert(
                "AssociatedBlock".into(),
                ShadowValue::reference(model_block_id),
            );
            layout_props.insert("TabOrder".into(), ShadowValue::from_f64(0.0));
            layout_props.insert("IsPaperSpace".into(), ShadowValue::from_bool(false));
            layout_refs.insert(0, ShadowValue::reference(model_layout_id.clone()));
            objects.insert(
                model_layout_id.clone(),
                Arc::new(ShadowObject {
                    id: model_layout_id,
                    type_name: "netDxf.Objects.Layout".into(),
                    kind: ShadowObjectKind::LAYOUT,
                    properties: layout_props,
                    writable_properties: BTreeSet::new(),
                }),
            );
        }

        // 7. Root document node + DrawingVariables
        let mut root_props = BTreeMap::new();
        root_props.insert(
            "EntityCount".into(),
            ShadowValue::from_f64(entity_ids.len() as f64),
        );
        root_props.insert(
            "LtScale".into(),
            ShadowValue::from_f64(doc.drawing_variables.lt_scale),
        );
        root_props.insert(
            "InsUnits".into(),
            ShadowValue::from_f64(doc.drawing_variables.ins_units as i16 as f64),
        );
        root_props.insert(
            "PsLtScale".into(),
            ShadowValue::from_bool(doc.drawing_variables.ps_lt_scale != 0),
        );
        root_props.insert(
            "MirrText".into(),
            ShadowValue::from_bool(doc.drawing_variables.mirr_text),
        );
        root_props.insert(
            "AttMode".into(),
            ShadowValue::from_f64(doc.drawing_variables.att_mode as i16 as f64),
        );
        root_props.insert(
            "LwDisplay".into(),
            ShadowValue::from_bool(doc.drawing_variables.lw_display),
        );
        root_props.insert(
            "PLineGen".into(),
            ShadowValue::from_f64(doc.drawing_variables.p_line_gen as f64),
        );
        root_props.insert(
            "ImageFrame".into(),
            ShadowValue::from_bool(doc.raster_variables.display_frame),
        );
        root_props.insert(
            "RasterDisplayFrame".into(),
            ShadowValue::from_bool(doc.raster_variables.display_frame),
        );
        root_props.insert(
            "PdMode".into(),
            ShadowValue::from_f64(doc.drawing_variables.pd_mode as i16 as f64),
        );
        root_props.insert(
            "PdSize".into(),
            ShadowValue::from_f64(doc.drawing_variables.pd_size),
        );
        root_props.insert(
            "WipeoutFrame".into(),
            ShadowValue::from_f64(
                doc.wipeout_variables
                    .as_ref()
                    .map_or(1, |w| w.display_frame) as f64,
            ),
        );
        if let Some(v) = read_custom_header_i32(&doc.drawing_variables, "$PDFFRAME") {
            root_props.insert("PdfFrame".into(), ShadowValue::from_f64(v as f64));
        }
        if let Some(v) = read_custom_header_i32(&doc.drawing_variables, "$DGNFRAME") {
            root_props.insert("DgnFrame".into(), ShadowValue::from_f64(v as f64));
        }
        if let Some(v) = read_custom_header_i32(&doc.drawing_variables, "$DWFFRAME") {
            root_props.insert("DwfFrame".into(), ShadowValue::from_f64(v as f64));
        }
        if let Some(v) = read_custom_header_i32(&doc.drawing_variables, "$XCLIPFRAME") {
            root_props.insert("XClipFrame".into(), ShadowValue::from_f64(v as f64));
        }
        let mut draw_order_vals = Vec::new();
        for rec in doc.object_database.items() {
            if let DxfDatabaseObjectPayload::SortentsTable(st) = &rec.payload {
                for entry in &st.entries {
                    let mut ef = BTreeMap::new();
                    ef.insert(
                        "EntityHandle".into(),
                        ShadowValue::from_string(entry.entity_handle.to_ascii_uppercase()),
                    );
                    let sort_num = u64::from_str_radix(entry.sort_handle.trim(), 16).unwrap_or(0);
                    ef.insert("SortHandle".into(), ShadowValue::from_f64(sort_num as f64));
                    draw_order_vals.push(ShadowValue::Structure(Structure {
                        type_name: "netDxf.Objects.DxfSortOrderEntry".into(),
                        fields: ef,
                    }));
                }
            }
        }
        if !draw_order_vals.is_empty() {
            root_props.insert("DrawOrder".into(), ShadowValue::sequence(draw_order_vals));
        }
        root_props.insert("Layers".into(), ShadowValue::sequence(layer_refs));
        root_props.insert("Linetypes".into(), ShadowValue::sequence(linetype_refs));
        root_props.insert("TextStyles".into(), ShadowValue::sequence(text_style_refs));
        root_props.insert("DimensionStyles".into(), ShadowValue::sequence(dim_style_refs));
        root_props.insert("Blocks".into(), ShadowValue::sequence(block_refs));
        root_props.insert("Layouts".into(), ShadowValue::sequence(layout_refs));
        objects.insert(
            root_id.clone(),
            Arc::new(ShadowObject {
                id: root_id.clone(),
                type_name: "netDxf.DxfDocument".to_string(),
                kind: ShadowObjectKind::DOCUMENT,
                properties: root_props,
                writable_properties: BTreeSet::new(),
            }),
        );

        ShadowSnapshot::new(document_id, 0, root_id, objects, entity_ids, Vec::new())
    }

    fn capture_attribute(
        id: ObjectId,
        att: &Attribute,
        lookup: &CaptureLookup,
    ) -> ShadowObject {
        let mut props = BTreeMap::new();
        let layer_canon = lookup.canonical_layer(&att.layer);
        props.insert("Tag".into(), ShadowValue::from_string(att.tag.clone()));
        props.insert("Value".into(), ShadowValue::from_string(att.value.clone()));
        props.insert(
            "Position".into(),
            ShadowValue::from_vec3(to_v3(att.position), false),
        );
        if let Some(ap) = att.second_alignment_point {
            props.insert(
                "AlignmentPoint".into(),
                ShadowValue::from_vec3(Vec3::new(ap.x, ap.y, att.position.z), false),
            );
        }
        props.insert("Height".into(), ShadowValue::from_f64(att.height));
        props.insert("Rotation".into(), ShadowValue::from_f64(att.rotation));
        props.insert("WidthFactor".into(), ShadowValue::from_f64(att.width_factor));
        props.insert("ObliqueAngle".into(), ShadowValue::from_f64(att.oblique_angle));
        props.insert(
            "Alignment".into(),
            ShadowValue::from_string(format!("{:?}", att.alignment)),
        );
        props.insert("IsBackward".into(), ShadowValue::from_bool(att.is_backward));
        props.insert(
            "IsUpsideDown".into(),
            ShadowValue::from_bool(att.is_upside_down),
        );
        props.insert(
            "Normal".into(),
            ShadowValue::from_vec3(to_v3(att.normal), false),
        );
        props.insert("Layer".into(), ShadowValue::from_string(layer_canon.to_string()));
        props.insert(
            "LayerRef".into(),
            ShadowValue::reference(ObjectId::new(format!("O:Layer:{layer_canon}"))),
        );
        props.insert("Color".into(), capture_color_struct(att.color));
        props.insert(
            "ColorArgb".into(),
            ShadowValue::from_f64(color_to_argb(att.color) as f64),
        );
        props.insert(
            "Linetype".into(),
            ShadowValue::from_string(lookup.canonical_linetype(&att.linetype).to_string()),
        );
        props.insert(
            "LinetypeScale".into(),
            ShadowValue::from_f64(att.linetype_scale_value),
        );
        props.insert(
            "Lineweight".into(),
            ShadowValue::from_f64(lineweight_raw(att.lineweight) as f64),
        );
        props.insert(
            "Transparency".into(),
            ShadowValue::from_f64(transparency_raw(att.transparency) as f64),
        );
        let hidden = att.flags.contains(AttributeFlags::HIDDEN);
        props.insert("IsVisible".into(), ShadowValue::from_bool(!hidden));
        props.insert("IsHidden".into(), ShadowValue::from_bool(hidden));
        props.insert("IsBackward".into(), ShadowValue::from_bool(att.is_backward));
        props.insert(
            "IsUpsideDown".into(),
            ShadowValue::from_bool(att.is_upside_down),
        );
        let style_canon = lookup.canonical_text_style(&att.style);
        props.insert(
            "Style".into(),
            ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{style_canon}"))),
        );
        if let Some(ref mt) = att.mtext {
            let mut mf = BTreeMap::new();
            mf.insert("Value".into(), ShadowValue::from_string(mt.value.clone()));
            mf.insert("Position".into(), ShadowValue::from_vec3(to_v3(mt.position), false));
            mf.insert("Height".into(), ShadowValue::from_f64(mt.height));
            mf.insert("RectangleWidth".into(), ShadowValue::from_f64(mt.rectangle_width));
            mf.insert("AttachmentPoint".into(), ShadowValue::from_string(format!("{:?}", mt.attachment_point)));
            mf.insert("DrawingDirection".into(), ShadowValue::from_f64(mt.drawing_direction as i16 as f64));
            mf.insert("LineSpacingFactor".into(), ShadowValue::from_f64(mt.line_spacing_factor));
            mf.insert("LineSpacingStyle".into(), ShadowValue::from_string(format!("{:?}", mt.line_spacing_style)));
            mf.insert("Rotation".into(), ShadowValue::from_f64(mt.rotation));
            mf.insert("Normal".into(), ShadowValue::from_vec3(to_v3(mt.normal), false));
            let mts = lookup.canonical_text_style(&mt.style);
            mf.insert("Style".into(), ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{mts}"))));
            props.insert(
                "MText".into(),
                ShadowValue::Structure(Structure {
                    type_name: "netDxf.Entities.AttributeMText".into(),
                    fields: mf,
                }),
            );
        }
        let writable: BTreeSet<String> = props.keys().cloned().collect();
        ShadowObject {
            id,
            type_name: "netDxf.Entities.Attribute".into(),
            kind: ShadowObjectKind::ENTITY,
            properties: props,
            writable_properties: writable,
        }
    }

    fn capture_entity(
        id: ObjectId,
        entity: &EntityObject,
        lookup: &CaptureLookup,
        objects: &mut BTreeMap<ObjectId, Arc<ShadowObject>>,
        max_objects: usize,
    ) -> ShadowObject {
        let mut props = BTreeMap::new();
        let common = entity.common();
        if let Some(ref h) = common.object.handle {
            if !h.is_empty() {
                props.insert("Handle".into(), ShadowValue::from_string(h.to_ascii_uppercase()));
            }
        }
        let layer_canon = lookup.canonical_layer(&common.layer);
        props.insert("Layer".into(), ShadowValue::from_string(layer_canon.to_string()));
        props.insert(
            "LayerRef".into(),
            ShadowValue::reference(ObjectId::new(format!("O:Layer:{layer_canon}"))),
        );
        props.insert(
            "IsVisible".into(),
            ShadowValue::from_bool(common.is_visible),
        );
        props.insert("Color".into(), capture_color_struct(common.color));
        props.insert(
            "ColorArgb".into(),
            ShadowValue::from_f64(color_to_argb(common.color) as f64),
        );
        props.insert(
            "Linetype".into(),
            ShadowValue::from_string(lookup.canonical_linetype(&common.linetype).to_string()),
        );
        props.insert(
            "LinetypeScale".into(),
            ShadowValue::from_f64(common.linetype_scale),
        );
        props.insert(
            "Lineweight".into(),
            ShadowValue::from_f64(lineweight_raw(common.lineweight) as f64),
        );
        props.insert(
            "Transparency".into(),
            ShadowValue::from_f64(transparency_raw(common.transparency) as f64),
        );
        props.insert(
            "Normal".into(),
            ShadowValue::from_vec3(to_v3(common.normal), false),
        );

        let type_name = match entity {
            EntityObject::Line(l) => {
                props.insert(
                    "StartPoint".into(),
                    ShadowValue::from_vec3(to_v3(l.start_point), false),
                );
                props.insert(
                    "EndPoint".into(),
                    ShadowValue::from_vec3(to_v3(l.end_point), false),
                );
                "netDxf.Entities.Line"
            }
            EntityObject::Circle(c) => {
                props.insert(
                    "Center".into(),
                    ShadowValue::from_vec3(to_v3(c.center), false),
                );
                props.insert("Radius".into(), ShadowValue::from_f64(c.radius));
                "netDxf.Entities.Circle"
            }
            EntityObject::Arc(a) => {
                props.insert(
                    "Center".into(),
                    ShadowValue::from_vec3(to_v3(a.center), false),
                );
                props.insert("Radius".into(), ShadowValue::from_f64(a.radius));
                props.insert("StartAngle".into(), ShadowValue::from_f64(a.start_angle));
                props.insert("EndAngle".into(), ShadowValue::from_f64(a.end_angle));
                "netDxf.Entities.Arc"
            }
            EntityObject::Ellipse(e) => {
                props.insert(
                    "Center".into(),
                    ShadowValue::from_vec3(to_v3(e.center), false),
                );
                props.insert("MajorAxis".into(), ShadowValue::from_f64(e.major_axis));
                props.insert("MinorAxis".into(), ShadowValue::from_f64(e.minor_axis));
                props.insert("Rotation".into(), ShadowValue::from_f64(e.rotation));
                props.insert("StartAngle".into(), ShadowValue::from_f64(e.start_angle));
                props.insert("EndAngle".into(), ShadowValue::from_f64(e.end_angle));
                props.insert(
                    "IsFullEllipse".into(),
                    ShadowValue::from_bool(e.is_full_ellipse()),
                );
                "netDxf.Entities.Ellipse"
            }
            EntityObject::Point(p) => {
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(p.position), false),
                );
                "netDxf.Entities.Point"
            }
            EntityObject::Polyline2D(p) => {
                let verts: Vec<ShadowValue> = p
                    .vertexes
                    .iter()
                    .enumerate()
                    .map(|(idx, v)| {
                        let mut m = BTreeMap::new();
                        m.insert(
                            "Position".into(),
                            ShadowValue::from_vec3(Vec3::xy(v.position.x, v.position.y), true),
                        );
                        m.insert("Bulge".into(), ShadowValue::from_f64(v.bulge));
                        m.insert(
                            "StartWidth".into(),
                            ShadowValue::from_f64(p.get_effective_start_width(idx)),
                        );
                        m.insert(
                            "EndWidth".into(),
                            ShadowValue::from_f64(p.get_effective_end_width(idx)),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.Polyline2DVertex".into(),
                            fields: m,
                        })
                    })
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("IsClosed".into(), ShadowValue::from_bool(p.is_closed));
                props.insert("Elevation".into(), ShadowValue::from_f64(p.elevation));
                props.insert(
                    "LinetypeGeneration".into(),
                    ShadowValue::from_bool(p.linetype_generation),
                );
                "netDxf.Entities.Polyline2D"
            }
            EntityObject::Polyline3D(p) => {
                let verts = p
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("IsClosed".into(), ShadowValue::from_bool(p.is_closed));
                "netDxf.Entities.Polyline3D"
            }
            EntityObject::Text(t) => {
                props.insert("Value".into(), ShadowValue::from_string(t.value.clone()));
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(t.position), false),
                );
                if let Some(ap) = t.second_alignment_point {
                    props.insert(
                        "AlignmentPoint".into(),
                        ShadowValue::from_vec3(Vec3::new(ap.x, ap.y, t.position.z), false),
                    );
                }
                props.insert("Height".into(), ShadowValue::from_f64(t.height));
                props.insert("Rotation".into(), ShadowValue::from_f64(t.rotation));
                props.insert("WidthFactor".into(), ShadowValue::from_f64(t.width_factor));
                props.insert("ObliqueAngle".into(), ShadowValue::from_f64(t.oblique_angle));
                props.insert(
                    "Alignment".into(),
                    ShadowValue::from_string(format!("{:?}", t.alignment)),
                );
                props.insert("IsBackward".into(), ShadowValue::from_bool(t.is_backward));
                props.insert(
                    "IsUpsideDown".into(),
                    ShadowValue::from_bool(t.is_upside_down),
                );
                let style_canon = lookup.canonical_text_style(&t.style);
                props.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{style_canon}"))),
                );
                "netDxf.Entities.Text"
            }
            EntityObject::MText(m) => {
                props.insert("Value".into(), ShadowValue::from_string(m.value.clone()));
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(m.position), false),
                );
                props.insert("Height".into(), ShadowValue::from_f64(m.height));
                props.insert("Rotation".into(), ShadowValue::from_f64(m.rotation));
                props.insert(
                    "RectangleWidth".into(),
                    ShadowValue::from_f64(m.rectangle_width),
                );
                props.insert(
                    "AttachmentPoint".into(),
                    ShadowValue::from_string(format!("{:?}", m.attachment_point)),
                );
                props.insert(
                    "LineSpacingFactor".into(),
                    ShadowValue::from_f64(m.line_spacing_factor),
                );
                props.insert(
                    "LineSpacingStyle".into(),
                    ShadowValue::from_string(format!("{:?}", m.line_spacing_style)),
                );
                props.insert(
                    "DrawingDirection".into(),
                    ShadowValue::from_f64(m.drawing_direction as i16 as f64),
                );
                let style_canon = lookup.canonical_text_style(&m.style);
                props.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{style_canon}"))),
                );
                if let Some(ref bg) = m.background_fill {
                    let bits = bg.flags.bits();
                    props.insert("BackgroundFill".into(), ShadowValue::from_f64(bits as f64));
                    props.insert(
                        "UseBackgroundColor".into(),
                        ShadowValue::from_bool(
                            bg.flags
                                .contains(MTextBackgroundFillFlags::USE_DRAWING_WINDOW_COLOR),
                        ),
                    );
                    props.insert(
                        "BackgroundBorderOffsetFactor".into(),
                        ShadowValue::from_f64(bg.scale_factor),
                    );
                    if let Some(c) = bg.color {
                        props.insert(
                            "BackgroundFillColor".into(),
                            ShadowValue::from_f64(color_to_argb(c) as f64),
                        );
                    }
                }
                if let Some(ref cols) = m.columns {
                    let mut cf = BTreeMap::new();
                    cf.insert("ColumnType".into(), ShadowValue::from_string(format!("{:?}", cols.column_type)));
                    cf.insert("Count".into(), ShadowValue::from_f64(cols.count as f64));
                    cf.insert("FlowReversed".into(), ShadowValue::from_bool(cols.flow_reversed));
                    cf.insert("AutoHeight".into(), ShadowValue::from_bool(cols.auto_height));
                    cf.insert("Width".into(), ShadowValue::from_f64(cols.width));
                    cf.insert("Gutter".into(), ShadowValue::from_f64(cols.gutter));
                    cf.insert("DefinedHeight".into(), ShadowValue::from_f64(cols.defined_height));
                    if !cols.heights.is_empty() {
                        cf.insert(
                            "Heights".into(),
                            ShadowValue::sequence(
                                cols.heights.iter().map(|&h| ShadowValue::from_f64(h)).collect(),
                            ),
                        );
                    }
                    props.insert(
                        "Columns".into(),
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.MTextColumns".into(),
                            fields: cf,
                        }),
                    );
                }
                "netDxf.Entities.MText"
            }
            EntityObject::Insert(ins) => {
                let bcanon = lookup.canonical_block(&ins.block_name);
                props.insert(
                    "Block".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:Block:{bcanon}"))),
                );
                if let Some(ref h) = ins.common.object.handle {
                    if let Some(sf) = lookup.spatial_filters.get(&h.to_ascii_uppercase()) {
                        let mut sf_fields = BTreeMap::new();
                        sf_fields.insert("Enabled".into(), ShadowValue::from_bool(sf.enabled));
                        sf_fields.insert(
                            "IsClippingEnabled".into(),
                            ShadowValue::from_bool(sf.enabled),
                        );
                        sf_fields.insert("Inverted".into(), ShadowValue::from_bool(sf.inverted));
                        sf_fields.insert("IsInverted".into(), ShadowValue::from_bool(sf.inverted));
                        sf_fields.insert(
                            "DisplayBoundary".into(),
                            ShadowValue::from_bool(sf.display_boundary),
                        );
                        sf_fields.insert(
                            "Origin".into(),
                            ShadowValue::from_vec3(sf.origin, false),
                        );
                        sf_fields.insert(
                            "Normal".into(),
                            ShadowValue::from_vec3(sf.normal, false),
                        );
                        let blk_xf: Vec<ShadowValue> = sf
                            .block_transform
                            .iter()
                            .map(|&v| ShadowValue::from_f64(v))
                            .collect();
                        let inv_xf: Vec<ShadowValue> = sf
                            .inverse_insert_transform
                            .iter()
                            .map(|&v| ShadowValue::from_f64(v))
                            .collect();
                        sf_fields.insert(
                            "BlockTransform".into(),
                            ShadowValue::sequence(blk_xf.clone()),
                        );
                        sf_fields.insert(
                            "ClipBoundaryTransform".into(),
                            ShadowValue::sequence(blk_xf),
                        );
                        sf_fields.insert(
                            "InverseInsertTransform".into(),
                            ShadowValue::sequence(inv_xf),
                        );
                        sf_fields.insert(
                            "Boundary".into(),
                            ShadowValue::sequence(
                                sf.boundary
                                    .iter()
                                    .map(|&p| ShadowValue::from_vec3(p, true))
                                    .collect(),
                            ),
                        );
                        props.insert(
                            "SpatialFilter".into(),
                            ShadowValue::Structure(Structure {
                                type_name: "netDxf.Objects.DxfSpatialFilter".into(),
                                fields: sf_fields,
                            }),
                        );
                    }
                }
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(ins.position), false),
                );
                props.insert(
                    "Scale".into(),
                    ShadowValue::from_vec3(to_v3(ins.scale), false),
                );
                props.insert("Rotation".into(), ShadowValue::from_f64(ins.rotation));
                props.insert(
                    "ColumnCount".into(),
                    ShadowValue::from_f64(ins.column_count.max(1) as f64),
                );
                props.insert(
                    "RowCount".into(),
                    ShadowValue::from_f64(ins.row_count.max(1) as f64),
                );
                props.insert(
                    "ColumnSpacing".into(),
                    ShadowValue::from_f64(ins.column_spacing),
                );
                props.insert(
                    "RowSpacing".into(),
                    ShadowValue::from_f64(ins.row_spacing),
                );
                let mut attr_refs = Vec::new();
                for (aidx, att) in ins.attributes.iter().enumerate() {
                    if objects.len() >= max_objects {
                        break;
                    }
                    let aid = ObjectId::new(format!("O:Attr:{}:{aidx}", id.as_str()));
                    let aobj = Self::capture_attribute(aid.clone(), att, lookup);
                    attr_refs.push(ShadowValue::reference(aid.clone()));
                    objects.insert(aid, Arc::new(aobj));
                }
                props.insert("Attributes".into(), ShadowValue::sequence(attr_refs));
                "netDxf.Entities.Insert"
            }
            EntityObject::Solid(s) => {
                props.insert(
                    "FirstVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(s.first_vertex.x, s.first_vertex.y, s.elevation), false),
                );
                props.insert(
                    "SecondVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(s.second_vertex.x, s.second_vertex.y, s.elevation), false),
                );
                props.insert(
                    "ThirdVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(s.third_vertex.x, s.third_vertex.y, s.elevation), false),
                );
                props.insert(
                    "FourthVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(s.fourth_vertex.x, s.fourth_vertex.y, s.elevation), false),
                );
                props.insert("Elevation".into(), ShadowValue::from_f64(s.elevation));
                "netDxf.Entities.Solid"
            }
            EntityObject::Trace(tr) => {
                props.insert(
                    "FirstVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(tr.first_vertex.x, tr.first_vertex.y, tr.elevation), false),
                );
                props.insert(
                    "SecondVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(tr.second_vertex.x, tr.second_vertex.y, tr.elevation), false),
                );
                props.insert(
                    "ThirdVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(tr.third_vertex.x, tr.third_vertex.y, tr.elevation), false),
                );
                props.insert(
                    "FourthVertex".into(),
                    ShadowValue::from_vec3(Vec3::new(tr.fourth_vertex.x, tr.fourth_vertex.y, tr.elevation), false),
                );
                props.insert("Elevation".into(), ShadowValue::from_f64(tr.elevation));
                "netDxf.Entities.Trace"
            }
            EntityObject::Face3D(f) => {
                props.insert(
                    "FirstVertex".into(),
                    ShadowValue::from_vec3(to_v3(f.first_vertex), false),
                );
                props.insert(
                    "SecondVertex".into(),
                    ShadowValue::from_vec3(to_v3(f.second_vertex), false),
                );
                props.insert(
                    "ThirdVertex".into(),
                    ShadowValue::from_vec3(to_v3(f.third_vertex), false),
                );
                props.insert(
                    "FourthVertex".into(),
                    ShadowValue::from_vec3(to_v3(f.fourth_vertex), false),
                );
                props.insert(
                    "EdgeFlags".into(),
                    ShadowValue::from_f64(f.edge_flags.bits() as f64),
                );
                "netDxf.Entities.Face3D"
            }
            EntityObject::Spline(sp) => {
                let cps: Vec<ShadowValue> = sp
                    .control_points
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                let weights: Vec<ShadowValue> = sp
                    .weights
                    .iter()
                    .map(|&w| ShadowValue::from_f64(w))
                    .collect();
                let knots: Vec<ShadowValue> = sp
                    .knots
                    .iter()
                    .map(|&k| ShadowValue::from_f64(k))
                    .collect();
                let fits: Vec<ShadowValue> = sp
                    .fit_points
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                props.insert("ControlPoints".into(), ShadowValue::sequence(cps));
                props.insert("Weights".into(), ShadowValue::sequence(weights));
                props.insert("Knots".into(), ShadowValue::sequence(knots));
                props.insert("FitPoints".into(), ShadowValue::sequence(fits));
                props.insert("Degree".into(), ShadowValue::from_f64(sp.degree as f64));
                let is_closed = sp.control_points.len() >= 2
                    && (sp.control_points[0] - sp.control_points[sp.control_points.len() - 1])
                        .modulus()
                        <= 1e-6;
                let is_periodic = sp.flags.contains(SplineTypeFlags::CLOSED_PERIODIC_SPLINE)
                    || (sp.flags.contains(SplineTypeFlags::CLOSED)
                        && sp.flags.contains(SplineTypeFlags::PERIODIC)
                        && is_closed);
                props.insert("IsClosed".into(), ShadowValue::from_bool(is_closed));
                props.insert("IsClosedPeriodic".into(), ShadowValue::from_bool(is_periodic));
                "netDxf.Entities.Spline"
            }
            EntityObject::Hatch(h) => {
                props.insert("Elevation".into(), ShadowValue::from_f64(h.elevation));
                let is_solid = h.pattern.fill == HatchFillType::SolidFill
                    || h.pattern.name.eq_ignore_ascii_case("SOLID");
                props.insert("IsSolid".into(), ShadowValue::from_bool(is_solid));
                let style_str = match h.pattern.style {
                    HatchStyle::Normal => "Normal",
                    HatchStyle::Outer => "Outer",
                    HatchStyle::Ignore => "Ignore",
                };
                props.insert("Style".into(), ShadowValue::from_string(style_str));
                props.insert(
                    "PatternName".into(),
                    ShadowValue::from_string(h.pattern.name.clone()),
                );
                props.insert("PatternAngle".into(), ShadowValue::from_f64(h.pattern.angle));
                props.insert("PatternScale".into(), ShadowValue::from_f64(h.pattern.scale));
                props.insert(
                    "PatternOrigin".into(),
                    ShadowValue::from_vec3(Vec3::xy(h.pattern.origin.x, h.pattern.origin.y), true),
                );
                props.insert(
                    "PatternType".into(),
                    ShadowValue::from_string(format!("{:?}", h.pattern.hatch_type)),
                );
                props.insert("IsDouble".into(), ShadowValue::from_bool(h.pattern.is_double));
                if let Some(grad) = &h.gradient {
                    let mut gm = BTreeMap::new();
                    gm.insert(
                        "Type".into(),
                        ShadowValue::from_string(grad.gradient_type.as_dxf_name()),
                    );
                    gm.insert("Angle".into(), ShadowValue::from_f64(grad.angle));
                    gm.insert("Centered".into(), ShadowValue::from_bool(grad.centered));
                    gm.insert("SingleColor".into(), ShadowValue::from_bool(grad.single_color));
                    gm.insert("Tint".into(), ShadowValue::from_f64(grad.tint));
                    let c1 = color_to_argb(grad.color1);
                    let c2 = if grad.single_color {
                        let [r, g, b] = grad.color1.to_rgb();
                        let t = grad.tint.clamp(0.0, 1.0);
                        let (nr, ng, nb) = if t < 0.5 {
                            let f = t * 2.0;
                            (
                                ((r as f64) * f).round() as u32,
                                ((g as f64) * f).round() as u32,
                                ((b as f64) * f).round() as u32,
                            )
                        } else {
                            let f = (t - 0.5) * 2.0;
                            (
                                ((r as f64) + (255.0 - r as f64) * f).round() as u32,
                                ((g as f64) + (255.0 - g as f64) * f).round() as u32,
                                ((b as f64) + (255.0 - b as f64) * f).round() as u32,
                            )
                        };
                        0xFF00_0000 | ((nr & 0xFF) << 16) | ((ng & 0xFF) << 8) | (nb & 0xFF)
                    } else {
                        color_to_argb(grad.color2)
                    };
                    gm.insert("Color1".into(), ShadowValue::from_f64(c1 as f64));
                    gm.insert("Color2".into(), ShadowValue::from_f64(c2 as f64));
                    props.insert(
                        "Gradient".into(),
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.HatchGradientPattern".into(),
                            fields: gm,
                        }),
                    );
                }

                let plines: Vec<ShadowValue> = h
                    .pattern
                    .line_definitions
                    .iter()
                    .map(|ld| {
                        let mut m = BTreeMap::new();
                        m.insert("Angle".into(), ShadowValue::from_f64(ld.angle));
                        m.insert(
                            "Origin".into(),
                            ShadowValue::from_vec3(Vec3::xy(ld.origin.x, ld.origin.y), true),
                        );
                        m.insert(
                            "Delta".into(),
                            ShadowValue::from_vec3(Vec3::xy(ld.delta.x, ld.delta.y), true),
                        );
                        m.insert(
                            "Dashes".into(),
                            ShadowValue::sequence(
                                ld.dash_pattern
                                    .iter()
                                    .map(|&d| ShadowValue::from_f64(d))
                                    .collect(),
                            ),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.HatchPatternLineDefinition".into(),
                            fields: m,
                        })
                    })
                    .collect();
                props.insert("PatternLines".into(), ShadowValue::sequence(plines));

                let mut bpaths = Vec::new();
                for bp in &h.boundary_paths {
                    let mut edge_vals = Vec::new();
                    for edge in &bp.edges {
                        let mut em = BTreeMap::new();
                        match edge {
                            HatchBoundaryPathEdge::Line { start, end } => {
                                em.insert("Kind".into(), ShadowValue::from_string("Line"));
                                em.insert(
                                    "Start".into(),
                                    ShadowValue::from_vec3(Vec3::xy(start.x, start.y), true),
                                );
                                em.insert(
                                    "End".into(),
                                    ShadowValue::from_vec3(Vec3::xy(end.x, end.y), true),
                                );
                            }
                            HatchBoundaryPathEdge::Arc {
                                center,
                                radius,
                                start_angle,
                                end_angle,
                                is_counter_clockwise,
                            } => {
                                em.insert("Kind".into(), ShadowValue::from_string("Arc"));
                                em.insert(
                                    "Center".into(),
                                    ShadowValue::from_vec3(Vec3::xy(center.x, center.y), true),
                                );
                                em.insert("Radius".into(), ShadowValue::from_f64(*radius));
                                em.insert("StartAngle".into(), ShadowValue::from_f64(*start_angle));
                                em.insert("EndAngle".into(), ShadowValue::from_f64(*end_angle));
                                em.insert(
                                    "IsCounterClockwise".into(),
                                    ShadowValue::from_bool(*is_counter_clockwise),
                                );
                            }
                            HatchBoundaryPathEdge::Ellipse {
                                center,
                                end_major_axis,
                                minor_ratio,
                                start_angle,
                                end_angle,
                                is_counter_clockwise,
                            } => {
                                em.insert("Kind".into(), ShadowValue::from_string("Ellipse"));
                                em.insert(
                                    "Center".into(),
                                    ShadowValue::from_vec3(Vec3::xy(center.x, center.y), true),
                                );
                                em.insert(
                                    "EndMajorAxis".into(),
                                    ShadowValue::from_vec3(
                                        Vec3::xy(end_major_axis.x, end_major_axis.y),
                                        true,
                                    ),
                                );
                                em.insert("MinorRatio".into(), ShadowValue::from_f64(*minor_ratio));
                                em.insert("StartAngle".into(), ShadowValue::from_f64(*start_angle));
                                em.insert("EndAngle".into(), ShadowValue::from_f64(*end_angle));
                                em.insert(
                                    "IsCounterClockwise".into(),
                                    ShadowValue::from_bool(*is_counter_clockwise),
                                );
                            }
                            HatchBoundaryPathEdge::Spline {
                                degree,
                                is_periodic,
                                knots,
                                control_points,
                                fit_points,
                                ..
                            } => {
                                em.insert("Kind".into(), ShadowValue::from_string("Spline"));
                                em.insert("Degree".into(), ShadowValue::from_f64(*degree as f64));
                                em.insert("IsPeriodic".into(), ShadowValue::from_bool(*is_periodic));
                                em.insert(
                                    "Knots".into(),
                                    ShadowValue::sequence(
                                        knots.iter().map(|&k| ShadowValue::from_f64(k)).collect(),
                                    ),
                                );
                                em.insert(
                                    "ControlPoints".into(),
                                    ShadowValue::sequence(
                                        control_points
                                            .iter()
                                            .map(|&(p, _)| {
                                                ShadowValue::from_vec3(Vec3::xy(p.x, p.y), true)
                                            })
                                            .collect(),
                                    ),
                                );
                                em.insert(
                                    "Weights".into(),
                                    ShadowValue::sequence(
                                        control_points
                                            .iter()
                                            .map(|&(_, w)| ShadowValue::from_f64(w))
                                            .collect(),
                                    ),
                                );
                                if !fit_points.is_empty() {
                                    em.insert(
                                        "FitPoints".into(),
                                        ShadowValue::sequence(
                                            fit_points
                                                .iter()
                                                .map(|&p| {
                                                    ShadowValue::from_vec3(Vec3::xy(p.x, p.y), true)
                                                })
                                                .collect(),
                                        ),
                                    );
                                }
                            }
                            HatchBoundaryPathEdge::Polyline {
                                vertexes,
                                is_closed,
                            } => {
                                em.insert("Kind".into(), ShadowValue::from_string("Polyline"));
                                em.insert("IsClosed".into(), ShadowValue::from_bool(*is_closed));
                                let pvs: Vec<ShadowValue> = vertexes
                                    .iter()
                                    .map(|&(p, bulge)| {
                                        let mut vm = BTreeMap::new();
                                        vm.insert(
                                            "Position".into(),
                                            ShadowValue::from_vec3(Vec3::xy(p.x, p.y), true),
                                        );
                                        vm.insert("Bulge".into(), ShadowValue::from_f64(bulge));
                                        ShadowValue::Structure(Structure {
                                            type_name: "netDxf.Entities.HatchPolylineVertex".into(),
                                            fields: vm,
                                        })
                                    })
                                    .collect();
                                em.insert("Vertexes".into(), ShadowValue::sequence(pvs));
                            }
                        }
                        edge_vals.push(ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.HatchBoundaryEdge".into(),
                            fields: em,
                        }));
                    }
                    let mut bpm = BTreeMap::new();
                    bpm.insert(
                        "Flags".into(),
                        ShadowValue::from_f64(bp.path_type_flags.bits() as f64),
                    );
                    bpm.insert("Edges".into(), ShadowValue::sequence(edge_vals));
                    bpaths.push(ShadowValue::Structure(Structure {
                        type_name: "netDxf.Entities.HatchBoundaryPath".into(),
                        fields: bpm,
                    }));
                }
                props.insert("BoundaryPaths".into(), ShadowValue::sequence(bpaths));
                "netDxf.Entities.Hatch"
            }
            EntityObject::Dimension(d) => {
                if !d.block_name.is_empty() {
                    let bcanon = lookup.canonical_block(&d.block_name);
                    props.insert(
                        "Block".into(),
                        ShadowValue::reference(ObjectId::new(format!("O:Block:{bcanon}"))),
                    );
                }
                props.insert(
                    "BlockName".into(),
                    ShadowValue::from_string(d.block_name.clone()),
                );
                props.insert(
                    "DimensionType".into(),
                    ShadowValue::from_string(format!("{:?}", d.dimension_type)),
                );
                let dcanon = lookup.canonical_dimension_style(&d.style);
                props.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:DimensionStyle:{dcanon}"))),
                );
                props.insert("StyleName".into(), ShadowValue::from_string(d.style.clone()));
                if let Some(ref ut) = d.user_text {
                    props.insert("UserText".into(), ShadowValue::from_string(ut.clone()));
                }
                props.insert("Measurement".into(), ShadowValue::from_f64(d.measurement));
                props.insert("Elevation".into(), ShadowValue::from_f64(d.elevation));
                props.insert("Rotation".into(), ShadowValue::from_f64(d.rotation));
                props.insert("ObliqueAngle".into(), ShadowValue::from_f64(d.oblique_angle));
                props.insert("TextRotation".into(), ShadowValue::from_f64(d.text_rotation));
                props.insert(
                    "DefinitionPoint".into(),
                    ShadowValue::from_vec3(to_v3(d.definition_point), false),
                );
                props.insert(
                    "TextReferencePoint".into(),
                    ShadowValue::from_vec3(
                        Vec3::new(d.text_reference_point.x, d.text_reference_point.y, d.elevation),
                        false,
                    ),
                );
                props.insert(
                    "FirstReferencePoint".into(),
                    ShadowValue::from_vec3(to_v3(d.first_reference_point), false),
                );
                props.insert(
                    "SecondReferencePoint".into(),
                    ShadowValue::from_vec3(to_v3(d.second_reference_point), false),
                );
                props.insert(
                    "ArcDefinitionPoint".into(),
                    ShadowValue::from_vec3(to_v3(d.arc_definition_point), false),
                );
                if d.second_arc_definition_point != Vector3::ZERO {
                    props.insert(
                        "SecondArcDefinitionPoint".into(),
                        ShadowValue::from_vec3(to_v3(d.second_arc_definition_point), false),
                    );
                }
                if d.horizontal_direction.abs() > 1e-12 {
                    props.insert(
                        "HorizontalDirection".into(),
                        ShadowValue::from_f64(d.horizontal_direction),
                    );
                }
                if d.is_partial {
                    props.insert("IsPartial".into(), ShadowValue::from_bool(true));
                    props.insert(
                        "ArcStartParameter".into(),
                        ShadowValue::from_f64(d.arc_start_parameter),
                    );
                    props.insert(
                        "ArcEndParameter".into(),
                        ShadowValue::from_f64(d.arc_end_parameter),
                    );
                }
                if d.has_leader {
                    props.insert("HasLeader".into(), ShadowValue::from_bool(true));
                    if let Some(lp1) = d.leader_point1 {
                        props.insert(
                            "LeaderPoint1".into(),
                            ShadowValue::from_vec3(to_v3(lp1), false),
                        );
                    }
                    if let Some(lp2) = d.leader_point2 {
                        props.insert(
                            "LeaderPoint2".into(),
                            ShadowValue::from_vec3(to_v3(lp2), false),
                        );
                    }
                }
                props.insert(
                    "OrdinateAxis".into(),
                    ShadowValue::from_string(format!("{:?}", d.ordinate_axis)),
                );
                props.insert("LeaderLength".into(), ShadowValue::from_f64(d.leader_length));
                props.insert(
                    "TextPositionManuallySet".into(),
                    ShadowValue::from_bool(d.text_position_manually_set_flag),
                );
                props.insert(
                    "AttachmentPoint".into(),
                    ShadowValue::from_string(format!("{:?}", d.attachment_point)),
                );
                props.insert(
                    "LineSpacingStyle".into(),
                    ShadowValue::from_string(format!("{:?}", d.line_spacing_style)),
                );
                props.insert(
                    "LineSpacingFactor".into(),
                    ShadowValue::from_f64(d.line_spacing_factor),
                );
                if !d.style_overrides_list.is_empty() {
                    let overrides: Vec<ShadowValue> = d
                        .style_overrides_list
                        .iter()
                        .map(|ov| {
                            let mut of = BTreeMap::new();
                            of.insert(
                                "Type".into(),
                                ShadowValue::from_string(format!("{:?}", ov.override_type)),
                            );
                            let val = match &ov.value {
                                DimensionStyleOverrideValue::Bool(b) => ShadowValue::from_bool(*b),
                                DimensionStyleOverrideValue::Int16(n) => {
                                    ShadowValue::from_f64(*n as f64)
                                }
                                DimensionStyleOverrideValue::Float64(f) => {
                                    ShadowValue::from_f64(*f)
                                }
                                DimensionStyleOverrideValue::Char(ch) => {
                                    ShadowValue::from_string(ch.to_string())
                                }
                                DimensionStyleOverrideValue::String(s) => {
                                    ShadowValue::from_string(s.clone())
                                }
                                DimensionStyleOverrideValue::OptionalString(opt) => match opt {
                                    Some(s) => ShadowValue::from_string(s.clone()),
                                    None => ShadowValue::null(),
                                },
                                DimensionStyleOverrideValue::Color(c) => capture_color_struct(*c),
                                DimensionStyleOverrideValue::OptionalColor(opt) => match opt {
                                    Some(c) => capture_color_struct(*c),
                                    None => ShadowValue::null(),
                                },
                                DimensionStyleOverrideValue::Lineweight(lw) => {
                                    ShadowValue::from_f64(lineweight_raw(*lw) as f64)
                                }
                                DimensionStyleOverrideValue::TextVerticalPlacement(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::TextHorizontalPlacement(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::TextDirection(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::FitOptions(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::FitTextMove(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::LinearUnitType(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::AngleUnitType(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::FractionFormatType(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::TolerancesDisplayMethod(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                                DimensionStyleOverrideValue::TolerancesVerticalPlacement(v) => {
                                    ShadowValue::from_string(format!("{v:?}"))
                                }
                            };
                            of.insert("Value".into(), val);
                            ShadowValue::Structure(Structure {
                                type_name: "netDxf.Tables.DimensionStyleOverride".into(),
                                fields: of,
                            })
                        })
                        .collect();
                    props.insert("StyleOverrides".into(), ShadowValue::sequence(overrides));
                }
                "netDxf.Entities.Dimension"
            }
            EntityObject::Leader(ld) => {
                let verts: Vec<ShadowValue> = ld
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(Vec3::new(v.x, v.y, ld.elevation), false))
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("Elevation".into(), ShadowValue::from_f64(ld.elevation));
                props.insert(
                    "ShowArrowhead".into(),
                    ShadowValue::from_bool(ld.show_arrowhead),
                );
                props.insert(
                    "PathType".into(),
                    ShadowValue::from_string(format!("{:?}", ld.path_type)),
                );
                props.insert("HasHookline".into(), ShadowValue::from_bool(ld.has_hookline));
                props.insert(
                    "HooklineDirection".into(),
                    ShadowValue::from_f64(ld.hookline_direction as f64),
                );
                let style_canon = lookup.canonical_dimension_style(&ld.style);
                props.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!(
                        "O:DimensionStyle:{style_canon}"
                    ))),
                );
                "netDxf.Entities.Leader"
            }
            EntityObject::Ray(r) => {
                props.insert("Origin".into(), ShadowValue::from_vec3(to_v3(r.origin), false));
                props.insert(
                    "Direction".into(),
                    ShadowValue::from_vec3(to_v3(r.direction), false),
                );
                "netDxf.Entities.Ray"
            }
            EntityObject::XLine(x) => {
                props.insert("Origin".into(), ShadowValue::from_vec3(to_v3(x.origin), false));
                props.insert(
                    "Direction".into(),
                    ShadowValue::from_vec3(to_v3(x.direction), false),
                );
                "netDxf.Entities.XLine"
            }
            EntityObject::PolyfaceMesh(pm) => {
                let verts: Vec<ShadowValue> = pm
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                let faces: Vec<ShadowValue> = pm
                    .faces
                    .iter()
                    .map(|f| {
                        let mut ff = BTreeMap::new();
                        ff.insert(
                            "VertexIndexes".into(),
                            ShadowValue::sequence(
                                f.vertex_indexes
                                    .iter()
                                    .map(|&i| ShadowValue::from_f64(i as f64))
                                    .collect(),
                            ),
                        );
                        if let Some(col) = f.face_color {
                            ff.insert("Color".into(), capture_color_struct(col));
                        }
                        if let Some(ref lay) = f.face_layer {
                            let lcanon = lookup.canonical_layer(lay);
                            ff.insert("Layer".into(), ShadowValue::from_string(lcanon.to_string()));
                            ff.insert(
                                "LayerRef".into(),
                                ShadowValue::reference(ObjectId::new(format!("O:Layer:{lcanon}"))),
                            );
                        }
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.PolyfaceMeshFace".into(),
                            fields: ff,
                        })
                    })
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("Faces".into(), ShadowValue::sequence(faces));
                "netDxf.Entities.PolyfaceMesh"
            }
            EntityObject::Mesh(m) => {
                let verts: Vec<ShadowValue> = m
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                let faces: Vec<ShadowValue> = m
                    .faces
                    .iter()
                    .map(|f| {
                        ShadowValue::sequence(
                            f.iter().map(|&i| ShadowValue::from_f64(i as f64)).collect(),
                        )
                    })
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("Faces".into(), ShadowValue::sequence(faces));
                "netDxf.Entities.Mesh"
            }
            EntityObject::Wipeout(w) => {
                props.insert("Elevation".into(), ShadowValue::from_f64(w.elevation));
                props.insert("ClipModeInverted".into(), ShadowValue::from_bool(w.clip_mode_inverted));
                let verts: Vec<ShadowValue> = w
                    .clipping_boundary
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(Vec3::xy(v.x, v.y), true))
                    .collect();
                props.insert("ClippingBoundary".into(), ShadowValue::sequence(verts));
                "netDxf.Entities.Wipeout"
            }
            EntityObject::Image(img) => {
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(img.position), false),
                );
                props.insert("Width".into(), ShadowValue::from_f64(img.width));
                props.insert("Height".into(), ShadowValue::from_f64(img.height));
                props.insert("Rotation".into(), ShadowValue::from_f64(img.rotation));
                props.insert(
                    "Uvector".into(),
                    ShadowValue::from_vec3(to_v3(img.uvector()), false),
                );
                props.insert(
                    "Vvector".into(),
                    ShadowValue::from_vec3(to_v3(img.vvector()), false),
                );
                props.insert(
                    "DefinitionName".into(),
                    ShadowValue::from_string(img.definition_name.clone()),
                );
                let (file_name, px_w, px_h) = lookup
                    .image_defs
                    .get(&img.definition_name.to_ascii_lowercase())
                    .cloned()
                    .unwrap_or_else(|| {
                        (
                            img.definition_name.clone(),
                            img.image_size.x.max(1.0),
                            img.image_size.y.max(1.0),
                        )
                    });
                props.insert("FileName".into(), ShadowValue::from_string(file_name));
                props.insert("PixelWidth".into(), ShadowValue::from_f64(px_w));
                props.insert("PixelHeight".into(), ShadowValue::from_f64(px_h));
                props.insert("Brightness".into(), ShadowValue::from_f64(img.brightness as f64));
                props.insert("Contrast".into(), ShadowValue::from_f64(img.contrast as f64));
                props.insert("Fade".into(), ShadowValue::from_f64(img.fade as f64));
                props.insert(
                    "ShowImage".into(),
                    ShadowValue::from_bool(
                        img.display_options.contains(ImageDisplayFlags::SHOW_IMAGE)
                            || img.display_options.is_empty(),
                    ),
                );
                props.insert(
                    "UseClippingBoundary".into(),
                    ShadowValue::from_bool(
                        img.display_options
                            .contains(ImageDisplayFlags::USE_CLIPPING_BOUNDARY)
                            || img.display_options.is_empty(),
                    ),
                );
                props.insert(
                    "DisplayOptions".into(),
                    ShadowValue::from_f64(img.display_options.bits() as f64),
                );
                props.insert("Clipping".into(), ShadowValue::from_bool(img.clipping));
                props.insert(
                    "ClipOutside".into(),
                    ShadowValue::from_bool(img.clip_mode_inverted),
                );
                if let Some(ref cb) = img.clipping_boundary {
                    let verts: Vec<ShadowValue> = cb
                        .vertexes
                        .iter()
                        .map(|&v| ShadowValue::from_vec3(Vec3::xy(v.x, v.y), true))
                        .collect();
                    props.insert("ClippingBoundary".into(), ShadowValue::sequence(verts));
                }
                "netDxf.Entities.Image"
            }
            EntityObject::Viewport(vp) => {
                props.insert("Center".into(), ShadowValue::from_vec3(to_v3(vp.center), false));
                props.insert("Width".into(), ShadowValue::from_f64(vp.width));
                props.insert("Height".into(), ShadowValue::from_f64(vp.height));
                props.insert("Stacking".into(), ShadowValue::from_f64(vp.stacking as f64));
                props.insert("Id".into(), ShadowValue::from_f64(vp.id as f64));
                props.insert(
                    "ViewCenter".into(),
                    ShadowValue::from_vec3(Vec3::xy(vp.view_center.x, vp.view_center.y), true),
                );
                props.insert("ViewHeight".into(), ShadowValue::from_f64(vp.view_height));
                props.insert(
                    "ViewTarget".into(),
                    ShadowValue::from_vec3(to_v3(vp.view_target), false),
                );
                props.insert(
                    "ViewDirection".into(),
                    ShadowValue::from_vec3(to_v3(vp.view_direction), false),
                );
                props.insert("LensLength".into(), ShadowValue::from_f64(vp.lens_length));
                props.insert(
                    "FrontClipPlane".into(),
                    ShadowValue::from_f64(vp.front_clip_plane),
                );
                props.insert(
                    "BackClipPlane".into(),
                    ShadowValue::from_f64(vp.back_clip_plane),
                );
                props.insert("TwistAngle".into(), ShadowValue::from_f64(vp.twist_angle));
                props.insert("Status".into(), ShadowValue::from_f64(vp.status.bits() as f64));
                if !vp.frozen_layers.is_empty() {
                    let fl: Vec<ShadowValue> = vp
                        .frozen_layers
                        .iter()
                        .map(|n| ShadowValue::from_string(n.clone()))
                        .collect();
                    props.insert("FrozenLayers".into(), ShadowValue::sequence(fl));
                }
                if let Some(cb) = &vp.clipping_boundary {
                    let clip_id = lookup
                        .handle_to_object_id
                        .get(&cb.to_ascii_uppercase())
                        .cloned()
                        .unwrap_or_else(|| ObjectId::new(format!("H:{cb}")));
                    props.insert(
                        "ClippingBoundary".into(),
                        ShadowValue::reference(clip_id),
                    );
                }
                "netDxf.Entities.Viewport"
            }
            EntityObject::Helix(hx) => {
                props.insert(
                    "AxisBasePoint".into(),
                    ShadowValue::from_vec3(to_v3(hx.axis_base_point), false),
                );
                props.insert(
                    "StartPoint".into(),
                    ShadowValue::from_vec3(to_v3(hx.start_point), false),
                );
                props.insert(
                    "AxisVector".into(),
                    ShadowValue::from_vec3(to_v3(hx.axis_vector), false),
                );
                props.insert("BaseRadius".into(), ShadowValue::from_f64(hx.radius));
                props.insert("TopRadius".into(), ShadowValue::from_f64(hx.radius));
                props.insert("Turns".into(), ShadowValue::from_f64(hx.turns));
                props.insert("TurnHeight".into(), ShadowValue::from_f64(hx.turn_height));
                props.insert(
                    "Height".into(),
                    ShadowValue::from_f64(hx.turns * hx.turn_height),
                );
                props.insert(
                    "Handedness".into(),
                    ShadowValue::from_string(if hx.handedness {
                        "CounterClockwise"
                    } else {
                        "Clockwise"
                    }),
                );
                if let Some(ref sp) = hx.spline {
                    let cps: Vec<ShadowValue> = sp
                        .control_points
                        .iter()
                        .map(|&p| ShadowValue::from_vec3(to_v3(p), false))
                        .collect();
                    let wts: Vec<ShadowValue> = sp
                        .weights
                        .iter()
                        .map(|&w| ShadowValue::from_f64(w))
                        .collect();
                    let kts: Vec<ShadowValue> = sp
                        .knots
                        .iter()
                        .map(|&k| ShadowValue::from_f64(k))
                        .collect();
                    props.insert("ControlPoints".into(), ShadowValue::sequence(cps));
                    props.insert("Weights".into(), ShadowValue::sequence(wts));
                    props.insert("Knots".into(), ShadowValue::sequence(kts));
                    props.insert("Degree".into(), ShadowValue::from_f64(sp.degree as f64));
                }
                "netDxf.Entities.Helix"
            }
            EntityObject::PolygonMesh(pm) => {
                let verts: Vec<ShadowValue> = pm
                    .vertexes
                    .iter()
                    .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("M".into(), ShadowValue::from_f64(pm.m as f64));
                props.insert("N".into(), ShadowValue::from_f64(pm.n as f64));
                props.insert(
                    "IsClosedInM".into(),
                    ShadowValue::from_bool(pm.is_closed_in_m),
                );
                props.insert(
                    "IsClosedInN".into(),
                    ShadowValue::from_bool(pm.is_closed_in_n),
                );
                "netDxf.Entities.PolygonMesh"
            }
            EntityObject::Underlay(u) => {
                props.insert(
                    "UnderlayType".into(),
                    ShadowValue::from_string(match u.underlay_type {
                        UnderlayType::PDF => "PDF",
                        UnderlayType::DGN => "DGN",
                        UnderlayType::DWF => "DWF",
                    }),
                );
                props.insert(
                    "DefinitionName".into(),
                    ShadowValue::from_string(u.definition_name.clone()),
                );
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(u.position), false),
                );
                props.insert(
                    "Scale".into(),
                    ShadowValue::from_vec3(Vec3::new(u.scale.x, u.scale.y, u.scale_z_value), false),
                );
                props.insert("Rotation".into(), ShadowValue::from_f64(u.rotation));
                props.insert("Contrast".into(), ShadowValue::from_f64(u.contrast as f64));
                props.insert("Fade".into(), ShadowValue::from_f64(u.fade as f64));
                props.insert(
                    "DisplayOptions".into(),
                    ShadowValue::from_f64(u.display_options.bits() as f64),
                );
                props.insert(
                    "ShowUnderlay".into(),
                    ShadowValue::from_bool(
                        u.display_options.contains(UnderlayDisplayFlags::SHOW_UNDERLAY),
                    ),
                );
                props.insert(
                    "ClippingOn".into(),
                    ShadowValue::from_bool(
                        u.display_options.contains(UnderlayDisplayFlags::CLIPPING_ON),
                    ),
                );
                props.insert(
                    "Monochrome".into(),
                    ShadowValue::from_bool(
                        u.display_options.contains(UnderlayDisplayFlags::MONOCHROME),
                    ),
                );
                props.insert(
                    "AdjustForBackground".into(),
                    ShadowValue::from_bool(
                        u.display_options
                            .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND),
                    ),
                );
                props.insert(
                    "ClipInsideMode".into(),
                    ShadowValue::from_bool(
                        u.display_options
                            .contains(UnderlayDisplayFlags::CLIP_INSIDE_MODE),
                    ),
                );
                if let Some(ref cb) = u.clipping_boundary {
                    let verts: Vec<ShadowValue> = cb
                        .vertexes
                        .iter()
                        .map(|&v| ShadowValue::from_vec3(Vec3::xy(v.x, v.y), true))
                        .collect();
                    props.insert("ClippingBoundary".into(), ShadowValue::sequence(verts));
                }
                "netDxf.Entities.Underlay"
            }
            EntityObject::MLine(ml) => {
                let verts: Vec<ShadowValue> = ml
                    .vertexes
                    .iter()
                    .map(|v| {
                        let mut vf = BTreeMap::new();
                        vf.insert(
                            "Position".into(),
                            ShadowValue::from_vec3(
                                Vec3::new(v.position.x, v.position.y, ml.elevation),
                                false,
                            ),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.MLineVertex".into(),
                            fields: vf,
                        })
                    })
                    .collect();
                props.insert("Vertexes".into(), ShadowValue::sequence(verts));
                props.insert("Elevation".into(), ShadowValue::from_f64(ml.elevation));
                props.insert("Scale".into(), ShadowValue::from_f64(ml.scale));
                props.insert(
                    "IsClosed".into(),
                    ShadowValue::from_bool(ml.flags.contains(MLineFlags::CLOSED)),
                );
                props.insert(
                    "NoStartCaps".into(),
                    ShadowValue::from_bool(ml.flags.contains(MLineFlags::NO_START_CAPS)),
                );
                props.insert(
                    "NoEndCaps".into(),
                    ShadowValue::from_bool(ml.flags.contains(MLineFlags::NO_END_CAPS)),
                );
                props.insert(
                    "Justification".into(),
                    ShadowValue::from_string(format!("{:?}", ml.justification)),
                );
                let mut st_fields = BTreeMap::new();
                if let Some(ms) = lookup.mline_styles.get(&ml.style.to_ascii_lowercase()) {
                    let elems: Vec<ShadowValue> = ms
                        .elements
                        .iter()
                        .map(|(o, col, lt)| {
                            let mut ef = BTreeMap::new();
                            ef.insert("Offset".into(), ShadowValue::from_f64(*o));
                            if *col != 0 {
                                ef.insert("ColorArgb".into(), ShadowValue::from_f64(*col as f64));
                            }
                            if !lt.is_empty() {
                                let lt_canon = lookup.canonical_linetype(lt);
                                ef.insert("Linetype".into(), ShadowValue::from_string(lt_canon.to_string()));
                            }
                            ShadowValue::Structure(Structure {
                                type_name: "netDxf.Objects.MLineStyleElement".into(),
                                fields: ef,
                            })
                        })
                        .collect();
                    st_fields.insert("Elements".into(), ShadowValue::sequence(elems));
                    st_fields.insert("Flags".into(), ShadowValue::from_f64(ms.flags as f64));
                    st_fields.insert("StartAngle".into(), ShadowValue::from_f64(ms.start_angle));
                    st_fields.insert("EndAngle".into(), ShadowValue::from_f64(ms.end_angle));
                    st_fields.insert("FillOn".into(), ShadowValue::from_bool(ms.fill_on));
                    st_fields.insert(
                        "FillColorArgb".into(),
                        ShadowValue::from_f64(ms.fill_argb as f64),
                    );
                }
                props.insert(
                    "Style".into(),
                    ShadowValue::Structure(Structure {
                        type_name: "netDxf.Objects.MLineStyle".into(),
                        fields: st_fields,
                    }),
                );
                "netDxf.Entities.MLine"
            }
            EntityObject::Tolerance(tol) => {
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(tol.position), false),
                );
                props.insert("Rotation".into(), ShadowValue::from_f64(tol.rotation));
                props.insert("TextHeight".into(), ShadowValue::from_f64(tol.text_height));
                let (s, c) = tol.rotation.to_radians().sin_cos();
                props.insert(
                    "XAxisVector".into(),
                    ShadowValue::from_vec3(Vec3::new(c, s, 0.0), false),
                );
                let dcanon = lookup.canonical_dimension_style(&tol.style);
                props.insert(
                    "Style".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:DimensionStyle:{dcanon}"))),
                );
                let capture_tol_entry = |entry: &netdxf::entities::ToleranceEntry| -> ShadowValue {
                    let mut ef = BTreeMap::new();
                    ef.insert(
                        "GeometricSymbol".into(),
                        ShadowValue::from_string(format!("{:?}", entry.geometric_symbol)),
                    );
                    let capture_tv = |tv: &netdxf::entities::ToleranceValue| -> ShadowValue {
                        let mut tf = BTreeMap::new();
                        tf.insert("ShowDiameterSymbol".into(), ShadowValue::from_bool(tv.show_diameter_symbol));
                        tf.insert("Value".into(), ShadowValue::from_string(tv.value.clone()));
                        tf.insert(
                            "MaterialCondition".into(),
                            ShadowValue::from_string(format!("{:?}", tv.material_condition)),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.ToleranceValue".into(),
                            fields: tf,
                        })
                    };
                    let capture_dv = |dv: &netdxf::entities::DatumReferenceValue| -> ShadowValue {
                        let mut df = BTreeMap::new();
                        df.insert("Value".into(), ShadowValue::from_string(dv.value.clone()));
                        df.insert(
                            "MaterialCondition".into(),
                            ShadowValue::from_string(format!("{:?}", dv.material_condition)),
                        );
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.DatumReferenceValue".into(),
                            fields: df,
                        })
                    };
                    if let Some(ref t1) = entry.tolerance1 {
                        ef.insert("Tolerance1".into(), capture_tv(t1));
                    }
                    if let Some(ref t2) = entry.tolerance2 {
                        ef.insert("Tolerance2".into(), capture_tv(t2));
                    }
                    if let Some(ref d1) = entry.datum1 {
                        ef.insert("Datum1".into(), capture_dv(d1));
                    }
                    if let Some(ref d2) = entry.datum2 {
                        ef.insert("Datum2".into(), capture_dv(d2));
                    }
                    if let Some(ref d3) = entry.datum3 {
                        ef.insert("Datum3".into(), capture_dv(d3));
                    }
                    ShadowValue::Structure(Structure {
                        type_name: "netDxf.Entities.ToleranceEntry".into(),
                        fields: ef,
                    })
                };
                if let Some(ref e1) = tol.entry1 {
                    props.insert("Entry1".into(), capture_tol_entry(e1));
                }
                if let Some(ref e2) = tol.entry2 {
                    props.insert("Entry2".into(), capture_tol_entry(e2));
                }
                if !tol.projected_tolerance_zone_value.is_empty() {
                    props.insert(
                        "ProjectedToleranceZoneValue".into(),
                        ShadowValue::from_string(tol.projected_tolerance_zone_value.clone()),
                    );
                }
                if tol.show_projected_tolerance_zone_symbol {
                    props.insert(
                        "ShowProjectedToleranceZoneSymbol".into(),
                        ShadowValue::from_bool(true),
                    );
                }
                if !tol.datum_identifier.is_empty() {
                    props.insert(
                        "DatumIdentifier".into(),
                        ShadowValue::from_string(tol.datum_identifier.clone()),
                    );
                }
                let val = if !tol.raw_string.is_empty() {
                    tol.raw_string.clone()
                } else {
                    tol.to_string_representation()
                };
                props.insert("Value".into(), ShadowValue::from_string(val));
                "netDxf.Entities.Tolerance"
            }
            EntityObject::MultiLeader(ml) => {
                props.insert(
                    "ArrowheadSize".into(),
                    ShadowValue::from_f64(ml.arrowhead_size),
                );
                let style_cap = lookup.mleader_styles.get(&ml.style_name.to_ascii_lowercase());
                let landing_gap = style_cap.map_or(0.09, |s| s.landing_gap);
                props.insert("LandingGap".into(), ShadowValue::from_f64(landing_gap));
                let arrow_name = ml
                    .arrow_heads
                    .first()
                    .and_then(|ah| lookup.block_handles.get(&ah.block_handle.to_ascii_uppercase()).cloned())
                    .or_else(|| style_cap.and_then(|s| s.arrow_head_name.clone()));
                if let Some(an) = arrow_name {
                    props.insert("ArrowheadName".into(), ShadowValue::from_string(an));
                }
                if !ml.block_attributes.is_empty() {
                    let battrs: Vec<ShadowValue> = ml
                        .block_attributes
                        .iter()
                        .map(|ba| {
                            let mut bf = BTreeMap::new();
                            bf.insert(
                                "AttributeDefinitionHandle".into(),
                                ShadowValue::from_string(ba.attribute_definition_handle.to_ascii_uppercase()),
                            );
                            bf.insert("Index".into(), ShadowValue::from_f64(ba.index as f64));
                            bf.insert("Width".into(), ShadowValue::from_f64(ba.width));
                            bf.insert("Text".into(), ShadowValue::from_string(ba.text.clone()));
                            ShadowValue::Structure(Structure {
                                type_name: "netDxf.Entities.MLeaderBlockAttribute".into(),
                                fields: bf,
                            })
                        })
                        .collect();
                    props.insert("BlockAttributes".into(), ShadowValue::sequence(battrs));
                }
                props.insert(
                    "EnableLanding".into(),
                    ShadowValue::from_bool(ml.enable_landing),
                );
                props.insert(
                    "EnableDogleg".into(),
                    ShadowValue::from_bool(ml.enable_dogleg),
                );
                props.insert(
                    "ContentScale".into(),
                    ShadowValue::from_f64(ml.content_scale),
                );
                let ml_ts_canon = lookup.canonical_text_style(&ml.text_style);
                props.insert(
                    "TextStyle".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{ml_ts_canon}"))),
                );
                props.insert(
                    "ContentType".into(),
                    ShadowValue::from_string(format!("{:?}", ml.content_type)),
                );
                props.insert(
                    "LeaderType".into(),
                    ShadowValue::from_string(match ml.leader_line_type {
                        2 => "Spline",
                        0 => "None",
                        _ => "Straight",
                    }),
                );
                props.insert("Text".into(), ShadowValue::from_string(ml.text.clone()));
                props.insert(
                    "TextPosition".into(),
                    ShadowValue::from_vec3(to_v3(ml.text_location), false),
                );
                props.insert("TextHeight".into(), ShadowValue::from_f64(ml.text_height));
                props.insert("TextWidth".into(), ShadowValue::from_f64(ml.text_width));
                props.insert(
                    "TextRotation".into(),
                    ShadowValue::from_f64(ml.text_rotation),
                );
                props.insert(
                    "BlockLocation".into(),
                    ShadowValue::from_vec3(to_v3(ml.block_position), false),
                );
                props.insert(
                    "BlockScale".into(),
                    ShadowValue::from_vec3(to_v3(ml.block_scale), false),
                );
                props.insert(
                    "BlockRotation".into(),
                    ShadowValue::from_f64(ml.block_rotation),
                );
                if let Some(ref bn) = ml.block_name {
                    let bcanon = lookup.canonical_block(bn);
                    props.insert(
                        "Block".into(),
                        ShadowValue::reference(ObjectId::new(format!("O:Block:{bcanon}"))),
                    );
                }
                let leader_vals: Vec<ShadowValue> = ml
                    .leaders
                    .iter()
                    .map(|node| {
                        let mut nf = BTreeMap::new();
                        nf.insert(
                            "LandingPoint".into(),
                            ShadowValue::from_vec3(to_v3(node.last_leader_line_point), false),
                        );
                        nf.insert(
                            "DoglegDirection".into(),
                            ShadowValue::from_vec3(to_v3(node.dogleg_vector), false),
                        );
                        nf.insert(
                            "DoglegLength".into(),
                            ShadowValue::from_f64(node.dogleg_length),
                        );
                        let lines: Vec<ShadowValue> = node
                            .leader_lines
                            .iter()
                            .map(|ln| {
                                let mut lf = BTreeMap::new();
                                lf.insert(
                                    "Vertexes".into(),
                                    ShadowValue::sequence(
                                        ln.points
                                            .iter()
                                            .map(|&p| ShadowValue::from_vec3(to_v3(p), false))
                                            .collect(),
                                    ),
                                );
                                ShadowValue::Structure(Structure {
                                    type_name: "netDxf.Entities.MLeaderLine".into(),
                                    fields: lf,
                                })
                            })
                            .collect();
                        nf.insert("Lines".into(), ShadowValue::sequence(lines));
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.MLeaderNode".into(),
                            fields: nf,
                        })
                    })
                    .collect();
                props.insert("Leaders".into(), ShadowValue::sequence(leader_vals));
                "netDxf.Entities.MultiLeader"
            }
            EntityObject::Shape(sh) => {
                props.insert("Name".into(), ShadowValue::from_string(sh.name.clone()));
                let style_val = if let Some((canon_name, _)) =
                    lookup.shape_styles.get(&sh.style.to_ascii_lowercase())
                {
                    ShadowValue::reference(ObjectId::new(format!("O:ShapeStyle:{canon_name}")))
                } else {
                    ShadowValue::from_string(sh.style.clone())
                };
                props.insert("Style".into(), style_val);
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(sh.position), false),
                );
                props.insert("Size".into(), ShadowValue::from_f64(sh.size));
                props.insert("Height".into(), ShadowValue::from_f64(sh.size));
                props.insert("Rotation".into(), ShadowValue::from_f64(sh.rotation));
                props.insert("ObliqueAngle".into(), ShadowValue::from_f64(sh.oblique_angle));
                props.insert("WidthFactor".into(), ShadowValue::from_f64(sh.width_factor));
                "netDxf.Entities.Shape"
            }
            EntityObject::Table(tbl) => {
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(tbl.insertion_point), false),
                );
                props.insert(
                    "HorizontalDirection".into(),
                    ShadowValue::from_vec3(to_v3(tbl.horizontal_direction), false),
                );
                if !tbl.block_name.is_empty() {
                    let bcanon = lookup.canonical_block(&tbl.block_name);
                    props.insert(
                        "Block".into(),
                        ShadowValue::reference(ObjectId::new(format!("O:Block:{bcanon}"))),
                    );
                }
                props.insert("RowCount".into(), ShadowValue::from_f64(tbl.row_count as f64));
                props.insert(
                    "ColumnCount".into(),
                    ShadowValue::from_f64(tbl.column_count as f64),
                );
                props.insert(
                    "RowHeights".into(),
                    ShadowValue::sequence(
                        tbl.row_heights
                            .iter()
                            .map(|&h| ShadowValue::from_f64(h))
                            .collect(),
                    ),
                );
                props.insert(
                    "ColumnWidths".into(),
                    ShadowValue::sequence(
                        tbl.column_widths
                            .iter()
                            .map(|&w| ShadowValue::from_f64(w))
                            .collect(),
                    ),
                );
                let cell_vals: Vec<ShadowValue> = tbl
                    .cells
                    .iter()
                    .map(|c| {
                        let mut cf = BTreeMap::new();
                        cf.insert("Row".into(), ShadowValue::from_f64(c.row as f64));
                        cf.insert("Column".into(), ShadowValue::from_f64(c.column as f64));
                        cf.insert("CellType".into(), ShadowValue::from_f64(c.cell_type as f64));
                        cf.insert(
                            "StoredFlags".into(),
                            ShadowValue::from_f64(c.stored_flags as f64),
                        );
                        cf.insert("Text".into(), ShadowValue::from_string(c.text.clone()));
                        cf.insert(
                            "LiteralValue".into(),
                            ShadowValue::from_string(c.text.clone()),
                        );
                        if let Some(ref bn) = c.block_name {
                            cf.insert("BlockName".into(), ShadowValue::from_string(bn.clone()));
                            if !bn.is_empty() {
                                let bcanon = lookup.canonical_block(bn);
                                cf.insert(
                                    "Block".into(),
                                    ShadowValue::reference(ObjectId::new(format!(
                                        "O:Block:{bcanon}"
                                    ))),
                                );
                            }
                        }
                        // Extract optional cell formatting tags (alignment, text height, text/bg/border colors, borders, block scale/rotation, merge spans)
                        let mut fill_enabled = false;
                        let mut fill_aci: Option<i16> = None;
                        let mut fill_true: Option<u32> = None;
                        let mut text_height: Option<f64> = None;
                        let mut text_aci: Option<i16> = None;
                        let mut text_true: Option<u32> = None;
                        let mut block_scale: Option<f64> = None;
                        let mut block_rotation: Option<f64> = None;
                        let mut auto_fit: Option<bool> = None;
                        let mut alignment: Option<i16> = None;
                        let mut row_span: Option<usize> = None;
                        let mut col_span: Option<usize> = None;
                        let mut border_top: Option<bool> = None;
                        let mut border_right: Option<bool> = None;
                        let mut border_bottom: Option<bool> = None;
                        let mut border_left: Option<bool> = None;
                        let mut border_top_aci: Option<i16> = None;
                        let mut border_right_aci: Option<i16> = None;
                        let mut border_bottom_aci: Option<i16> = None;
                        let mut border_left_aci: Option<i16> = None;
                        let mut block_handle_ref: Option<String> = None;
                        for (code, val) in &c.tags {
                            let s = val.trim();
                            match *code {
                                140 => {
                                    if let Ok(h) = s.parse::<f64>() {
                                        if h.is_finite() && h > 0.0 {
                                            text_height = Some(h);
                                        }
                                    }
                                }
                                144 => {
                                    if let Ok(sc) = s.parse::<f64>() {
                                        if sc.is_finite() && sc > 0.0 {
                                            block_scale = Some(sc);
                                        }
                                    }
                                }
                                145 => {
                                    if let Ok(rot) = s.parse::<f64>() {
                                        if rot.is_finite() {
                                            block_rotation = Some(rot);
                                        }
                                    }
                                }
                                170 => {
                                    if let Ok(a) = s.parse::<i16>() {
                                        alignment = Some(a);
                                    }
                                }
                                179 | 284 => {
                                    auto_fit = Some(s == "1" || s.eq_ignore_ascii_case("true"));
                                }
                                283 => {
                                    fill_enabled = s == "1" || s.eq_ignore_ascii_case("true");
                                }
                                62 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        text_aci = Some(ci);
                                    }
                                }
                                63 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        fill_aci = Some(ci);
                                    }
                                }
                                64 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        border_top_aci = Some(ci);
                                    }
                                }
                                65 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        border_right_aci = Some(ci);
                                    }
                                }
                                66 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        border_bottom_aci = Some(ci);
                                    }
                                }
                                68 => {
                                    if let Ok(ci) = s.parse::<i16>() {
                                        border_left_aci = Some(ci);
                                    }
                                }
                                420 => {
                                    if let Ok(tc) = s.parse::<u32>() {
                                        fill_true = Some(tc);
                                    }
                                }
                                421 => {
                                    if let Ok(tc) = s.parse::<u32>() {
                                        text_true = Some(tc);
                                    }
                                }
                                340 => {
                                    if !s.is_empty() && s != "0" {
                                        block_handle_ref = Some(s.to_ascii_uppercase());
                                    }
                                }
                                175 => {
                                    if let Ok(v) = s.parse::<usize>() {
                                        if v > 1 {
                                            col_span = Some(v);
                                        }
                                    }
                                }
                                176 => {
                                    if let Ok(v) = s.parse::<usize>() {
                                        if v > 1 {
                                            row_span = Some(v);
                                        }
                                    }
                                }
                                285 => {
                                    border_top = Some(s != "0" && !s.eq_ignore_ascii_case("false"));
                                }
                                286 => {
                                    border_right =
                                        Some(s != "0" && !s.eq_ignore_ascii_case("false"));
                                }
                                287 => {
                                    border_bottom =
                                        Some(s != "0" && !s.eq_ignore_ascii_case("false"));
                                }
                                288 => {
                                    border_left =
                                        Some(s != "0" && !s.eq_ignore_ascii_case("false"));
                                }
                                _ => {}
                            }
                        }
                        if !cf.contains_key("Block") {
                            if let Some(bh) = block_handle_ref {
                                if let Some(bname) = lookup.block_handles.get(&bh) {
                                    let bcanon = lookup.canonical_block(bname);
                                    cf.insert(
                                        "BlockName".into(),
                                        ShadowValue::from_string(bname.clone()),
                                    );
                                    cf.insert(
                                        "Block".into(),
                                        ShadowValue::reference(ObjectId::new(format!(
                                            "O:Block:{bcanon}"
                                        ))),
                                    );
                                }
                            }
                        }
                        if let Some(th) = text_height {
                            cf.insert("TextHeight".into(), ShadowValue::from_f64(th));
                        }
                        if let Some(sc) = block_scale {
                            cf.insert("BlockScale".into(), ShadowValue::from_f64(sc));
                        }
                        if let Some(rot) = block_rotation {
                            cf.insert("BlockRotation".into(), ShadowValue::from_f64(rot));
                        }
                        if let Some(af) = auto_fit {
                            cf.insert("AutoFit".into(), ShadowValue::from_bool(af));
                        }
                        if let Some(a) = alignment {
                            cf.insert("Alignment".into(), ShadowValue::from_f64(a as f64));
                        }
                        if let Some(tc) = text_true {
                            cf.insert(
                                "TextColorArgb".into(),
                                ShadowValue::from_f64((0xFF00_0000u32 | (tc & 0x00FF_FFFF)) as f64),
                            );
                        } else if let Some(aci) = text_aci {
                            if (1..=255).contains(&aci) {
                                if let Ok(c) = AciColor::from_index(aci) {
                                    cf.insert(
                                        "TextColorArgb".into(),
                                        ShadowValue::from_f64(color_to_argb(c) as f64),
                                    );
                                }
                            }
                        }
                        if fill_enabled {
                            if let Some(tc) = fill_true {
                                cf.insert(
                                    "BackgroundColorArgb".into(),
                                    ShadowValue::from_f64((0xFF00_0000u32 | (tc & 0x00FF_FFFF)) as f64),
                                );
                            } else if let Some(aci) = fill_aci {
                                if let Ok(c) = AciColor::from_index(aci) {
                                    cf.insert(
                                        "BackgroundColorArgb".into(),
                                        ShadowValue::from_f64(color_to_argb(c) as f64),
                                    );
                                }
                            }
                        }
                        for (field_name, aci_opt) in [
                            ("BorderTopColorArgb", border_top_aci),
                            ("BorderRightColorArgb", border_right_aci),
                            ("BorderBottomColorArgb", border_bottom_aci),
                            ("BorderLeftColorArgb", border_left_aci),
                        ] {
                            if let Some(aci) = aci_opt {
                                if (1..=255).contains(&aci) {
                                    if let Ok(c) = AciColor::from_index(aci) {
                                        cf.insert(
                                            field_name.into(),
                                            ShadowValue::from_f64(color_to_argb(c) as f64),
                                        );
                                    }
                                }
                            }
                        }
                        if let Some(rs) = row_span {
                            cf.insert("RowSpan".into(), ShadowValue::from_f64(rs as f64));
                        }
                        if let Some(cs) = col_span {
                            cf.insert("ColumnSpan".into(), ShadowValue::from_f64(cs as f64));
                        }
                        if let Some(b) = border_top {
                            cf.insert("BorderTop".into(), ShadowValue::from_bool(b));
                        }
                        if let Some(b) = border_right {
                            cf.insert("BorderRight".into(), ShadowValue::from_bool(b));
                        }
                        if let Some(b) = border_bottom {
                            cf.insert("BorderBottom".into(), ShadowValue::from_bool(b));
                        }
                        if let Some(b) = border_left {
                            cf.insert("BorderLeft".into(), ShadowValue::from_bool(b));
                        }
                        ShadowValue::Structure(Structure {
                            type_name: "netDxf.Entities.StoredTableCell".into(),
                            fields: cf,
                        })
                    })
                    .collect();
                props.insert("Cells".into(), ShadowValue::sequence(cell_vals));
                "netDxf.Entities.StoredTable"
            }
            EntityObject::Ole2Frame(ole) => {
                props.insert(
                    "UpperLeftCorner".into(),
                    ShadowValue::from_vec3(to_v3(ole.upper_left_corner), false),
                );
                props.insert(
                    "LowerRightCorner".into(),
                    ShadowValue::from_vec3(to_v3(ole.lower_right_corner), false),
                );
                props.insert(
                    "OleClientType".into(),
                    ShadowValue::from_string(ole.ole_client_type.clone()),
                );
                let preview = crate::OleRasterPreview::read(ole);
                if !matches!(preview, ShadowValue::Null(_)) {
                    props.insert(crate::OleRasterPreview::PROPERTY.into(), preview);
                }
                "netDxf.Entities.Ole2Frame"
            }
            EntityObject::Light(lt) => {
                props.insert("Name".into(), ShadowValue::from_string(lt.name.clone()));
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(lt.position), false),
                );
                props.insert(
                    "Target".into(),
                    ShadowValue::from_vec3(to_v3(lt.target), false),
                );
                props.insert(
                    "LightType".into(),
                    ShadowValue::from_string(format!("{:?}", lt.light_type)),
                );
                props.insert("Intensity".into(), ShadowValue::from_f64(lt.intensity));
                props.insert("Status".into(), ShadowValue::from_bool(lt.status));
                "netDxf.Entities.Light"
            }
            EntityObject::Section(sec) => {
                props.insert("Name".into(), ShadowValue::from_string(sec.name.clone()));
                props.insert(
                    "Vertexes".into(),
                    ShadowValue::sequence(
                        sec.vertices
                            .iter()
                            .map(|&v| ShadowValue::from_vec3(to_v3(v), false))
                            .collect(),
                    ),
                );
                props.insert(
                    "VerticalDirection".into(),
                    ShadowValue::from_vec3(to_v3(sec.vertical_direction), false),
                );
                props.insert("TopHeight".into(), ShadowValue::from_f64(sec.top_height));
                props.insert("BottomHeight".into(), ShadowValue::from_f64(sec.bottom_height));
                "netDxf.Entities.Section"
            }
            EntityObject::Solid3D(s) => {
                capture_acis_metadata(&s.acis, &mut props);
                if let Some(ref hh) = s.history_handle {
                    props.insert("HistoryHandle".into(), ShadowValue::from_string(hh.clone()));
                }
                "netDxf.Entities.Solid3D"
            }
            EntityObject::Body(b) => {
                capture_acis_metadata(&b.acis, &mut props);
                "netDxf.Entities.Body"
            }
            EntityObject::Region(r) => {
                capture_acis_metadata(&r.acis, &mut props);
                "netDxf.Entities.Region"
            }
            EntityObject::OleFrame(ole) => {
                props.insert(
                    "OleVersion".into(),
                    ShadowValue::from_f64(ole.ole_version as f64),
                );
                props.insert(
                    "BinaryDataLength".into(),
                    ShadowValue::from_f64(ole.binary_data.len() as f64),
                );
                "netDxf.Entities.OleFrame"
            }
            EntityObject::Opaque(op) => {
                props.insert(
                    "EntityName".into(),
                    ShadowValue::from_string(op.entity_name.clone()),
                );
                props.insert(
                    "TagCount".into(),
                    ShadowValue::from_f64(op.raw_tags.len() as f64),
                );
                let upper = op.entity_name.to_ascii_uppercase();
                if matches!(
                    upper.as_str(),
                    "SURFACE"
                        | "PLANESURFACE"
                        | "EXTRUDEDSURFACE"
                        | "LOFTEDSURFACE"
                        | "REVOLVEDSURFACE"
                        | "SWEPTSURFACE"
                        | "NURBSURFACE"
                ) {
                    props.insert("SurfaceType".into(), ShadowValue::from_string(upper));
                    "netDxf.Entities.Surface"
                } else {
                    "netDxf.Entities.EntityObject"
                }
            }
        };

        let writable: BTreeSet<String> = props.keys().cloned().collect();
        ShadowObject {
            id,
            type_name: type_name.to_string(),
            kind: ShadowObjectKind::ENTITY,
            properties: props,
            writable_properties: writable,
        }
    }

    /// Synchronizes modified entity properties from the current snapshot back into `doc`.
    pub fn write_back(&self, doc: &mut DxfDocument) -> usize {
        let snap = self.current();
        let mut updated = 0usize;
        for (idx, entity) in doc.entities.iter_mut().enumerate() {
            let id = match entity.common().object.handle.as_deref() {
                Some(h) if !h.is_empty() => ObjectId::new(format!("H:{h}")),
                _ => ObjectId::new(format!("O:Entity:{idx}")),
            };
            if !snap.objects.contains_key(&id) {
                continue;
            }
            let r = snap.read(id);
            let layer = r.field("Layer").text().to_string();
            if !layer.is_empty() && entity.common().layer != layer {
                entity.common_mut().layer = layer;
                updated += 1;
            }
            let visible = r.field("IsVisible").boolean(entity.common().is_visible);
            if entity.common().is_visible != visible {
                entity.common_mut().is_visible = visible;
                updated += 1;
            }
            match entity {
                EntityObject::Line(l) => {
                    let s = r.field("StartPoint").vector(to_v3(l.start_point));
                    let e = r.field("EndPoint").vector(to_v3(l.end_point));
                    let ns = Vector3::new(s.x, s.y, s.z);
                    let ne = Vector3::new(e.x, e.y, e.z);
                    if l.start_point != ns || l.end_point != ne {
                        l.start_point = ns;
                        l.end_point = ne;
                        updated += 1;
                    }
                }
                EntityObject::Circle(c) => {
                    let ctr = r.field("Center").vector(to_v3(c.center));
                    let nc = Vector3::new(ctr.x, ctr.y, ctr.z);
                    let rad = r.field("Radius").number(c.radius);
                    let nr = if rad > 0.0 { rad } else { c.radius };
                    if c.center != nc || c.radius != nr {
                        c.center = nc;
                        c.radius = nr;
                        updated += 1;
                    }
                }
                EntityObject::Arc(a) => {
                    let ctr = r.field("Center").vector(to_v3(a.center));
                    let nc = Vector3::new(ctr.x, ctr.y, ctr.z);
                    let rad = r.field("Radius").number(a.radius);
                    let nr = if rad > 0.0 { rad } else { a.radius };
                    let sa = r.field("StartAngle").number(a.start_angle);
                    let ea = r.field("EndAngle").number(a.end_angle);
                    if a.center != nc || a.radius != nr || a.start_angle != sa || a.end_angle != ea {
                        a.center = nc;
                        a.radius = nr;
                        a.start_angle = sa;
                        a.end_angle = ea;
                        updated += 1;
                    }
                }
                EntityObject::Ellipse(e) => {
                    let ctr = r.field("Center").vector(to_v3(e.center));
                    let nc = Vector3::new(ctr.x, ctr.y, ctr.z);
                    let maj = r.field("MajorAxis").number(e.major_axis);
                    let min = r.field("MinorAxis").number(e.minor_axis);
                    let rot = r.field("Rotation").number(e.rotation);
                    let sa = r.field("StartAngle").number(e.start_angle);
                    let ea = r.field("EndAngle").number(e.end_angle);
                    if e.center != nc
                        || e.major_axis != maj
                        || e.minor_axis != min
                        || e.rotation != rot
                        || e.start_angle != sa
                        || e.end_angle != ea
                    {
                        e.center = nc;
                        e.major_axis = maj;
                        e.minor_axis = min;
                        e.rotation = rot;
                        e.start_angle = sa;
                        e.end_angle = ea;
                        updated += 1;
                    }
                }
                EntityObject::Point(p) => {
                    let pos = r.field("Position").vector(to_v3(p.position));
                    let np = Vector3::new(pos.x, pos.y, pos.z);
                    if p.position != np {
                        p.position = np;
                        updated += 1;
                    }
                }
                EntityObject::Text(t) => {
                    let val_field = r.field("Value");
                    let txt = if val_field.exists() {
                        val_field.text().to_string()
                    } else {
                        t.value.clone()
                    };
                    let pos = r.field("Position").vector(to_v3(t.position));
                    let np = Vector3::new(pos.x, pos.y, pos.z);
                    let h = r.field("Height").number(t.height);
                    let rot = r.field("Rotation").number(t.rotation);
                    if t.value != txt || t.position != np || t.height != h || t.rotation != rot {
                        t.value = txt;
                        t.position = np;
                        t.height = h;
                        t.rotation = rot;
                        updated += 1;
                    }
                }
                EntityObject::MText(m) => {
                    let val_field = r.field("Value");
                    let txt = if val_field.exists() {
                        val_field.text().to_string()
                    } else {
                        m.value.clone()
                    };
                    let pos = r.field("Position").vector(to_v3(m.position));
                    let np = Vector3::new(pos.x, pos.y, pos.z);
                    let h = r.field("Height").number(m.height);
                    let rot = r.field("Rotation").number(m.rotation);
                    if m.value != txt || m.position != np || m.height != h || m.rotation != rot {
                        m.value = txt;
                        m.position = np;
                        m.height = h;
                        m.rotation = rot;
                        updated += 1;
                    }
                }
                EntityObject::Insert(ins) => {
                    let pos = r.field("Position").vector(to_v3(ins.position));
                    let np = Vector3::new(pos.x, pos.y, pos.z);
                    let sc = r.field("Scale").vector(to_v3(ins.scale));
                    let ns = Vector3::new(sc.x, sc.y, sc.z);
                    let rot = r.field("Rotation").number(ins.rotation);
                    if ins.position != np || ins.scale != ns || ins.rotation != rot {
                        ins.position = np;
                        ins.scale = ns;
                        ins.rotation = rot;
                        updated += 1;
                    }
                }
                _ => {}
            }
        }
        updated
    }

    pub fn source_validation(&self) -> ShadowSourceValidationMode {
        self.validation_mode
    }

    pub fn resolve(&self, id: &ObjectId) -> Option<Arc<ShadowObject>> {
        self.current().objects.get(id).cloned()
    }

    pub fn refresh(&self, doc: &DxfDocument) -> ShadowResult<Arc<ShadowSnapshot>> {
        let cur = self.current();
        let next = Self::capture(doc, cur.document_id.clone(), self.capture_options);
        let patch = ShadowGraphPatch::between(&cur, &next)?;
        self.store.apply_patch(&patch)
    }

    pub fn refresh_properties(&self, doc: &DxfDocument) -> ShadowResult<Arc<ShadowSnapshot>> {
        self.refresh(doc)
    }

    pub fn mutate_source<F>(&self, doc: &mut DxfDocument, mutator: F) -> ShadowResult<Arc<ShadowSnapshot>>
    where
        F: FnOnce(&mut DxfDocument),
    {
        mutator(doc);
        self.refresh(doc)
    }

    pub fn convert(value: &ShadowValue) -> Option<String> {
        match value {
            ShadowValue::Atom(a) => Some(a.text.clone()),
            ShadowValue::Reference(r) => Some(r.id.as_str().to_string()),
            _ => None,
        }
    }
}

impl IShadowStore for ShadowSession {
    fn current(&self) -> Arc<ShadowSnapshot> {
        self.store.current()
    }

    fn apply(&self, batch: &ShadowEditBatch) -> ShadowResult<Arc<ShadowSnapshot>> {
        IShadowStore::apply(&self.store, batch)
    }
}

impl IShadowGraphStore for ShadowSession {
    fn apply_patch(&self, patch: &ShadowGraphPatch) -> ShadowResult<Arc<ShadowSnapshot>> {
        self.store.apply_patch(patch)
    }
}
