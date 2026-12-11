use netdxf::header::{HeaderVariable, HeaderVariableValue};
use netdxf::DxfDocument;
use netdxf_shadow::{ShadowValue, Vec3};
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
                HeaderVariableValue::Int64(v) => ShadowValue::from_f64(*v as f64),
                HeaderVariableValue::Float(v) => ShadowValue::from_f64(*v),
                HeaderVariableValue::Bool(b) => ShadowValue::from_bool(*b),
                HeaderVariableValue::Vector3(v) => {
                    ShadowValue::from_vec3(Vec3::new(v.x, v.y, v.z), false)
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
                ShadowValue::Structure(_) => {
                    if let Some(v) = crate::SourceValueConversion::to_vector3(val) {
                        doc.drawing_variables.custom_variables.insert(
                            name.clone(),
                            HeaderVariable::new(
                                name.clone(),
                                10,
                                HeaderVariableValue::Vector3(v),
                            ),
                        );
                    }
                }
                _ => {}
            }
        }
    }
}
