use netdxf::{AciColor, Lineweight, Vector2, Vector3};
use netdxf_shadow::ShadowValue;

/// Converts between `ShadowValue` atoms/structures and native `netdxf` primitives
/// (`SourceValueConversion.cs` & `SourceValueConversion.BoxedValues.cs`).
pub struct SourceValueConversion;

impl SourceValueConversion {
    pub fn to_vector3(val: &ShadowValue) -> Option<Vector3> {
        let ShadowValue::Structure(st) = val else {
            return None;
        };
        let get = |k: &str| -> Option<f64> {
            match st.fields.get(k)? {
                ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                _ => None,
            }
        };
        Some(Vector3::new(get("X")?, get("Y")?, get("Z").unwrap_or(0.0)))
    }

    pub fn to_vector2(val: &ShadowValue) -> Option<Vector2> {
        let v = Self::to_vector3(val)?;
        Some(Vector2::new(v.x, v.y))
    }

    pub fn to_f64(val: &ShadowValue) -> Option<f64> {
        match val {
            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
            _ => None,
        }
    }

    pub fn to_i32(val: &ShadowValue) -> Option<i32> {
        Self::to_f64(val).map(|v| v.round() as i32)
    }

    pub fn to_bool(val: &ShadowValue) -> Option<bool> {
        match val {
            ShadowValue::Atom(a) => match a.text.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => Some(true),
                "false" | "0" | "no" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn to_string(val: &ShadowValue) -> Option<String> {
        match val {
            ShadowValue::Atom(a) => Some(a.text.clone()),
            _ => None,
        }
    }

    pub fn to_color(val: &ShadowValue) -> Option<AciColor> {
        match val {
            ShadowValue::Atom(a) => {
                let s = a.text.trim();
                if let Ok(idx) = s.parse::<i16>() {
                    return Some(AciColor::from_cad_index(idx));
                }
                if let Some(hex) = s.strip_prefix('#') {
                    if hex.len() == 6 {
                        if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                            return Some(AciColor::from_rgb(
                                ((rgb >> 16) & 0xFF) as u8,
                                ((rgb >> 8) & 0xFF) as u8,
                                (rgb & 0xFF) as u8,
                            ));
                        }
                    }
                }
                match s.to_ascii_lowercase().as_str() {
                    "bylayer" => Some(AciColor::BY_LAYER),
                    "byblock" => Some(AciColor::BY_BLOCK),
                    "red" => Some(AciColor::RED),
                    "yellow" => Some(AciColor::YELLOW),
                    "green" => Some(AciColor::GREEN),
                    "cyan" => Some(AciColor::CYAN),
                    "blue" => Some(AciColor::BLUE),
                    "magenta" => Some(AciColor::MAGENTA),
                    "white" | "default" => Some(AciColor::DEFAULT),
                    "darkgray" | "darkgrey" => Some(AciColor::DARK_GRAY),
                    "lightgray" | "lightgrey" => Some(AciColor::LIGHT_GRAY),
                    _ => None,
                }
            }
            ShadowValue::Structure(st) => {
                let use_tc = st
                    .fields
                    .get("UseTrueColor")
                    .and_then(Self::to_bool)
                    .unwrap_or(false);
                if use_tc {
                    let r = st.fields.get("R").and_then(Self::to_i32)?.clamp(0, 255) as u8;
                    let g = st.fields.get("G").and_then(Self::to_i32)?.clamp(0, 255) as u8;
                    let b = st.fields.get("B").and_then(Self::to_i32)?.clamp(0, 255) as u8;
                    Some(AciColor::from_rgb(r, g, b))
                } else {
                    let idx = st.fields.get("Index").and_then(Self::to_i32)? as i16;
                    Some(AciColor::from_cad_index(idx))
                }
            }
            _ => None,
        }
    }

    pub fn to_lineweight(val: &ShadowValue) -> Option<Lineweight> {
        let code = Self::to_i32(val)? as i16;
        Lineweight::from_i16(code)
    }
}
