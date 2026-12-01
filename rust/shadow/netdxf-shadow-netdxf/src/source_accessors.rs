use crate::{ShadowCaptureValues, SourceValueConversion};
use netdxf::entities::EntityObject;
use netdxf::DxfDocument;
use netdxf_shadow::ShadowValue;

/// Direct live property read/write accessors over `netdxf::EntityObject` and `netdxf::DxfDocument`
/// (`SourceAccessors.cs`).
pub struct SourceAccessors;

impl SourceAccessors {
    /// Reads a named property from an [`EntityObject`] as a [`ShadowValue`].
    pub fn read_entity_property(entity: &EntityObject, property: &str) -> Option<ShadowValue> {
        let common = entity.common();
        match property {
            "Layer" => return Some(ShadowValue::from_string(common.layer.clone())),
            "Linetype" => return Some(ShadowValue::from_string(common.linetype.clone())),
            "LinetypeScale" => return Some(ShadowValue::from_f64(common.linetype_scale)),
            "IsVisible" => return Some(ShadowValue::from_bool(common.is_visible)),
            "Color" => return Some(ShadowCaptureValues::from_color(common.color)),
            "Lineweight" => return Some(ShadowCaptureValues::from_lineweight(common.lineweight)),
            "Normal" => return Some(ShadowCaptureValues::from_vector3(common.normal)),
            _ => {}
        }
        match entity {
            EntityObject::Line(l) => match property {
                "StartPoint" => Some(ShadowCaptureValues::from_vector3(l.start_point)),
                "EndPoint" => Some(ShadowCaptureValues::from_vector3(l.end_point)),
                "Thickness" => Some(ShadowValue::from_f64(l.thickness)),
                _ => None,
            },
            EntityObject::Circle(c) => match property {
                "Center" => Some(ShadowCaptureValues::from_vector3(c.center)),
                "Radius" => Some(ShadowValue::from_f64(c.radius)),
                "Thickness" => Some(ShadowValue::from_f64(c.thickness)),
                _ => None,
            },
            EntityObject::Arc(a) => match property {
                "Center" => Some(ShadowCaptureValues::from_vector3(a.center)),
                "Radius" => Some(ShadowValue::from_f64(a.radius)),
                "StartAngle" => Some(ShadowValue::from_f64(a.start_angle)),
                "EndAngle" => Some(ShadowValue::from_f64(a.end_angle)),
                _ => None,
            },
            EntityObject::Point(p) => match property {
                "Position" => Some(ShadowCaptureValues::from_vector3(p.position)),
                "Rotation" => Some(ShadowValue::from_f64(p.rotation)),
                _ => None,
            },
            EntityObject::Text(t) => match property {
                "Value" => Some(ShadowValue::from_string(t.value.clone())),
                "Position" => Some(ShadowCaptureValues::from_vector3(t.position)),
                "Height" => Some(ShadowValue::from_f64(t.height)),
                "Rotation" => Some(ShadowValue::from_f64(t.rotation)),
                "Style" => Some(ShadowValue::from_string(t.style.clone())),
                _ => None,
            },
            EntityObject::MText(m) => match property {
                "Value" => Some(ShadowValue::from_string(m.value.clone())),
                "Position" => Some(ShadowCaptureValues::from_vector3(m.position)),
                "Height" => Some(ShadowValue::from_f64(m.height)),
                "RectangleWidth" => Some(ShadowValue::from_f64(m.rectangle_width)),
                "Rotation" => Some(ShadowValue::from_f64(m.rotation)),
                "Style" => Some(ShadowValue::from_string(m.style.clone())),
                _ => None,
            },
            EntityObject::Insert(ins) => match property {
                "Block" => Some(ShadowValue::from_string(ins.block_name.clone())),
                "Position" => Some(ShadowCaptureValues::from_vector3(ins.position)),
                "Scale" => Some(ShadowCaptureValues::from_vector3(ins.scale)),
                "Rotation" => Some(ShadowValue::from_f64(ins.rotation)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Writes a named [`ShadowValue`] property back onto an [`EntityObject`], returning `true` on success.
    pub fn write_entity_property(
        entity: &mut EntityObject,
        property: &str,
        value: &ShadowValue,
    ) -> bool {
        {
            let common = entity.common_mut();
            match property {
                "Layer" => {
                    if let Some(s) = SourceValueConversion::to_string(value) {
                        common.layer = s;
                        return true;
                    }
                    return false;
                }
                "Linetype" => {
                    if let Some(s) = SourceValueConversion::to_string(value) {
                        common.linetype = s;
                        return true;
                    }
                    return false;
                }
                "LinetypeScale" => {
                    if let Some(v) = SourceValueConversion::to_f64(value) {
                        common.linetype_scale = v;
                        return true;
                    }
                    return false;
                }
                "IsVisible" => {
                    if let Some(b) = SourceValueConversion::to_bool(value) {
                        common.is_visible = b;
                        return true;
                    }
                    return false;
                }
                "Color" => {
                    if let Some(c) = SourceValueConversion::to_color(value) {
                        common.color = c;
                        return true;
                    }
                    return false;
                }
                "Lineweight" => {
                    if let Some(lw) = SourceValueConversion::to_lineweight(value) {
                        common.lineweight = lw;
                        return true;
                    }
                    return false;
                }
                "Normal" => {
                    if let Some(n) = SourceValueConversion::to_vector3(value) {
                        common.normal = n;
                        return true;
                    }
                    return false;
                }
                _ => {}
            }
        }
        match entity {
            EntityObject::Line(l) => match property {
                "StartPoint" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        l.start_point = v;
                        true
                    })
                    .unwrap_or(false),
                "EndPoint" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        l.end_point = v;
                        true
                    })
                    .unwrap_or(false),
                "Thickness" => SourceValueConversion::to_f64(value)
                    .map(|v| {
                        l.thickness = v;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            EntityObject::Circle(c) => match property {
                "Center" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        c.center = v;
                        true
                    })
                    .unwrap_or(false),
                "Radius" => SourceValueConversion::to_f64(value)
                    .filter(|&r| r > 0.0)
                    .map(|r| {
                        c.radius = r;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            EntityObject::Arc(a) => match property {
                "Center" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        a.center = v;
                        true
                    })
                    .unwrap_or(false),
                "Radius" => SourceValueConversion::to_f64(value)
                    .filter(|&r| r > 0.0)
                    .map(|r| {
                        a.radius = r;
                        true
                    })
                    .unwrap_or(false),
                "StartAngle" => SourceValueConversion::to_f64(value)
                    .map(|v| {
                        a.start_angle = v;
                        true
                    })
                    .unwrap_or(false),
                "EndAngle" => SourceValueConversion::to_f64(value)
                    .map(|v| {
                        a.end_angle = v;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            EntityObject::Text(t) => match property {
                "Value" => SourceValueConversion::to_string(value)
                    .map(|s| {
                        t.value = s;
                        true
                    })
                    .unwrap_or(false),
                "Position" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        t.position = v;
                        true
                    })
                    .unwrap_or(false),
                "Height" => SourceValueConversion::to_f64(value)
                    .filter(|&h| h > 0.0)
                    .map(|h| {
                        t.height = h;
                        true
                    })
                    .unwrap_or(false),
                "Rotation" => SourceValueConversion::to_f64(value)
                    .map(|r| {
                        t.rotation = r;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            EntityObject::MText(m) => match property {
                "Value" => SourceValueConversion::to_string(value)
                    .map(|s| {
                        m.value = s;
                        true
                    })
                    .unwrap_or(false),
                "Position" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        m.position = v;
                        true
                    })
                    .unwrap_or(false),
                "Height" => SourceValueConversion::to_f64(value)
                    .filter(|&h| h > 0.0)
                    .map(|h| {
                        m.height = h;
                        true
                    })
                    .unwrap_or(false),
                "RectangleWidth" => SourceValueConversion::to_f64(value)
                    .filter(|&w| w >= 0.0)
                    .map(|w| {
                        m.rectangle_width = w;
                        true
                    })
                    .unwrap_or(false),
                "Rotation" => SourceValueConversion::to_f64(value)
                    .map(|r| {
                        m.rotation = r;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            EntityObject::Insert(ins) => match property {
                "Position" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        ins.position = v;
                        true
                    })
                    .unwrap_or(false),
                "Scale" => SourceValueConversion::to_vector3(value)
                    .map(|v| {
                        ins.scale = v;
                        true
                    })
                    .unwrap_or(false),
                "Rotation" => SourceValueConversion::to_f64(value)
                    .map(|r| {
                        ins.rotation = r;
                        true
                    })
                    .unwrap_or(false),
                _ => false,
            },
            _ => false,
        }
    }

    /// Writes a layer property directly on `doc.layers`.
    pub fn write_layer_property(
        doc: &mut DxfDocument,
        layer_name: &str,
        property: &str,
        value: &ShadowValue,
    ) -> bool {
        let Some(layer) = doc.layers.get_mut(layer_name) else {
            return false;
        };
        match property {
            "IsVisible" => SourceValueConversion::to_bool(value)
                .map(|b| {
                    layer.is_visible = b;
                    true
                })
                .unwrap_or(false),
            "IsFrozen" => SourceValueConversion::to_bool(value)
                .map(|b| {
                    layer.is_frozen = b;
                    true
                })
                .unwrap_or(false),
            "IsLocked" => SourceValueConversion::to_bool(value)
                .map(|b| {
                    layer.is_locked = b;
                    true
                })
                .unwrap_or(false),
            "Plot" => SourceValueConversion::to_bool(value)
                .map(|b| {
                    layer.plot = b;
                    true
                })
                .unwrap_or(false),
            "Color" => SourceValueConversion::to_color(value)
                .map(|c| {
                    layer.color = c;
                    true
                })
                .unwrap_or(false),
            "Linetype" => SourceValueConversion::to_string(value)
                .map(|s| {
                    layer.linetype = s;
                    true
                })
                .unwrap_or(false),
            _ => false,
        }
    }
}
