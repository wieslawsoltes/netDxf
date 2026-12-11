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
                let angle = dir.y.atan2(dir.x);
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
