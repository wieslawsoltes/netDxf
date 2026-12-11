#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CadLinetypeDecorationKind {
    #[default]
    Text,
    Shape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CadLinetypeRotation {
    #[default]
    Relative,
    Upright,
    Absolute,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadLinetypeDecoration {
    pub kind: CadLinetypeDecorationKind,
    pub content: String,
    pub resource: String,
    pub big_font: String,
    pub font_family: String,
    pub shape_number: i16,
    pub rotation: CadLinetypeRotation,
    pub angle: f64,
    pub scale: f64,
    pub offset: Vec3,
    pub style_height: f64,
    pub width_factor: f64,
    pub oblique_angle: f64,
    pub is_backward: bool,
    pub is_upside_down: bool,
    pub is_vertical: bool,
}

impl CadLinetypeDecoration {
    #[inline]
    pub fn rotation_type(&self) -> CadLinetypeRotation {
        self.rotation
    }

    pub fn create_text(
        content: impl Into<String>,
        resource: impl Into<String>,
        scale: f64,
        offset: Vec3,
    ) -> Self {
        Self {
            kind: CadLinetypeDecorationKind::Text,
            content: content.into(),
            resource: resource.into(),
            big_font: String::new(),
            font_family: String::new(),
            shape_number: 0,
            rotation: CadLinetypeRotation::Upright,
            angle: 0.0,
            scale,
            offset,
            style_height: 0.0,
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadLinetypeElement {
    pub length: f64,
    pub decoration: Option<CadLinetypeDecoration>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLinetype {
    pub elements: Vec<CadLinetypeElement>,
    pub scale: f64,
    pub normal: Vec3,
}

impl CadLinetype {
    pub fn equivalent(&self, other: &Self) -> bool {
        self == other
    }

    pub fn multiply_scale(&self, factor: f64) -> Self {
        Self {
            elements: self.elements.clone(),
            scale: self.scale * factor,
            normal: self.normal,
        }
    }

    pub fn read(snapshot: &ShadowSnapshot, name: &str) -> Self {
        let Some(lt_obj) = snapshot.objects.values().find(|o| {
            o.short_type() == "Linetype"
                && snapshot
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(name)
        }) else {
            return Self::default();
        };
        let r = snapshot.read(lt_obj.id.clone());
        let segments = r.field("Segments").items();
        let mut elements = Vec::with_capacity(segments.len());
        for seg in segments {
            let length = if seg.field("Length").exists() {
                seg.field("Length").number(0.0)
            } else {
                seg.number(0.0)
            };
            let decoration = match seg.type_name() {
                "LinetypeTextSegment" => {
                    let style = seg.field("Style");
                    let rot_text = seg.field("RotationType").text().to_string();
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
                    let style = seg.field("Style");
                    let rot_text = seg.field("RotationType").text().to_string();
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
        Self {
            elements,
            scale: 1.0,
            normal: Vec3::UNIT_Z,
        }
    }
}
