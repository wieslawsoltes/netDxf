use netdxf::header::{HeaderVariable, HeaderVariableValue};
use netdxf::DxfDocument;
use netdxf_shadow::{ObjectId, ShadowSnapshot, ShadowValue, Vec3};
use std::collections::BTreeMap;

/// Reads and writes DXF custom header variables (`HeaderVariable`) between
/// `netdxf::DxfDocument` and shadow snapshots (`CustomHeaderAccessors.cs`).
pub struct CustomHeaderAccessors;

impl CustomHeaderAccessors {
    pub fn capture(doc: &DxfDocument) -> BTreeMap<String, ShadowValue> {
        let mut out = BTreeMap::new();
        for (name, var) in &doc.drawing_variables.custom_variables {
            let val = match &var.value {
                HeaderVariableValue::String(s) => ShadowValue::from_string(s.clone()),
                HeaderVariableValue::Int16(v) => ShadowValue::from_f64(*v as f64),
                HeaderVariableValue::Int32(v) => ShadowValue::from_f64(*v as f64),
                HeaderVariableValue::Float(v) => ShadowValue::from_f64(*v),
                HeaderVariableValue::Bool(b) => ShadowValue::from_bool(*b),
                HeaderVariableValue::Vector3(v) => {
                    ShadowValue::from_vec3(Vec3::new(v.x, v.y, v.z), true)
                }
            };
            out.insert(name.clone(), val);
        }
        out
    }

    pub fn write_back(doc: &mut DxfDocument, values: &BTreeMap<String, ShadowValue>) {
        for (name, val) in values {
            match val {
                ShadowValue::Atom(a) => {
                    if let Ok(b) = a.text.parse::<bool>() {
                        doc.drawing_variables.custom_variables.insert(
                            name.clone(),
                            HeaderVariable::new(name.clone(), 290, HeaderVariableValue::Bool(b)),
                        );
                    } else if let Ok(f) = a.text.parse::<f64>() {
                        doc.drawing_variables.custom_variables.insert(
                            name.clone(),
                            HeaderVariable::new(name.clone(), 40, HeaderVariableValue::Float(f)),
                        );
                    } else {
                        doc.drawing_variables.custom_variables.insert(
                            name.clone(),
                            HeaderVariable::new(
                                name.clone(),
                                1,
                                HeaderVariableValue::String(a.text.clone()),
                            ),
                        );
                    }
                }
                ShadowValue::Structure(s) => {
                    let x = s
                        .fields
                        .get("X")
                        .and_then(|v| match v {
                            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    let y = s
                        .fields
                        .get("Y")
                        .and_then(|v| match v {
                            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    let z = s
                        .fields
                        .get("Z")
                        .and_then(|v| match v {
                            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    doc.drawing_variables.custom_variables.insert(
                        name.clone(),
                        HeaderVariable::new(
                            name.clone(),
                            10,
                            HeaderVariableValue::Vector3(netdxf::Vector3::new(x, y, z)),
                        ),
                    );
                }
                _ => {}
            }
        }
    }
}

/// Captures and converts attribute / attribute-definition text values (`AttributeTextValues.cs`).
pub struct AttributeTextValues;

impl AttributeTextValues {
    pub fn read_text(snapshot: &ShadowSnapshot, id: &ObjectId) -> String {
        let r = snapshot.read(id.clone());
        let val = r.field("Value").text().to_string();
        if !val.is_empty() {
            return val;
        }
        r.field("TextData").field("Text").text().to_string()
    }
}

/// Planned collection diff operation for write-back synchronization (`SourceCollectionPlan.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceCollectionAction {
    Add(ObjectId),
    Remove(ObjectId),
    Reorder(Vec<ObjectId>),
}

/// Plans ordered collection add/remove/reorder mutations between two [`ShadowSnapshot`] states.
pub struct SourceCollectionPlan;

impl SourceCollectionPlan {
    pub fn diff(before: &[ObjectId], after: &[ObjectId]) -> Vec<SourceCollectionAction> {
        let mut actions = Vec::new();
        for id in before {
            if !after.contains(id) {
                actions.push(SourceCollectionAction::Remove(id.clone()));
            }
        }
        for id in after {
            if !before.contains(id) {
                actions.push(SourceCollectionAction::Add(id.clone()));
            }
        }
        if before != after {
            actions.push(SourceCollectionAction::Reorder(after.to_vec()));
        }
        actions
    }
}

/// Converts between `ShadowValue` atoms/structures and native `netdxf` primitives
/// (`SourceValueConversion.cs`).
pub struct SourceValueConversion;

impl SourceValueConversion {
    pub fn to_vector3(val: &ShadowValue) -> Option<netdxf::Vector3> {
        let ShadowValue::Structure(st) = val else {
            return None;
        };
        let get = |k: &str| -> Option<f64> {
            match st.fields.get(k)? {
                ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                _ => None,
            }
        };
        Some(netdxf::Vector3::new(
            get("X")?,
            get("Y")?,
            get("Z").unwrap_or(0.0),
        ))
    }

    pub fn to_vector2(val: &ShadowValue) -> Option<netdxf::Vector2> {
        let v = Self::to_vector3(val)?;
        Some(netdxf::Vector2::new(v.x, v.y))
    }

    pub fn to_f64(val: &ShadowValue) -> Option<f64> {
        match val {
            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
            _ => None,
        }
    }

    pub fn to_bool(val: &ShadowValue) -> Option<bool> {
        match val {
            ShadowValue::Atom(a) => a.text.parse::<bool>().ok(),
            _ => None,
        }
    }
}
