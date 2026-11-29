use netdxf_shadow::{ShadowObjectKind, ShadowValue};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DxfTypeMemberDescriptor {
    pub name: &'static str,
    pub value_type: &'static str,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DxfTypeDescriptor {
    pub full_name: &'static str,
    pub short_name: &'static str,
    pub namespace: &'static str,
    pub kind_name: &'static str,
    pub source_constructible: bool,
    pub members: &'static [DxfTypeMemberDescriptor],
}

/// Static public linked DXF data-model metadata catalog (`DxfTypeCatalog.cs`).
pub struct DxfTypeCatalog;

const LINE_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "StartPoint", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "EndPoint", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Normal", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Thickness", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Layer", value_type: "netDxf.Tables.Layer", writable: true },
];

const CIRCLE_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Center", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Radius", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Normal", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Thickness", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Layer", value_type: "netDxf.Tables.Layer", writable: true },
];

const ARC_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Center", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Radius", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "StartAngle", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "EndAngle", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Normal", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Layer", value_type: "netDxf.Tables.Layer", writable: true },
];

const ELLIPSE_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Center", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "MajorAxis", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "MinorAxis", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Rotation", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "StartAngle", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "EndAngle", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Normal", value_type: "netDxf.Vector3", writable: true },
];

const POLYLINE2D_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Vertexes", value_type: "netDxf.Entities.Polyline2DVertex[]", writable: true },
    DxfTypeMemberDescriptor { name: "IsClosed", value_type: "System.Boolean", writable: true },
    DxfTypeMemberDescriptor { name: "Elevation", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Normal", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Layer", value_type: "netDxf.Tables.Layer", writable: true },
];

const TEXT_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Position", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Value", value_type: "System.String", writable: true },
    DxfTypeMemberDescriptor { name: "Height", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Rotation", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "WidthFactor", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "ObliqueAngle", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Style", value_type: "netDxf.Tables.TextStyle", writable: true },
];

const INSERT_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Block", value_type: "netDxf.Blocks.Block", writable: true },
    DxfTypeMemberDescriptor { name: "Position", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Scale", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Rotation", value_type: "System.Double", writable: true },
    DxfTypeMemberDescriptor { name: "Attributes", value_type: "netDxf.Entities.Attribute[]", writable: true },
];

const LAYER_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Name", value_type: "System.String", writable: false },
    DxfTypeMemberDescriptor { name: "Description", value_type: "System.String", writable: true },
    DxfTypeMemberDescriptor { name: "IsVisible", value_type: "System.Boolean", writable: true },
    DxfTypeMemberDescriptor { name: "IsFrozen", value_type: "System.Boolean", writable: true },
    DxfTypeMemberDescriptor { name: "IsLocked", value_type: "System.Boolean", writable: true },
    DxfTypeMemberDescriptor { name: "Color", value_type: "netDxf.AciColor", writable: true },
    DxfTypeMemberDescriptor { name: "Linetype", value_type: "netDxf.Tables.Linetype", writable: true },
];

const BLOCK_MEMBERS: &[DxfTypeMemberDescriptor] = &[
    DxfTypeMemberDescriptor { name: "Name", value_type: "System.String", writable: false },
    DxfTypeMemberDescriptor { name: "Origin", value_type: "netDxf.Vector3", writable: true },
    DxfTypeMemberDescriptor { name: "Entities", value_type: "netDxf.Entities.EntityObject[]", writable: true },
    DxfTypeMemberDescriptor { name: "AttributeDefinitions", value_type: "netDxf.Entities.AttributeDefinition[]", writable: true },
];

const CATALOG: &[DxfTypeDescriptor] = &[
    DxfTypeDescriptor { full_name: "netDxf.Entities.Line", short_name: "Line", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Circle", short_name: "Circle", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: CIRCLE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Arc", short_name: "Arc", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: ARC_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Ellipse", short_name: "Ellipse", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: ELLIPSE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Polyline2D", short_name: "Polyline2D", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: POLYLINE2D_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Polyline3D", short_name: "Polyline3D", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: POLYLINE2D_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Text", short_name: "Text", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: TEXT_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.MText", short_name: "MText", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: TEXT_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Insert", short_name: "Insert", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: INSERT_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Point", short_name: "Point", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: TEXT_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Spline", short_name: "Spline", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: POLYLINE2D_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Hatch", short_name: "Hatch", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: POLYLINE2D_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.LinearDimension", short_name: "LinearDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.AlignedDimension", short_name: "AlignedDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.RadialDimension", short_name: "RadialDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: CIRCLE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.DiametricDimension", short_name: "DiametricDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: CIRCLE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Angular2LineDimension", short_name: "Angular2LineDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.Angular3PointDimension", short_name: "Angular3PointDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.OrdinateDimension", short_name: "OrdinateDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: LINE_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Entities.ArcLengthDimension", short_name: "ArcLengthDimension", namespace: "netDxf.Entities", kind_name: "Entity", source_constructible: true, members: ARC_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Blocks.Block", short_name: "Block", namespace: "netDxf.Blocks", kind_name: "Block", source_constructible: true, members: BLOCK_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Tables.Layer", short_name: "Layer", namespace: "netDxf.Tables", kind_name: "Table", source_constructible: true, members: LAYER_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Tables.Linetype", short_name: "Linetype", namespace: "netDxf.Tables", kind_name: "Table", source_constructible: true, members: LAYER_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Tables.TextStyle", short_name: "TextStyle", namespace: "netDxf.Tables", kind_name: "Table", source_constructible: true, members: LAYER_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Tables.DimensionStyle", short_name: "DimensionStyle", namespace: "netDxf.Tables", kind_name: "Table", source_constructible: true, members: LAYER_MEMBERS },
    DxfTypeDescriptor { full_name: "netDxf.Objects.Layout", short_name: "Layout", namespace: "netDxf.Objects", kind_name: "Layout", source_constructible: true, members: LAYER_MEMBERS },
];

impl DxfTypeCatalog {
    pub fn types() -> &'static [DxfTypeDescriptor] {
        CATALOG
    }

    pub fn resolve(name: &str) -> Result<&'static DxfTypeDescriptor, String> {
        if let Some(d) = CATALOG.iter().find(|t| t.full_name == name) {
            return Ok(d);
        }
        let matches: Vec<&'static DxfTypeDescriptor> = CATALOG
            .iter()
            .filter(|t| t.short_name.eq_ignore_ascii_case(name))
            .collect();
        if matches.len() == 1 {
            Ok(matches[0])
        } else {
            Err(format!("Unknown or ambiguous public netDxf type '{name}'."))
        }
    }

    pub fn kind(desc: &DxfTypeDescriptor) -> ShadowObjectKind {
        match desc.kind_name {
            "Entity" => ShadowObjectKind::ENTITY,
            "Block" => ShadowObjectKind::BLOCK,
            "Layout" => ShadowObjectKind::LAYOUT,
            _ => ShadowObjectKind::OBJECT,
        }
    }

    pub fn describe(desc: &DxfTypeDescriptor, offset: usize, limit: usize) -> Value {
        let total = desc.members.len();
        let props: Vec<Value> = desc
            .members
            .iter()
            .skip(offset)
            .take(limit)
            .map(|m| {
                json!({
                    "name": m.name,
                    "path": format!("/{}", m.name),
                    "type": m.value_type,
                    "writable": m.writable,
                })
            })
            .collect();
        let next_offset = if offset + limit < total {
            Some(offset + limit)
        } else {
            None
        };
        json!({
            "name": desc.full_name,
            "shortName": desc.short_name,
            "namespace": desc.namespace,
            "sourceConstructible": desc.source_constructible,
            "offset": offset,
            "totalProperties": total,
            "nextOffset": next_offset,
            "properties": props,
        })
    }

    pub fn read_properties(
        desc: &DxfTypeDescriptor,
        input: &Value,
    ) -> Result<BTreeMap<String, ShadowValue>, String> {
        let map = input
            .as_object()
            .ok_or_else(|| "properties must be a JSON object.".to_string())?;
        let mut out = BTreeMap::new();
        for (k, v) in map {
            if k == "$type" {
                continue;
            }
            let Some(member) = desc.members.iter().find(|m| m.name.eq_ignore_ascii_case(k)) else {
                return Err(format!("Unknown property {}.{k}.", desc.full_name));
            };
            out.insert(member.name.to_string(), json_to_shadow_value(v));
        }
        Ok(out)
    }
}

fn json_to_shadow_value(v: &Value) -> ShadowValue {
    match v {
        Value::Null => ShadowValue::null(),
        Value::Bool(b) => ShadowValue::from_bool(*b),
        Value::Number(n) => ShadowValue::from_f64(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => ShadowValue::from_string(s.clone()),
        Value::Array(arr) => ShadowValue::sequence(arr.iter().map(json_to_shadow_value).collect()),
        Value::Object(obj) => {
            if let Some(x) = obj.get("x").or_else(|| obj.get("X")).and_then(Value::as_f64) {
                let y = obj
                    .get("y")
                    .or_else(|| obj.get("Y"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let z_opt = obj.get("z").or_else(|| obj.get("Z")).and_then(Value::as_f64);
                return ShadowValue::from_vec3(
                    netdxf_shadow::Vec3::new(x, y, z_opt.unwrap_or(0.0)),
                    z_opt.is_some(),
                );
            }
            let fields: BTreeMap<String, ShadowValue> = obj
                .iter()
                .map(|(k, val)| (k.clone(), json_to_shadow_value(val)))
                .collect();
            ShadowValue::Structure(netdxf_shadow::Structure {
                type_name: "Object".to_string(),
                fields,
            })
        }
    }
}
