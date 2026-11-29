use crate::shadow_capture::ShadowCaptureOptions;
use crate::shadow_source_validation_mode::ShadowSourceValidationMode;
use netdxf::entities::{
    Attribute, AttributeFlags, EntityObject, HatchBoundaryPathEdge, HatchFillType, HatchStyle,
    SplineTypeFlags,
};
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

struct CaptureLookup {
    layers: HashMap<String, String>,
    blocks: HashMap<String, String>,
    linetypes: HashMap<String, String>,
    text_styles: HashMap<String, String>,
}

impl CaptureLookup {
    fn from_doc(doc: &DxfDocument) -> Self {
        let mut layers = HashMap::new();
        for l in doc.layers.iter() {
            layers.insert(l.table.name.to_ascii_lowercase(), l.table.name.clone());
        }
        let mut blocks = HashMap::new();
        for b in doc.blocks.iter() {
            blocks.insert(b.table.name.to_ascii_lowercase(), b.table.name.clone());
        }
        let mut linetypes = HashMap::new();
        for lt in doc.linetypes.iter() {
            linetypes.insert(lt.table.name.to_ascii_lowercase(), lt.table.name.clone());
        }
        let mut text_styles = HashMap::new();
        for ts in doc.text_styles.iter() {
            text_styles.insert(ts.table.name.to_ascii_lowercase(), ts.table.name.clone());
        }
        Self {
            layers,
            blocks,
            linetypes,
            text_styles,
        }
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

        // 1. Capture linetypes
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
                .map(|s| ShadowValue::from_f64(s.length()))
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
        root_props.insert("Layers".into(), ShadowValue::sequence(layer_refs));
        root_props.insert("Linetypes".into(), ShadowValue::sequence(linetype_refs));
        root_props.insert("TextStyles".into(), ShadowValue::sequence(text_style_refs));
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
        let style_canon = lookup.canonical_text_style(&att.style);
        props.insert(
            "Style".into(),
            ShadowValue::reference(ObjectId::new(format!("O:TextStyle:{style_canon}"))),
        );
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
                    .map(|v| {
                        let mut m = BTreeMap::new();
                        m.insert(
                            "Position".into(),
                            ShadowValue::from_vec3(Vec3::xy(v.position.x, v.position.y), true),
                        );
                        m.insert("Bulge".into(), ShadowValue::from_f64(v.bulge));
                        m.insert("StartWidth".into(), ShadowValue::from_f64(v.start_width));
                        m.insert("EndWidth".into(), ShadowValue::from_f64(v.end_width));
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
                "netDxf.Entities.MText"
            }
            EntityObject::Insert(ins) => {
                let bcanon = lookup.canonical_block(&ins.block_name);
                props.insert(
                    "Block".into(),
                    ShadowValue::reference(ObjectId::new(format!("O:Block:{bcanon}"))),
                );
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
                props.insert(
                    "IsClosed".into(),
                    ShadowValue::from_bool(sp.flags.contains(SplineTypeFlags::CLOSED)),
                );
                props.insert(
                    "IsClosedPeriodic".into(),
                    ShadowValue::from_bool(
                        sp.flags.contains(SplineTypeFlags::CLOSED)
                            && sp.flags.contains(SplineTypeFlags::PERIODIC),
                    ),
                );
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
                props.insert("IsDouble".into(), ShadowValue::from_bool(h.pattern.is_double));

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
                props.insert("Style".into(), ShadowValue::from_string(d.style.clone()));
                if let Some(ref ut) = d.user_text {
                    props.insert("UserText".into(), ShadowValue::from_string(ut.clone()));
                }
                props.insert("Measurement".into(), ShadowValue::from_f64(d.measurement));
                props.insert("Elevation".into(), ShadowValue::from_f64(d.elevation));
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
                        ShadowValue::sequence(
                            f.vertex_indexes
                                .iter()
                                .map(|&i| ShadowValue::from_f64(i as f64))
                                .collect(),
                        )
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
            EntityObject::Image(img) => {
                props.insert(
                    "Position".into(),
                    ShadowValue::from_vec3(to_v3(img.position), false),
                );
                props.insert("Width".into(), ShadowValue::from_f64(img.width));
                props.insert("Height".into(), ShadowValue::from_f64(img.height));
                props.insert("Rotation".into(), ShadowValue::from_f64(img.rotation));
                props.insert(
                    "DefinitionName".into(),
                    ShadowValue::from_string(img.definition_name.clone()),
                );
                "netDxf.Entities.Image"
            }
            EntityObject::Viewport(vp) => {
                props.insert("Center".into(), ShadowValue::from_vec3(to_v3(vp.center), false));
                props.insert("Width".into(), ShadowValue::from_f64(vp.width));
                props.insert("Height".into(), ShadowValue::from_f64(vp.height));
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
                props.insert("TwistAngle".into(), ShadowValue::from_f64(vp.twist_angle));
                props.insert("Status".into(), ShadowValue::from_f64(vp.status.bits() as f64));
                "netDxf.Entities.Viewport"
            }
            _ => "netDxf.Entities.EntityObject",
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
                    l.start_point = Vector3::new(s.x, s.y, s.z);
                    l.end_point = Vector3::new(e.x, e.y, e.z);
                }
                EntityObject::Circle(c) => {
                    let ctr = r.field("Center").vector(to_v3(c.center));
                    c.center = Vector3::new(ctr.x, ctr.y, ctr.z);
                    let rad = r.field("Radius").number(c.radius);
                    if rad > 0.0 {
                        c.radius = rad;
                    }
                }
                EntityObject::Arc(a) => {
                    let ctr = r.field("Center").vector(to_v3(a.center));
                    a.center = Vector3::new(ctr.x, ctr.y, ctr.z);
                    let rad = r.field("Radius").number(a.radius);
                    if rad > 0.0 {
                        a.radius = rad;
                    }
                    a.start_angle = r.field("StartAngle").number(a.start_angle);
                    a.end_angle = r.field("EndAngle").number(a.end_angle);
                }
                EntityObject::Ellipse(e) => {
                    let ctr = r.field("Center").vector(to_v3(e.center));
                    e.center = Vector3::new(ctr.x, ctr.y, ctr.z);
                    e.major_axis = r.field("MajorAxis").number(e.major_axis);
                    e.minor_axis = r.field("MinorAxis").number(e.minor_axis);
                    e.rotation = r.field("Rotation").number(e.rotation);
                    e.start_angle = r.field("StartAngle").number(e.start_angle);
                    e.end_angle = r.field("EndAngle").number(e.end_angle);
                }
                EntityObject::Point(p) => {
                    let pos = r.field("Position").vector(to_v3(p.position));
                    p.position = Vector3::new(pos.x, pos.y, pos.z);
                }
                EntityObject::Text(t) => {
                    let txt = r.field("Value").text().to_string();
                    if !txt.is_empty() {
                        t.value = txt;
                    }
                    let pos = r.field("Position").vector(to_v3(t.position));
                    t.position = Vector3::new(pos.x, pos.y, pos.z);
                    t.height = r.field("Height").number(t.height);
                    t.rotation = r.field("Rotation").number(t.rotation);
                }
                EntityObject::MText(m) => {
                    let txt = r.field("Value").text().to_string();
                    if !txt.is_empty() {
                        m.value = txt;
                    }
                    let pos = r.field("Position").vector(to_v3(m.position));
                    m.position = Vector3::new(pos.x, pos.y, pos.z);
                    m.height = r.field("Height").number(m.height);
                    m.rotation = r.field("Rotation").number(m.rotation);
                }
                EntityObject::Insert(ins) => {
                    let pos = r.field("Position").vector(to_v3(ins.position));
                    ins.position = Vector3::new(pos.x, pos.y, pos.z);
                    let sc = r.field("Scale").vector(to_v3(ins.scale));
                    ins.scale = Vector3::new(sc.x, sc.y, sc.z);
                    ins.rotation = r.field("Rotation").number(ins.rotation);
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
