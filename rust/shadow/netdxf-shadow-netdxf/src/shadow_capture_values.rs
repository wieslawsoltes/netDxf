use netdxf::{AciColor, Lineweight, Transparency, Vector2, Vector3};
use netdxf_shadow::{ShadowValue, Structure, Vec3};
use std::collections::BTreeMap;

/// Converts native `netdxf` domain values into immutable [`ShadowValue`] representations
/// (`ShadowCaptureValues.cs`).
pub struct ShadowCaptureValues;

impl ShadowCaptureValues {
    pub fn from_vector3(v: Vector3) -> ShadowValue {
        ShadowValue::from_vec3(Vec3::new(v.x, v.y, v.z), false)
    }

    pub fn from_vector2(v: Vector2) -> ShadowValue {
        ShadowValue::from_vec3(Vec3::new(v.x, v.y, 0.0), true)
    }

    pub fn from_color(c: AciColor) -> ShadowValue {
        let mut fields = BTreeMap::new();
        fields.insert("Index".to_string(), ShadowValue::from_f64(f64::from(c.index)));
        fields.insert("UseTrueColor".to_string(), ShadowValue::from_bool(c.use_true_color));
        fields.insert("R".to_string(), ShadowValue::from_f64(f64::from(c.r)));
        fields.insert("G".to_string(), ShadowValue::from_f64(f64::from(c.g)));
        fields.insert("B".to_string(), ShadowValue::from_f64(f64::from(c.b)));
        ShadowValue::Structure(Structure {
            type_name: "netDxf.AciColor".to_string(),
            fields,
        })
    }

    pub fn from_lineweight(lw: Lineweight) -> ShadowValue {
        ShadowValue::from_f64(f64::from(lw as i16))
    }

    pub fn from_transparency(t: Transparency) -> ShadowValue {
        ShadowValue::from_f64(f64::from(t.value()))
    }
}
