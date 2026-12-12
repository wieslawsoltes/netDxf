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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ParagraphAlignment {
    #[default]
    Left,
    Center,
    Right,
    Justified,
    Distributed,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParagraphLineSpacing {
    pub factor: f64,
    pub exact: bool,
}

impl ParagraphLineSpacing {
    #[allow(clippy::should_implement_trait)]
    pub fn default() -> Self {
        Self {
            factor: 1.0,
            exact: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ParagraphTabAlignment {
    #[default]
    Left,
    Center,
    Right,
    Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParagraphTabStop {
    pub position: f64,
    pub alignment: ParagraphTabAlignment,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextParagraphStyle {
    pub alignment: ParagraphAlignment,
    pub first_line_indent: f64,
    pub left_indent: f64,
    pub right_indent: f64,
    pub space_before: f64,
    pub space_after: f64,
    pub line_spacing: Option<ParagraphLineSpacing>,
    pub line_spacing_value: f64,
    pub tab_stops: Vec<ParagraphTabStop>,
}

impl RichTextParagraphStyle {
    #[allow(clippy::should_implement_trait)]
    pub fn default() -> Self {
        <Self as Default>::default()
    }

    pub fn tabs(&self) -> &[ParagraphTabStop] {
        &self.tab_stops
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.first_line_indent.is_finite()
            || !self.left_indent.is_finite()
            || !self.right_indent.is_finite()
            || !self.space_before.is_finite()
            || !self.space_after.is_finite()
        {
            return Err("Paragraph metrics must be finite.".into());
        }
        if let Some(ls) = self.line_spacing {
            if !ls.factor.is_finite() || ls.factor <= 0.0 {
                return Err("Paragraph line spacing factor must be positive and finite.".into());
            }
        }
        Ok(())
    }
}

pub struct MTextParagraphControl;

impl MTextParagraphControl {
    pub fn parse(code: &str) -> RichTextParagraphStyle {
        Self::parse_paragraph_code(code)
    }

    /// Parses an MText `\px...;` paragraph control directive into [`RichTextParagraphStyle`].
    pub fn parse_paragraph_code(code: &str) -> RichTextParagraphStyle {
        Self::parse_with_inherited(code, None)
    }

    /// Parses an MText `\px...;` paragraph control directive, starting from `inherited` when present.
    /// Supports `q` (alignment `l`/`c`/`r`/`j`/`d`/`*`), `i` (first-line indent), `l` (left indent),
    /// `r` (right indent), `b` (space before), `a` (space after), `s` (line spacing `a`/`e`/`m`/`*`),
    /// `t` (tab stops with optional `c`/`r`/`d` alignment), and `*` (full reset).
    pub fn parse_with_inherited(
        code: &str,
        inherited: Option<&RichTextParagraphStyle>,
    ) -> RichTextParagraphStyle {
        let mut style = inherited.cloned().unwrap_or_default();
        let trimmed = code.trim();
        let body = trimmed
            .strip_prefix("\\p")
            .unwrap_or(trimmed)
            .trim_end_matches(';')
            .trim();
        if body == "*" {
            return RichTextParagraphStyle::default();
        }
        let mut tab_mode = false;
        let mut parsed_tabs: Option<Vec<ParagraphTabStop>> = None;

        let push_tab = |tok: &str, tabs: &mut Vec<ParagraphTabStop>| {
            if tok.is_empty() || tok == "*" || tabs.len() >= 4096 {
                return;
            }
            let (alignment, num_str) = if let Some(rest) = tok.strip_prefix('c') {
                (ParagraphTabAlignment::Center, rest)
            } else if let Some(rest) = tok.strip_prefix('r') {
                (ParagraphTabAlignment::Right, rest)
            } else if let Some(rest) = tok.strip_prefix('d') {
                (ParagraphTabAlignment::Decimal, rest)
            } else if let Some(rest) = tok.strip_prefix('l') {
                (ParagraphTabAlignment::Left, rest)
            } else {
                (ParagraphTabAlignment::Left, tok)
            };
            if let Ok(pos) = num_str.parse::<f64>() {
                if pos.is_finite() && pos > 0.0 && pos <= 10_000.0 {
                    tabs.push(ParagraphTabStop {
                        position: pos,
                        alignment,
                    });
                }
            }
        };

        for raw_token in body.split(',') {
            let token = raw_token.trim().trim_start_matches('x');
            if token.is_empty() {
                continue;
            }
            if tab_mode {
                if let Some(ref mut tabs) = parsed_tabs {
                    push_tab(token, tabs);
                }
                continue;
            }
            if token == "*" {
                style = RichTextParagraphStyle::default();
                continue;
            }
            let mut chars = token.chars();
            let Some(key) = chars.next() else {
                continue;
            };
            let rest = chars.as_str();
            match key {
                'q' => {
                    style.alignment = match rest {
                        "c" => ParagraphAlignment::Center,
                        "r" => ParagraphAlignment::Right,
                        "j" => ParagraphAlignment::Justified,
                        "d" => ParagraphAlignment::Distributed,
                        "l" | "*" => ParagraphAlignment::Left,
                        _ => style.alignment,
                    };
                }
                'i' => {
                    if rest == "*" {
                        style.first_line_indent = 0.0;
                    } else if let Ok(v) = rest.parse::<f64>() {
                        if v.is_finite() && v.abs() <= 10_000.0 {
                            style.first_line_indent = v;
                        }
                    }
                }
                'l' => {
                    if rest == "*" {
                        style.left_indent = 0.0;
                    } else if let Ok(v) = rest.parse::<f64>() {
                        if v.is_finite() && (0.0..=10_000.0).contains(&v) {
                            style.left_indent = v;
                        }
                    }
                }
                'r' => {
                    if rest == "*" {
                        style.right_indent = 0.0;
                    } else if let Ok(v) = rest.parse::<f64>() {
                        if v.is_finite() && (0.0..=10_000.0).contains(&v) {
                            style.right_indent = v;
                        }
                    }
                }
                'b' => {
                    if rest == "*" {
                        style.space_before = 0.0;
                    } else if let Ok(v) = rest.parse::<f64>() {
                        if v.is_finite() && (0.0..=10_000.0).contains(&v) {
                            style.space_before = v;
                        }
                    }
                }
                'a' => {
                    if rest == "*" {
                        style.space_after = 0.0;
                    } else if let Ok(v) = rest.parse::<f64>() {
                        if v.is_finite() && (0.0..=10_000.0).contains(&v) {
                            style.space_after = v;
                        }
                    }
                }
                's' => {
                    if rest == "*" {
                        style.line_spacing = None;
                        style.line_spacing_value = 0.0;
                    } else if let Some(num) = rest.strip_prefix('e') {
                        if let Ok(v) = num.parse::<f64>() {
                            if v.is_finite() && v > 0.0 && v <= 10_000.0 {
                                style.line_spacing = Some(ParagraphLineSpacing {
                                    factor: v,
                                    exact: true,
                                });
                                style.line_spacing_value = v;
                            }
                        }
                    } else if let Some(num) = rest.strip_prefix('a') {
                        if let Ok(v) = num.parse::<f64>() {
                            if v.is_finite() && v > 0.0 && v <= 10_000.0 {
                                style.line_spacing = Some(ParagraphLineSpacing {
                                    factor: v,
                                    exact: false,
                                });
                                style.line_spacing_value = v;
                            }
                        }
                    } else {
                        let num = rest.strip_prefix('m').unwrap_or(rest);
                        if let Ok(v) = num.parse::<f64>() {
                            if v.is_finite() && v > 0.0 && v <= 10_000.0 {
                                style.line_spacing = Some(ParagraphLineSpacing {
                                    factor: v,
                                    exact: false,
                                });
                                style.line_spacing_value = 0.0;
                            }
                        }
                    }
                }
                't' => {
                    tab_mode = true;
                    let mut tabs = Vec::new();
                    if !rest.is_empty() && rest != "*" {
                        push_tab(rest, &mut tabs);
                    }
                    parsed_tabs = Some(tabs);
                }
                _ => {}
            }
        }
        if let Some(mut tabs) = parsed_tabs {
            tabs.sort_by(|a, b| a.position.total_cmp(&b.position));
            tabs.dedup_by(|a, b| (a.position - b.position).abs() < 1e-9);
            style.tab_stops = tabs;
        }
        style
    }
}

