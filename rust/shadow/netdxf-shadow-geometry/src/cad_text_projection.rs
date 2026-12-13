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
    #[serde(default)]
    pub background_use_canvas: bool,
    #[serde(default)]
    pub background_argb: Option<u32>,
    #[serde(default)]
    pub background_border_factor: f64,
    #[serde(default)]
    pub has_text_frame: bool,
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

        // Embedded multiline attribute text: support both structured `MText` (from Rust capture)
        // and DXF-packet `TextData.Content` (matching `.NET` `CadTextProjection.Embedded`).
        if matches!(ty, "Attribute" | "AttributeDefinition") {
            if let Some(embedded) = Self::read_embedded_attribute_mtext(&r) {
                return Some(embedded);
            }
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
        let style_reader = r.field("Style");
        let style_name = if style_reader.exists() {
            style_reader.field("Name").text().to_string()
        } else {
            "Standard".to_string()
        };
        let style_width_factor = if style_reader.exists() {
            let wf = style_reader.field("WidthFactor").number(1.0);
            if wf > 1e-6 { wf } else { 1.0 }
        } else {
            1.0
        };
        let style_oblique = if style_reader.exists() {
            style_reader.field("ObliqueAngle").number(0.0)
        } else {
            0.0
        };
        let style_backward = style_reader.exists() && style_reader.field("IsBackward").boolean(false);
        let style_upside_down = style_reader.exists() && style_reader.field("IsUpsideDown").boolean(false);
        let style_height = if style_reader.exists() {
            style_reader.field("Height").number(0.0)
        } else {
            0.0
        };

        let raw_height = r.field("Height").number(0.0);
        let mut height = if raw_height > 1e-6 {
            raw_height
        } else if style_height > 1e-6 {
            style_height
        } else {
            1.0
        };
        let width = r.field("RectangleWidth").number(0.0).max(0.0);
        // Inherit WidthFactor / ObliqueAngle / IsBackward / IsUpsideDown from TextStyle when
        // omitted or left at neutral defaults on the entity.
        let mut width_factor = if r.field("WidthFactor").exists() {
            let ew = r.field("WidthFactor").number(style_width_factor);
            if (ew - 1.0).abs() <= 1e-9 && (style_width_factor - 1.0).abs() > 1e-9 {
                style_width_factor
            } else {
                ew
            }
        } else {
            style_width_factor
        }
        .max(1e-6);
        let oblique_angle = if r.field("ObliqueAngle").exists() {
            let eo = r.field("ObliqueAngle").number(style_oblique);
            if eo.abs() <= 1e-9 && style_oblique.abs() > 1e-9 {
                style_oblique
            } else {
                eo
            }
        } else {
            style_oblique
        };
        let is_backward = r.field("IsBackward").boolean(false) || style_backward;
        let is_upside_down = r.field("IsUpsideDown").boolean(false) || style_upside_down;
        let x_sign = if is_backward { -1.0 } else { 1.0 };
        let y_sign = if is_upside_down { -1.0 } else { 1.0 };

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

        // Support TextAlignment::Aligned and TextAlignment::Fit stretching between Position and AlignmentPoint
        let mut eff_frame = frame;
        if !is_mtext && (alignment.eq_ignore_ascii_case("Aligned") || alignment.eq_ignore_ascii_case("Fit")) {
            let align_pt = r.field("AlignmentPoint").vector(origin);
            let span_vec = align_pt - origin;
            let span_len = span_vec.length();
            let char_count = content.chars().count().max(1) as f64;
            let natural_w = (char_count * height * 0.6 * width_factor).max(1e-6);
            if span_len > 1e-6 {
                let dir = span_vec / span_len;
                let basis = Affine3::object_coordinates(normal);
                let angle = Vec3::dot(dir, basis.y).atan2(Vec3::dot(dir, basis.x));
                eff_frame = Self::build_frame(origin, normal, angle);
                if alignment.eq_ignore_ascii_case("Aligned") {
                    let ratio = span_len / natural_w;
                    height *= ratio.clamp(0.1, 10.0);
                } else {
                    width_factor = (width_factor * (span_len / natural_w)).clamp(0.05, 20.0);
                }
            }
        }

        // Keep x_axis / y_axis unscaled by width_factor/oblique (RichTextStyle applies them once
        // without double-scaling!).
        let x_axis = eff_frame.x * x_sign;
        let y_axis = eff_frame.y * y_sign;

        let line_spacing_factor = r.field("LineSpacingFactor").number(1.0).max(0.25);
        let line_spacing_exact = r
            .field("LineSpacingStyle")
            .text()
            .eq_ignore_ascii_case("Exact");
        let drawing_direction = r.field("DrawingDirection").number(1.0) as i16;
        let bg_fill_flag = r.field("BackgroundFill").number(0.0) as i32;
        let bg_use_canvas = r.field("UseBackgroundColor").boolean(false)
            || (bg_fill_flag & 2) != 0
            || r.field("BackgroundFill").field("UseBackgroundColor").boolean(false);
        let bg_argb = if r.field("BackgroundFillColor").exists() {
            let c = r.field("BackgroundFillColor").number(0.0) as u32;
            if c != 0 { Some(c) } else { None }
        } else if r.field("BackgroundFill").field("ColorArgb").exists() {
            let c = r.field("BackgroundFill").field("ColorArgb").number(0.0) as u32;
            if c != 0 { Some(c) } else { None }
        } else {
            None
        };
        let has_text_frame =
            (bg_fill_flag & 16) != 0 || r.field("TextFrame").boolean(false);
        let has_background = bg_use_canvas
            || bg_argb.is_some()
            || (bg_fill_flag & 3) != 0
            || r.field("BackgroundFill").boolean(false);
        let bg_border_factor = r
            .field("BackgroundBorderOffsetFactor")
            .number(
                r.field("BackgroundFill")
                    .field("BorderOffsetFactor")
                    .number(1.5),
            )
            .clamp(1.0, 5.0);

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
                has_background_mask: has_background,
                has_text_frame,
                background_border_factor: bg_border_factor,
            },
            normal,
            rotation,
            style_name: style_name.clone(),
            style: style_name,
            drawing_direction,
            has_background,
            background_use_canvas: bg_use_canvas,
            background_argb: bg_argb,
            background_border_factor: bg_border_factor,
            has_text_frame,
        })
    }

    fn read_embedded_attribute_mtext(r: &netdxf_shadow::ShadowReader<'_>) -> Option<CadTextSource> {
        const ATTACHMENTS: [&str; 9] = [
            "TopLeft",
            "TopCenter",
            "TopRight",
            "MiddleLeft",
            "MiddleCenter",
            "MiddleRight",
            "BottomLeft",
            "BottomCenter",
            "BottomRight",
        ];

        // 1. Check `TextData.Content` packet (matching `.NET` `AttributeTextData`/`AttributeMText`)
        let td_content = r.field("TextData").field("Content");
        if td_content.exists() {
            let mut fields: std::collections::HashMap<i32, f64> = std::collections::HashMap::new();
            let mut order: Vec<i32> = Vec::new();
            for tag in td_content.field("Fields").items() {
                let code = tag.field("Code").number(f64::NAN);
                if code.is_finite() {
                    let ci = code as i32;
                    let val = tag.field("Value").number(f64::NAN);
                    if val.is_finite() {
                        fields.insert(ci, val);
                        order.push(ci);
                    }
                }
            }
            let num = |code: i32, fallback: f64| -> f64 {
                fields.get(&code).copied().unwrap_or(fallback)
            };
            let vec3_code = |code: i32, fallback: Vec3| -> Vec3 {
                if fields.contains_key(&code)
                    || fields.contains_key(&(code + 10))
                    || fields.contains_key(&(code + 20))
                {
                    Vec3::new(num(code, 0.0), num(code + 10, 0.0), num(code + 20, 0.0))
                } else {
                    fallback
                }
            };
            let raw_normal = vec3_code(210, Vec3::UNIT_Z);
            let normal = if raw_normal.length() > 1e-12 {
                raw_normal.normalized()
            } else {
                Vec3::UNIT_Z
            };
            let basis = Affine3::object_coordinates(normal);
            let text_dir = vec3_code(11, Vec3::UNIT_X);
            let mut rotation = num(50, 0.0);
            if fields.contains_key(&11) && text_dir.length() > 1e-12 {
                let p11 = order.iter().position(|&c| c == 11);
                let p50 = order.iter().position(|&c| c == 50);
                if p50.is_none() || p11 > p50 {
                    rotation = Vec3::dot(text_dir, basis.y)
                        .atan2(Vec3::dot(text_dir, basis.x))
                        .to_degrees();
                }
            }
            let axes = basis * Affine3::rotate_z(rotation.to_radians());
            let origin = vec3_code(10, Vec3::ZERO);
            let height = num(40, 2.5).max(1e-6);
            let width = num(41, 0.0).max(0.0);
            let attach_idx = (num(71, 1.0).round() as usize).clamp(1, 9) - 1;
            let factor = num(44, 1.0).clamp(0.25, 4.0);
            let exact = num(73, 1.0).round() as i32 == 2;
            let flow = num(72, 5.0).round() as i16;
            let style_reader = td_content.field("Style");
            let style_name = if style_reader.exists() {
                style_reader.field("Name").text().to_string()
            } else {
                "Standard".to_string()
            };
            let font = style_reader.field("FontFile").text().to_string();
            let fam = style_reader.field("FontFamilyName").text().to_string();
            let font_family = if fam.is_empty() { font.clone() } else { fam };
            let bg_flags = num(90, 0.0) as i32;
            let has_background = fields.contains_key(&90) && (bg_flags & 3) != 0;
            let bg_use_canvas = (bg_flags & 2) != 0;
            let has_text_frame = (bg_flags & 16) != 0;
            let bg_border_factor = num(45, 1.5).clamp(1.0, 5.0);
            let bg_argb = fields
                .get(&421)
                .map(|&tc| 0xFF00_0000 | ((tc as u32) & 0x00FF_FFFF));
            return Some(CadTextSource {
                text: CadText {
                    content: td_content.field("Value").text().to_string(),
                    origin,
                    x_axis: axes.x,
                    y_axis: axes.y,
                    height,
                    width,
                    width_factor: 1.0,
                    oblique_angle: 0.0,
                    font,
                    font_family,
                    alignment: ATTACHMENTS[attach_idx].to_string(),
                    is_mtext: true,
                    multiline: true,
                    line_spacing: CadLineSpacing { factor, exact },
                    has_background_mask: has_background,
                    has_text_frame,
                    background_border_factor: bg_border_factor,
                },
                normal,
                rotation,
                style_name: style_name.clone(),
                style: style_name,
                drawing_direction: flow,
                has_background,
                background_use_canvas: bg_use_canvas,
                background_argb: bg_argb,
                background_border_factor: bg_border_factor,
                has_text_frame,
            });
        }

        // 2. Check structured `MText` field (captured from `Attribute.mtext` in `shadow_session.rs`)
        let mt = r.field("MText");
        if !mt.exists() {
            return None;
        }
        let content = mt.field("Value").text().to_string();
        if content.is_empty() {
            return None;
        }
        let origin = mt.field("Position").vector(r.field("Position").vector(Vec3::ZERO));
        let raw_normal = mt.field("Normal").vector(r.field("Normal").vector(Vec3::UNIT_Z));
        let normal = if raw_normal.length() > 1e-12 {
            raw_normal.normalized()
        } else {
            Vec3::UNIT_Z
        };
        let rotation = mt.field("Rotation").number(0.0);
        let frame = Self::build_frame(origin, normal, rotation.to_radians());
        let style_reader = if mt.field("Style").exists() {
            mt.field("Style")
        } else {
            r.field("Style")
        };
        let style_name = if style_reader.exists() {
            style_reader.field("Name").text().to_string()
        } else {
            "Standard".to_string()
        };
        let font = style_reader.field("FontFile").text().to_string();
        let fam = style_reader.field("FontFamilyName").text().to_string();
        let font_family = if fam.is_empty() { font.clone() } else { fam };
        let height = mt.field("Height").number(r.field("Height").number(2.5)).max(1e-6);
        let width = mt.field("RectangleWidth").number(0.0).max(0.0);
        let alignment = {
            let ap = mt.field("AttachmentPoint").text().to_string();
            if ap.is_empty() { "TopLeft".to_string() } else { ap }
        };
        let factor = mt.field("LineSpacingFactor").number(1.0).clamp(0.25, 4.0);
        let exact = mt
            .field("LineSpacingStyle")
            .text()
            .eq_ignore_ascii_case("Exact");
        let flow = mt.field("DrawingDirection").number(5.0) as i16;
        Some(CadTextSource {
            text: CadText {
                content,
                origin,
                x_axis: frame.x,
                y_axis: frame.y,
                height,
                width,
                width_factor: 1.0,
                oblique_angle: 0.0,
                font,
                font_family,
                alignment,
                is_mtext: true,
                multiline: true,
                line_spacing: CadLineSpacing { factor, exact },
                has_background_mask: false,
                has_text_frame: false,
                background_border_factor: 0.0,
            },
            normal,
            rotation,
            style_name: style_name.clone(),
            style: style_name,
            drawing_direction: flow,
            has_background: false,
            background_use_canvas: false,
            background_argb: None,
            background_border_factor: 1.5,
            has_text_frame: false,
        })
    }

    /// Reads a projected [`CadTextSource`] for display presentation, substituting `Tag` for
    /// `AttributeDefinition` entities when non-empty (matching `CadTextProjection.ReadDisplay`).
    pub fn read_display_source(snapshot: &ShadowSnapshot, id: &ObjectId) -> Option<CadTextSource> {
        let mut src = Self::read(snapshot, id)?;
        let r = snapshot.read(id.clone());
        if r.type_name() == "AttributeDefinition" {
            let tag_field = r.field("Tag");
            let tag = tag_field.text();
            if !tag.is_empty() {
                src.text.content = tag.to_string();
            }
        }
        Some(src)
    }

    /// Reads the plain display text for a text/attribute entity, converting `\P` paragraph breaks
    /// and stripping basic MTEXT inline formatting escapes.
    pub fn read_display(snapshot: &ShadowSnapshot, id: &ObjectId) -> Option<String> {
        let src = Self::read_display_source(snapshot, id)?;
        if !src.text.is_mtext {
            return Some(src.text.content);
        }
        Some(strip_mtext_formatting(&src.text.content))
    }
}

pub fn strip_mtext_formatting(input: &str) -> String {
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
                    'P' => {
                        out.push('\n');
                        i += 2;
                    }
                    'p' => {
                        i += 2;
                        while i < chars.len() && chars[i] != ';' {
                            i += 1;
                        }
                        if i < chars.len() && chars[i] == ';' {
                            i += 1;
                        }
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
