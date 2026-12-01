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

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct TextRunMetrics {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
}

impl TextRunMetrics {
    pub fn advance(&self) -> f64 {
        self.width
    }

    pub fn glyph_bounds(&self) -> Bounds2 {
        Bounds2::new(0.0, -self.descent, self.width, self.ascent)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PositionedTextRun {
    pub text: String,
    pub origin: Vec3,
    pub x: f64,
    pub y: f64,
    pub advance: f64,
    pub style: RichTextStyle,
    pub metrics: TextRunMetrics,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct TextRule {
    pub start: Vec3,
    pub end: Vec3,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub color: Option<u32>,
    pub thickness: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextLine {
    pub runs: Vec<PositionedTextRun>,
    pub rules: Vec<TextRule>,
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub right: f64,
    pub baseline: f64,
    pub line: usize,
    pub paragraph: usize,
    pub is_paragraph_end: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextLayoutResult {
    pub lines: Vec<RichTextLine>,
    pub runs: Vec<PositionedTextRun>,
    pub rules: Vec<TextRule>,
    pub bounds: Bounds2,
    pub layout_bounds: Bounds2,
    pub diagnostics: Vec<TextFormatDiagnostic>,
    pub total_width: f64,
    pub total_height: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RichTextLayout {
    pub lines: Vec<RichTextLine>,
    pub boxes: Vec<Bounds2>,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub ascent: f64,
    pub descent: f64,
    pub baseline: f64,
    pub nominal_height: f64,
    pub number: usize,
    pub paragraph: usize,
    pub style: RichTextStyle,
    pub cursor: Vec3,
    pub end: Vec3,
    pub has_content: bool,
    pub has_tab: bool,
    pub approximate_metrics: bool,
}

impl RichTextLayout {
    pub fn layout(
        doc: &RichTextDocument,
        engine: &dyn ITextLayoutEngine,
        line_spacing: f64,
    ) -> RichTextLayoutResult {
        Self::layout_aligned(doc, engine, line_spacing, 0.0, "TopLeft")
    }

    /// Full CAD-accurate layout with word wrapping (`wrap_width > 0`), horizontal alignment
    /// (`Left` / `Center` / `Right`), and AutoCAD vertical anchor alignment
    /// (`Top*` / `Middle*` / `Bottom*` / `Baseline*`).
    ///
    /// Coordinates are in local text space where `+X` is along `text.x_axis` and `+Y` is upward
    /// along `text.y_axis`; each `PositionedTextRun`'s `(x, y)` is the run's **baseline left**
    /// point!
    pub fn layout_aligned(
        doc: &RichTextDocument,
        engine: &dyn ITextLayoutEngine,
        line_spacing: f64,
        wrap_width: f64,
        alignment: &str,
    ) -> RichTextLayoutResult {
        let mut lines: Vec<RichTextLine> = vec![RichTextLine::default()];
        let mut cur_x = 0.0;
        let max_w = if wrap_width > 1e-6 { wrap_width } else { f64::INFINITY };
        let spacing_mult = (line_spacing.max(0.25)) * (5.0 / 3.0);

        let push_run = |text: &str,
                        style: &RichTextStyle,
                        lines: &mut Vec<RichTextLine>,
                        cur_x: &mut f64| {
            let metrics = engine.measure_run(text, style);
            if *cur_x > 1e-6 && (*cur_x + metrics.width) > max_w {
                lines.push(RichTextLine::default());
                *cur_x = 0.0;
            }
            let line = lines.last_mut().unwrap();
            let trimmed_start = if *cur_x <= 1e-6 {
                text.trim_start_matches(' ')
            } else {
                text
            };
            if trimmed_start.is_empty() {
                return;
            }
            let m = if trimmed_start.len() == text.len() {
                metrics
            } else {
                engine.measure_run(trimmed_start, style)
            };
            line.runs.push(PositionedTextRun {
                text: trimmed_start.to_string(),
                origin: Vec3::xy(*cur_x, 0.0),
                x: *cur_x,
                y: 0.0,
                advance: m.width,
                style: style.clone(),
                metrics: m,
            });
            *cur_x += m.width;
            line.width = *cur_x;
            line.height = line.height.max(style.height.max(m.ascent + m.descent));
        };

        for inline in &doc.inlines {
            for (seg_idx, segment) in inline.text.split('\n').enumerate() {
                if seg_idx > 0 {
                    if let Some(last) = lines.last_mut() {
                        if last.height <= 0.0 {
                            last.height = inline.style.height;
                        }
                        last.is_paragraph_end = true;
                    }
                    cur_x = 0.0;
                    lines.push(RichTextLine::default());
                }
                if segment.is_empty() {
                    continue;
                }
                if max_w.is_finite() {
                    // Word-wrap segment preserving spaces
                    let mut word_buf = String::new();
                    for ch in segment.chars() {
                        word_buf.push(ch);
                        if ch == ' ' {
                            push_run(&word_buf, &inline.style, &mut lines, &mut cur_x);
                            word_buf.clear();
                        }
                    }
                    if !word_buf.is_empty() {
                        push_run(&word_buf, &inline.style, &mut lines, &mut cur_x);
                    }
                } else {
                    push_run(segment, &inline.style, &mut lines, &mut cur_x);
                }
            }
        }

        // Compute vertical baseline positions starting from top = 0 going downward (-Y)
        let default_h = doc
            .inlines
            .first()
            .map_or(2.5, |i| i.style.height.max(1e-6));
        let mut cursor_top = 0.0;
        let mut total_width = 0.0_f64;
        for (idx, line) in lines.iter_mut().enumerate() {
            let lh = if line.height > 1e-9 {
                line.height
            } else {
                default_h
            };
            line.height = lh;
            line.line = idx;
            // Ascent is ~0.8 * lh; baseline sits at cursor_top - lh
            line.baseline = cursor_top - lh;
            cursor_top -= lh * spacing_mult;
            total_width = total_width.max(line.width);
        }
        let total_height = lines
            .last()
            .map_or(default_h, |l| (-l.baseline).max(default_h));

        // Horizontal alignment & vertical anchor offset from AutoCAD alignment/attachment name
        let align_lower = alignment.to_ascii_lowercase();
        let h_factor = if align_lower.contains("center") || align_lower == "middle" {
            0.5
        } else if align_lower.contains("right") {
            1.0
        } else {
            0.0
        };
        let y_shift = if align_lower.contains("top") {
            0.0
        } else if align_lower.contains("middle") {
            total_height * 0.5
        } else if align_lower.contains("bottom") || align_lower.contains("baseline") {
            total_height
        } else {
            // Default single-line DXF Text is BaselineLeft -> baseline at y = 0
            total_height
        };

        let ref_width = if max_w.is_finite() {
            max_w.max(total_width)
        } else {
            total_width
        };

        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        for line in &mut lines {
            let line_x_shift = -line.width * h_factor;
            // For centered/right multi-line MText with RectangleWidth, anchor relative to ref_width
            let effective_x_shift = if max_w.is_finite() && h_factor > 0.0 {
                (ref_width - line.width) * h_factor - ref_width * h_factor
            } else {
                line_x_shift
            };
            line.left = effective_x_shift;
            line.right = effective_x_shift + line.width;
            line.baseline += y_shift;
            for run in &mut line.runs {
                run.x += effective_x_shift;
                run.y = line.baseline;
                run.origin = Vec3::xy(run.x, run.y);
                min_x = min_x.min(run.x);
                max_x = max_x.max(run.x + run.advance);
                min_y = min_y.min(run.y);
                max_y = max_y.max(run.y + run.style.height);
                let rule_y = match run.style.decoration {
                    TextDecoration::Underline => Some(run.y - run.style.height * 0.12),
                    TextDecoration::Overline => Some(run.y + run.style.height * 1.08),
                    TextDecoration::StrikeThrough => Some(run.y + run.style.height * 0.42),
                    TextDecoration::None => None,
                };
                if let Some(ry) = rule_y {
                    line.rules.push(TextRule {
                        start: Vec3::xy(run.x, ry),
                        end: Vec3::xy(run.x + run.advance, ry),
                        x1: run.x,
                        y1: ry,
                        x2: run.x + run.advance,
                        y2: ry,
                        color: run.style.argb,
                        thickness: (run.style.height * 0.06).max(0.05),
                    });
                }
            }
        }

        let all_runs: Vec<PositionedTextRun> =
            lines.iter().flat_map(|l| l.runs.iter().cloned()).collect();
        let all_rules: Vec<TextRule> =
            lines.iter().flat_map(|l| l.rules.iter().copied()).collect();
        let bounds = if min_x.is_finite() {
            Bounds2::new(min_x, min_y, max_x, max_y)
        } else {
            Bounds2::EMPTY
        };
        RichTextLayoutResult {
            lines,
            runs: all_runs,
            rules: all_rules,
            bounds,
            layout_bounds: bounds,
            diagnostics: doc.diagnostics.clone(),
            total_width,
            total_height,
        }
    }
}

