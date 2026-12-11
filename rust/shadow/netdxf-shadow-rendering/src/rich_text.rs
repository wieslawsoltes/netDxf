#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadFillRule, CadGradient, CadScene, CurveSampler, SamplingOptions};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::BTreeMap;

pub const DECORATION_UNDERLINE: u8 = 1 << 0;
pub const DECORATION_OVERLINE: u8 = 1 << 1;
pub const DECORATION_STRIKETHROUGH: u8 = 1 << 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TextDecoration {
    #[default]
    None,
    Underline,
    Overline,
    StrikeThrough,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RichTextStyle {
    pub font: String,
    pub font_family: String,
    pub height: f64,
    pub width_factor: f64,
    pub oblique_degrees: f64,
    pub tracking: f64,
    pub bold: bool,
    pub italic: bool,
    pub color: Option<u32>,
    pub argb: Option<u32>,
    pub vertical_alignment: String,
    pub paragraph: Option<RichTextParagraphStyle>,
    pub decoration: TextDecoration,
    #[serde(default)]
    pub decoration_flags: u8,
}

impl RichTextStyle {
    #[inline]
    pub fn has_underline(&self) -> bool {
        (self.decoration_flags & DECORATION_UNDERLINE) != 0
            || self.decoration == TextDecoration::Underline
    }

    #[inline]
    pub fn has_overline(&self) -> bool {
        (self.decoration_flags & DECORATION_OVERLINE) != 0
            || self.decoration == TextDecoration::Overline
    }

    #[inline]
    pub fn has_strikethrough(&self) -> bool {
        (self.decoration_flags & DECORATION_STRIKETHROUGH) != 0
            || self.decoration == TextDecoration::StrikeThrough
    }

    #[inline]
    pub fn set_decoration_flag(&mut self, flag: u8, on: bool) {
        if on {
            self.decoration_flags |= flag;
        } else {
            self.decoration_flags &= !flag;
        }
        self.decoration = if (self.decoration_flags & DECORATION_UNDERLINE) != 0 {
            TextDecoration::Underline
        } else if (self.decoration_flags & DECORATION_OVERLINE) != 0 {
            TextDecoration::Overline
        } else if (self.decoration_flags & DECORATION_STRIKETHROUGH) != 0 {
            TextDecoration::StrikeThrough
        } else {
            TextDecoration::None
        };
    }
}

impl Default for RichTextStyle {
    fn default() -> Self {
        Self {
            font: "Arial".into(),
            font_family: "Arial".into(),
            height: 2.5,
            width_factor: 1.0,
            oblique_degrees: 0.0,
            tracking: 1.0,
            bold: false,
            italic: false,
            color: None,
            argb: None,
            vertical_alignment: "Bottom".into(),
            paragraph: None,
            decoration: TextDecoration::None,
            decoration_flags: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextInline {
    pub text: String,
    pub lower: Option<String>,
    pub stack_separator: Option<char>,
    pub is_paragraph_control: bool,
    pub source_start: usize,
    pub source_length: usize,
    pub style: RichTextStyle,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextFormatDiagnostic {
    pub offset: usize,
    pub message: String,
}

impl TextFormatDiagnostic {
    pub fn code(&self) -> &'static str {
        "FORMAT_DIAGNOSTIC"
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextDocument {
    pub inlines: Vec<RichTextInline>,
    pub paragraph_style: RichTextParagraphStyle,
    pub diagnostics: Vec<TextFormatDiagnostic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichTextParseOptions {
    pub maximum_length: usize,
    pub maximum_depth: usize,
    pub maximum_characters: usize,
    pub maximum_inlines: usize,
}

impl Default for RichTextParseOptions {
    fn default() -> Self {
        Self {
            maximum_length: 1_048_576,
            maximum_depth: 64,
            maximum_characters: 1_048_576,
            maximum_inlines: 65_536,
        }
    }
}

/// MText rich-text parser supporting `\P`, `\L`/`\l`, `\O`/`\o`, `\K`/`\k`, `\H...;`, `\C...;`, and `{...}` groups.
pub struct RichText;

impl RichText {
    pub fn parse(
        input: &str,
        base: RichTextStyle,
        options: &RichTextParseOptions,
    ) -> RichTextDocument {
        Self::parse_with_mode(input, base, options, true)
    }

    pub fn parse_with_mode(
        input: &str,
        base: RichTextStyle,
        options: &RichTextParseOptions,
        multiline: bool,
    ) -> RichTextDocument {
        let mut diagnostics = Vec::new();
        if input.len() > options.maximum_length {
            diagnostics.push(TextFormatDiagnostic {
                offset: options.maximum_length,
                message: "Input exceeds maximum rich text length.".into(),
            });
            return RichTextDocument {
                inlines: Vec::new(),
                paragraph_style: RichTextParagraphStyle::default(),
                diagnostics,
            };
        }

        let mut inlines = Vec::new();
        let mut style_stack = vec![base.clone()];
        let mut cur_style = base;
        let mut buf = String::new();

        let flush = |buf: &mut String, style: &RichTextStyle, out: &mut Vec<RichTextInline>| {
            if !buf.is_empty() {
                let len = buf.len();
                out.push(RichTextInline {
                    text: std::mem::take(buf),
                    source_length: len,
                    style: style.clone(),
                    ..Default::default()
                });
            }
        };

        let chars: Vec<char> = input.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            match chars[i] {
                '{' if multiline => {
                    flush(&mut buf, &cur_style, &mut inlines);
                    if style_stack.len() < options.maximum_depth {
                        style_stack.push(cur_style.clone());
                    }
                    i += 1;
                }
                '}' if multiline => {
                    flush(&mut buf, &cur_style, &mut inlines);
                    if style_stack.len() > 1 {
                        cur_style = style_stack.pop().unwrap_or(cur_style);
                    }
                    i += 1;
                }
                '\\' if i + 1 < chars.len() && (multiline || matches!(chars[i + 1], 'U' | 'u')) => {
                    let cmd = chars[i + 1];
                    match cmd {
                        'P' | 'N' => {
                            buf.push('\n');
                            i += 2;
                        }
                        '~' => {
                            buf.push(' ');
                            i += 2;
                        }
                        '\\' | '{' | '}' => {
                            buf.push(cmd);
                            i += 2;
                        }
                        'L' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_UNDERLINE, true);
                            i += 2;
                        }
                        'l' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_UNDERLINE, false);
                            i += 2;
                        }
                        'O' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_OVERLINE, true);
                            i += 2;
                        }
                        'o' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_OVERLINE, false);
                            i += 2;
                        }
                        'K' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_STRIKETHROUGH, true);
                            i += 2;
                        }
                        'k' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.set_decoration_flag(DECORATION_STRIKETHROUGH, false);
                            i += 2;
                        }
                        'U' | 'u' if i + 6 < chars.len() && chars[i + 2] == '+' => {
                            let hex: String = chars[i + 3..i + 7].iter().collect();
                            if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                                if let Some(decoded) = char::from_u32(cp) {
                                    buf.push(decoded);
                                    i += 7;
                                    continue;
                                }
                            }
                            buf.push('\\');
                            buf.push(cmd);
                            i += 2;
                        }
                        'S' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            let start = i + 2;
                            let mut end = start;
                            while end < chars.len() && chars[end] != ';' {
                                end += 1;
                            }
                            let arg: String = chars[start..end].iter().collect();
                            if let Some((pos, sep)) = arg
                                .char_indices()
                                .find(|&(_, ch)| ch == '/' || ch == '#' || ch == '^')
                            {
                                let upper = arg[..pos].to_string();
                                let lower = arg[pos + sep.len_utf8()..].to_string();
                                inlines.push(RichTextInline {
                                    text: upper,
                                    lower: Some(lower),
                                    stack_separator: Some(sep),
                                    source_start: start,
                                    source_length: end.saturating_sub(start),
                                    style: cur_style.clone(),
                                    ..Default::default()
                                });
                            } else if !arg.is_empty() {
                                buf.push_str(&arg);
                            }
                            i = if end < chars.len() { end + 1 } else { end };
                        }
                        'H' | 'C' | 'c' | 'f' | 'F' | 'p' | 'W' | 'Q' | 'T' | 'A' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            let start = i + 2;
                            let mut end = start;
                            while end < chars.len() && chars[end] != ';' {
                                end += 1;
                            }
                            let arg: String = chars[start..end].iter().collect();
                            match cmd {
                                'H' => {
                                    if let Some(mult) =
                                        arg.strip_suffix('x').or_else(|| arg.strip_suffix('X'))
                                    {
                                        if let Ok(m) = mult.parse::<f64>() {
                                            if m > 0.0 {
                                                cur_style.height *= m;
                                            }
                                        }
                                    } else if let Ok(h) = arg.parse::<f64>() {
                                        if h > 0.0 {
                                            cur_style.height = h;
                                        }
                                    }
                                }
                                'C' => {
                                    if let Ok(aci) = arg.parse::<i32>() {
                                        cur_style.argb = MTextColorCodec::resolve_indexed(aci);
                                    }
                                }
                                'c' => {
                                    if let Ok(bgr) = arg.parse::<i32>() {
                                        cur_style.argb = MTextColorCodec::decode_true_color(bgr);
                                    }
                                }
                                'f' | 'F' => {
                                    let parts: Vec<&str> = arg.split('|').collect();
                                    if let Some(&font) = parts.first() {
                                        if !font.is_empty() {
                                            cur_style.font = font.to_string();
                                            cur_style.font_family = font.to_string();
                                        }
                                    }
                                    for part in parts.iter().skip(1) {
                                        if *part == "b1" {
                                            cur_style.bold = true;
                                        } else if *part == "b0" {
                                            cur_style.bold = false;
                                        } else if *part == "i1" {
                                            cur_style.italic = true;
                                        } else if *part == "i0" {
                                            cur_style.italic = false;
                                        }
                                    }
                                }
                                'W' => {
                                    if let Ok(w) = arg.parse::<f64>() {
                                        if w > 0.0 {
                                            cur_style.width_factor = w;
                                        }
                                    }
                                }
                                'Q' => {
                                    if let Ok(q) = arg.parse::<f64>() {
                                        cur_style.oblique_degrees = q;
                                    }
                                }
                                'T' => {
                                    if let Ok(t) = arg.parse::<f64>() {
                                        if t.is_finite() && t > 0.0 {
                                            cur_style.tracking = t.clamp(0.75, 4.0);
                                        }
                                    }
                                }
                                'A' => {
                                    cur_style.vertical_alignment = match arg.trim() {
                                        "0" => "Bottom".into(),
                                        "1" => "Center".into(),
                                        "2" => "Top".into(),
                                        _ => cur_style.vertical_alignment.clone(),
                                    };
                                }
                                'p' => {
                                    let mut ps = cur_style.paragraph.clone().unwrap_or_default();
                                    for tok in arg.split(',') {
                                        let t = tok.trim();
                                        if let Some(rest) = t.strip_prefix('i') {
                                            if let Ok(v) = rest.parse::<f64>() {
                                                ps.first_line_indent = v;
                                            }
                                        } else if let Some(rest) = t.strip_prefix('l') {
                                            if let Ok(v) = rest.parse::<f64>() {
                                                ps.left_indent = v;
                                            }
                                        } else if let Some(rest) = t.strip_prefix('r') {
                                            if let Ok(v) = rest.parse::<f64>() {
                                                ps.right_indent = v;
                                            }
                                        } else if let Some(rest) = t.strip_prefix('q') {
                                            ps.alignment = match rest {
                                                "c" => ParagraphAlignment::Center,
                                                "r" => ParagraphAlignment::Right,
                                                "j" => ParagraphAlignment::Justified,
                                                "d" => ParagraphAlignment::Distributed,
                                                _ => ParagraphAlignment::Left,
                                            };
                                        }
                                    }
                                    cur_style.paragraph = Some(ps);
                                }
                                _ => {}
                            }
                            i = if end < chars.len() { end + 1 } else { end };
                        }
                        _ => {
                            buf.push('\\');
                            buf.push(cmd);
                            i += 2;
                        }
                    }
                }
                '%' if i + 2 < chars.len() && chars[i + 1] == '%' => {
                    match chars[i + 2] {
                        'c' | 'C' => {
                            buf.push('Ø');
                            i += 3;
                        }
                        'd' | 'D' => {
                            buf.push('°');
                            i += 3;
                        }
                        'p' | 'P' => {
                            buf.push('±');
                            i += 3;
                        }
                        '%' => {
                            buf.push('%');
                            i += 3;
                        }
                        'u' | 'U' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.decoration = if cur_style.decoration == TextDecoration::Underline {
                                TextDecoration::None
                            } else {
                                TextDecoration::Underline
                            };
                            i += 3;
                        }
                        'o' | 'O' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.decoration = if cur_style.decoration == TextDecoration::Overline {
                                TextDecoration::None
                            } else {
                                TextDecoration::Overline
                            };
                            i += 3;
                        }
                        'k' | 'K' => {
                            flush(&mut buf, &cur_style, &mut inlines);
                            cur_style.decoration = if cur_style.decoration == TextDecoration::StrikeThrough {
                                TextDecoration::None
                            } else {
                                TextDecoration::StrikeThrough
                            };
                            i += 3;
                        }
                        d if d.is_ascii_digit() && i + 4 < chars.len() && chars[i + 3].is_ascii_digit() && chars[i + 4].is_ascii_digit() => {
                            let digits: String = chars[i + 2..i + 5].iter().collect();
                            if let Ok(code) = digits.parse::<u32>() {
                                if let Some(ch) = char::from_u32(code) {
                                    buf.push(ch);
                                    i += 5;
                                    continue;
                                }
                            }
                            buf.push('%');
                            i += 1;
                        }
                        _ => {
                            buf.push('%');
                            i += 1;
                        }
                    }
                }
                c => {
                    buf.push(c);
                    i += 1;
                }
            }
        }
        flush(&mut buf, &cur_style, &mut inlines);

        RichTextDocument {
            inlines,
            paragraph_style: RichTextParagraphStyle::default(),
            diagnostics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_underline_overline_strikethrough_percent_and_mtext_width_codes() {
        let doc = RichText::parse(
            r"%%uFLOOR PLAN%%u %%oTOP%%o %%kOLD%%k %%% %%065 \W0.8;\Q15;NOTE",
            RichTextStyle::default(),
            &RichTextParseOptions::default(),
        );
        let plain: String = doc.inlines.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(plain, "FLOOR PLAN TOP OLD % A NOTE");
        assert!(doc
            .inlines
            .iter()
            .any(|r| r.text == "FLOOR PLAN" && r.style.decoration == TextDecoration::Underline));
        assert!(doc
            .inlines
            .iter()
            .any(|r| r.text == "TOP" && r.style.decoration == TextDecoration::Overline));
        assert!(doc
            .inlines
            .iter()
            .any(|r| r.text == "OLD" && r.style.decoration == TextDecoration::StrikeThrough));
        assert!(doc
            .inlines
            .iter()
            .any(|r| r.text == "NOTE" && (r.style.width_factor - 0.8).abs() < 1e-6));
    }
}

