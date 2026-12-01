use crate::{CadLineSpacing, CadText};
use netdxf_shadow::{Affine3, ObjectId, ShadowSnapshot, Vec3};
use serde::{Deserialize, Serialize};

/// Source descriptor for text projection (`CadTextProjection.cs`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadTextSource {
    pub text: CadText,
    pub normal: Vec3,
    pub rotation: f64,
    pub style_name: String,
    pub style: String,
    pub drawing_direction: i16,
    pub has_background: bool,
}

/// Text projection utility helpers (`CadTextProjection.cs`).
pub struct CadTextProjection;

impl CadTextProjection {
    pub fn build_frame(origin: Vec3, normal: Vec3, rotation_radians: f64) -> Affine3 {
        let n = if normal.length() > 0.0 {
            normal
        } else {
            Vec3::UNIT_Z
        };
        Affine3::move_by(origin) * Affine3::object_coordinates(n) * Affine3::rotate_z(rotation_radians)
    }

    /// Reads a `Text`, `MText`, `Attribute`, or `AttributeDefinition` entity from `snapshot`
    /// into a projected [`CadTextSource`].
    pub fn read(snapshot: &ShadowSnapshot, id: &ObjectId) -> Option<CadTextSource> {
        let r = snapshot.read(id.clone());
        if !r.exists() {
            return None;
        }
        let ty = r.type_name();
        if !matches!(ty, "Text" | "MText" | "Attribute" | "AttributeDefinition") {
            return None;
        }

        let is_mtext = ty == "MText" || r.field("HasMText").boolean(false);
        let content = r.field("Value").text().to_string();
        let origin = r.field("Position").vector(Vec3::ZERO);
        let raw_normal = r.field("Normal").vector(Vec3::UNIT_Z);
        let normal = if raw_normal.length() > 0.0 {
            raw_normal.normalized()
        } else {
            Vec3::UNIT_Z
        };
        let rotation = r.field("Rotation").number(0.0);
        let frame = Self::build_frame(origin, normal, rotation.to_radians());
        let height = r.field("Height").number(1.0).max(1e-6);
        let width = r.field("RectangleWidth").number(0.0).max(0.0);
        let width_factor = r.field("WidthFactor").number(1.0).max(1e-6);
        let oblique_angle = r.field("ObliqueAngle").number(0.0);
        let is_backward = r.field("IsBackward").boolean(false);
        let is_upside_down = r.field("IsUpsideDown").boolean(false);
        let x_sign = if is_backward { -1.0 } else { 1.0 };
        let y_sign = if is_upside_down { -1.0 } else { 1.0 };
        let shear = oblique_angle.clamp(-85.0, 85.0).to_radians().tan();
        let x_axis = frame.x * (width_factor * x_sign);
        let y_axis = (frame.y + frame.x * shear) * y_sign;

        let style_reader = r.field("Style");
        let style_name = if style_reader.exists() {
            style_reader.field("Name").text().to_string()
        } else {
            "Standard".to_string()
        };
        let font = if style_reader.exists() {
            style_reader.field("FontFile").text().to_string()
        } else {
            String::new()
        };
        let font_family = if style_reader.exists() {
            let fam = style_reader.field("FontFamilyName").text().to_string();
            if fam.is_empty() {
                font.clone()
            } else {
                fam
            }
        } else {
            String::new()
        };

        let alignment = if r.field("AttachmentPoint").exists() {
            r.field("AttachmentPoint").text().to_string()
        } else if r.field("Alignment").exists() {
            r.field("Alignment").text().to_string()
        } else {
            "BaselineLeft".to_string()
        };

        let line_spacing_factor = r.field("LineSpacingFactor").number(1.0).max(0.25);
        let line_spacing_exact = r
            .field("LineSpacingStyle")
            .text()
            .eq_ignore_ascii_case("Exact");
        let drawing_direction = r.field("DrawingDirection").number(1.0) as i16;
        let has_background = r.field("BackgroundFill").exists()
            || r.field("BackgroundFillColor").exists()
            || r.field("UseBackgroundColor").boolean(false);

        Some(CadTextSource {
            text: CadText {
                content,
                origin,
                x_axis,
                y_axis,
                height,
                width,
                width_factor,
                oblique_angle,
                font,
                font_family,
                alignment,
                is_mtext,
                multiline: is_mtext,
                line_spacing: CadLineSpacing {
                    factor: line_spacing_factor,
                    exact: line_spacing_exact,
                },
            },
            normal,
            rotation,
            style_name: style_name.clone(),
            style: style_name,
            drawing_direction,
            has_background,
        })
    }

    /// Reads the plain display text for a text/attribute entity, converting `\P` paragraph breaks
    /// and stripping basic MTEXT inline formatting escapes.
    pub fn read_display(snapshot: &ShadowSnapshot, id: &ObjectId) -> Option<String> {
        let src = Self::read(snapshot, id)?;
        if !src.text.is_mtext {
            return Some(src.text.content);
        }
        Some(strip_mtext_formatting(&src.text.content))
    }
}

fn strip_mtext_formatting(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' | '}' => {
                i += 1;
            }
            '\\' if i + 1 < chars.len() => {
                let next = chars[i + 1];
                match next {
                    'P' | 'p' => {
                        out.push('\n');
                        i += 2;
                    }
                    '~' => {
                        out.push(' ');
                        i += 2;
                    }
                    '\\' | '{' | '}' => {
                        out.push(next);
                        i += 2;
                    }
                    'L' | 'l' | 'O' | 'o' | 'K' | 'k' => {
                        i += 2;
                    }
                    'C' | 'c' | 'F' | 'f' | 'H' | 'h' | 'T' | 't' | 'Q' | 'q' | 'W' | 'w'
                    | 'A' | 'a' | 'S' | 's' => {
                        i += 2;
                        while i < chars.len() && chars[i] != ';' {
                            if next == 'S' || next == 's' {
                                out.push(chars[i]);
                            }
                            i += 1;
                        }
                        if i < chars.len() && chars[i] == ';' {
                            i += 1;
                        }
                    }
                    _ => {
                        out.push(next);
                        i += 2;
                    }
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}
