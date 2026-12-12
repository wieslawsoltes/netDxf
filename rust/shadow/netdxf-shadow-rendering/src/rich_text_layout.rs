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
        Self::layout_aligned_with_options(doc, engine, line_spacing, false, wrap_width, alignment)
    }

    pub fn layout_aligned_with_options(
        doc: &RichTextDocument,
        engine: &dyn ITextLayoutEngine,
        line_spacing: f64,
        exact_line_spacing: bool,
        wrap_width: f64,
        alignment: &str,
    ) -> RichTextLayoutResult {
        let default_h = doc
            .inlines
            .iter()
            .find(|i| i.style.height > 1e-6)
            .map_or(2.5, |i| i.style.height);
        let mut lines: Vec<RichTextLine> = vec![RichTextLine::default()];
        let mut line_paragraphs: Vec<Option<RichTextParagraphStyle>> = vec![None];
        let mut line_has_tab: Vec<bool> = vec![false];
        let mut cur_x = 0.0;
        let max_w = if wrap_width > 1e-6 { wrap_width } else { f64::INFINITY };
        let spacing_mult = (line_spacing.max(0.25)) * (5.0 / 3.0);

        // Measure a piece of text with tracking handled explicitly per character when tracking != 1.0
        // (avoids double-scaling across engines while guaranteeing tracking parity on all engines).
        let measure_piece = |text: &str, style: &RichTextStyle| -> TextRunMetrics {
            if (style.tracking - 1.0).abs() <= 1e-6 {
                return engine.measure_run(text, style);
            }
            let mut unit_style = style.clone();
            unit_style.tracking = 1.0;
            let gap = (style.tracking - 1.0) * style.height * 0.5 * style.width_factor.max(0.05);
            let mut total_w = 0.0;
            let mut max_asc = 0.0_f64;
            let mut max_desc = 0.0_f64;
            let mut buf = [0u8; 4];
            for (ci, ch) in text.chars().enumerate() {
                if ci > 0 {
                    total_w += gap;
                }
                let s = ch.encode_utf8(&mut buf);
                let cm = engine.measure_run(s, &unit_style);
                total_w += cm.width;
                max_asc = max_asc.max(cm.ascent);
                max_desc = max_desc.max(cm.descent);
            }
            TextRunMetrics {
                width: total_w.max(0.0),
                ascent: max_asc,
                descent: max_desc,
            }
        };

        let append_tracked_runs = |text: &str,
                                   style: &RichTextStyle,
                                   line: &mut RichTextLine,
                                   cur_x: &mut f64| {
            if (style.tracking - 1.0).abs() <= 1e-6 {
                let m = engine.measure_run(text, style);
                line.runs.push(PositionedTextRun {
                    text: text.to_string(),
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
            } else {
                let mut unit_style = style.clone();
                unit_style.tracking = 1.0;
                let gap =
                    (style.tracking - 1.0) * style.height * 0.5 * style.width_factor.max(0.05);
                let mut buf = [0u8; 4];
                for (ci, ch) in text.chars().enumerate() {
                    if ci > 0 {
                        *cur_x = (*cur_x + gap).max(0.0);
                    }
                    let s = ch.encode_utf8(&mut buf);
                    let cm = engine.measure_run(s, &unit_style);
                    line.runs.push(PositionedTextRun {
                        text: s.to_string(),
                        origin: Vec3::xy(*cur_x, 0.0),
                        x: *cur_x,
                        y: 0.0,
                        advance: cm.width,
                        style: style.clone(),
                        metrics: cm,
                    });
                    *cur_x += cm.width;
                    line.height = line.height.max(style.height.max(cm.ascent + cm.descent));
                }
                line.width = *cur_x;
            }
        };

        let next_tab_stop =
            |cursor_x: f64, field_width: f64, para: Option<&RichTextParagraphStyle>| -> f64 {
                let interval = (4.0 * default_h).max(1e-3);
                let eps = 1e-6;
                if let Some(p) = para {
                    for stop in &p.tab_stops {
                        let pos = stop.position * default_h;
                        let target_x = match stop.alignment {
                            ParagraphTabAlignment::Left => pos,
                            ParagraphTabAlignment::Center => pos - field_width * 0.5,
                            ParagraphTabAlignment::Right | ParagraphTabAlignment::Decimal => {
                                pos - field_width
                            }
                        };
                        if target_x > cursor_x + eps {
                            return target_x;
                        }
                    }
                }
                let next_idx = ((cursor_x + eps) / interval).floor() + 1.0;
                next_idx * interval
            };

        let push_run = |text: &str,
                        style: &RichTextStyle,
                        lines: &mut Vec<RichTextLine>,
                        line_paragraphs: &mut Vec<Option<RichTextParagraphStyle>>,
                        line_has_tab: &mut Vec<bool>,
                        cur_x: &mut f64| {
            let active_para = line_paragraphs
                .last()
                .and_then(|p| p.as_ref())
                .or(style.paragraph.as_ref());
            let eff_max_w = if max_w.is_finite() {
                let left_pad = active_para.map_or(0.0, |p| p.left_indent.max(0.0) * default_h);
                let right_pad = active_para.map_or(0.0, |p| p.right_indent.max(0.0) * default_h);
                (max_w - left_pad - right_pad).max(style.height.max(1.0))
            } else {
                f64::INFINITY
            };
            let metrics = measure_piece(text, style);
            if *cur_x > 1e-6 && (*cur_x + metrics.width) > eff_max_w {
                let prev_para = line_paragraphs
                    .last()
                    .and_then(|p| p.clone())
                    .or_else(|| style.paragraph.clone());
                lines.push(RichTextLine::default());
                line_paragraphs.push(prev_para);
                line_has_tab.push(false);
                *cur_x = 0.0;
            }
            let line = lines.last_mut().unwrap();
            if line_paragraphs.last().is_some_and(|p| p.is_none()) && style.paragraph.is_some() {
                *line_paragraphs.last_mut().unwrap() = style.paragraph.clone();
            }
            let trimmed_start = if *cur_x <= 1e-6 {
                text.trim_start_matches(' ')
            } else {
                text
            };
            if trimmed_start.is_empty() {
                return;
            }
            append_tracked_runs(trimmed_start, style, line, cur_x);
        };

        for inline in &doc.inlines {
            if inline.is_paragraph_control {
                if let Some(last_p) = line_paragraphs.last_mut() {
                    *last_p = inline.style.paragraph.clone();
                }
                continue;
            }
            // Stacked fractions (\Snum/den;, \Snum#den;, \Snum^den;)
            if let Some(ref lower) = inline.lower {
                let mut sub_style = inline.style.clone();
                sub_style.height = (inline.style.height * 0.7).max(0.1);
                let sep = inline.stack_separator.unwrap_or('/');
                let m_up = measure_piece(&inline.text, &sub_style);
                let m_lo = measure_piece(lower, &sub_style);
                let frac_w = if sep == '#' {
                    m_up.width + m_lo.width + sub_style.height * 0.4
                } else {
                    m_up.width.max(m_lo.width)
                };
                if cur_x > 1e-6 && (cur_x + frac_w) > max_w {
                    let prev_para = line_paragraphs
                        .last()
                        .and_then(|p| p.clone())
                        .or_else(|| inline.style.paragraph.clone());
                    lines.push(RichTextLine::default());
                    line_paragraphs.push(prev_para);
                    line_has_tab.push(false);
                    cur_x = 0.0;
                }
                let line = lines.last_mut().unwrap();
                if line_paragraphs.last().is_some_and(|p| p.is_none())
                    && inline.style.paragraph.is_some()
                {
                    *line_paragraphs.last_mut().unwrap() = inline.style.paragraph.clone();
                }
                let x0 = cur_x;
                let base_h = inline.style.height;
                if sep == '#' {
                    // Diagonal fraction
                    if !inline.text.is_empty() {
                        line.runs.push(PositionedTextRun {
                            text: inline.text.clone(),
                            origin: Vec3::xy(x0, base_h * 0.38),
                            x: x0,
                            y: base_h * 0.38,
                            advance: m_up.width,
                            style: sub_style.clone(),
                            metrics: m_up,
                        });
                    }
                    let lo_x = x0 + m_up.width + sub_style.height * 0.35;
                    if !lower.is_empty() {
                        line.runs.push(PositionedTextRun {
                            text: lower.clone(),
                            origin: Vec3::xy(lo_x, 0.0),
                            x: lo_x,
                            y: 0.0,
                            advance: m_lo.width,
                            style: sub_style.clone(),
                            metrics: m_lo,
                        });
                    }
                    let slash_x0 = x0 + m_up.width + sub_style.height * 0.05;
                    let slash_x1 = lo_x - sub_style.height * 0.05;
                    line.rules.push(TextRule {
                        start: Vec3::xy(slash_x0, 0.0),
                        end: Vec3::xy(slash_x1, base_h * 0.95),
                        x1: slash_x0,
                        y1: 0.0,
                        x2: slash_x1,
                        y2: base_h * 0.95,
                        color: inline.style.argb,
                        thickness: (base_h * 0.05).max(0.04),
                    });
                } else {
                    // Horizontal fraction ('/') or tolerance stack ('^')
                    let up_x = x0 + (frac_w - m_up.width) * 0.5;
                    let lo_x = x0 + (frac_w - m_lo.width) * 0.5;
                    if !inline.text.is_empty() {
                        line.runs.push(PositionedTextRun {
                            text: inline.text.clone(),
                            origin: Vec3::xy(up_x, base_h * 0.58),
                            x: up_x,
                            y: base_h * 0.58,
                            advance: m_up.width,
                            style: sub_style.clone(),
                            metrics: m_up,
                        });
                    }
                    if !lower.is_empty() {
                        line.runs.push(PositionedTextRun {
                            text: lower.clone(),
                            origin: Vec3::xy(lo_x, -base_h * 0.12),
                            x: lo_x,
                            y: -base_h * 0.12,
                            advance: m_lo.width,
                            style: sub_style.clone(),
                            metrics: m_lo,
                        });
                    }
                    if sep == '/' {
                        let bar_y = base_h * 0.48;
                        line.rules.push(TextRule {
                            start: Vec3::xy(x0, bar_y),
                            end: Vec3::xy(x0 + frac_w, bar_y),
                            x1: x0,
                            y1: bar_y,
                            x2: x0 + frac_w,
                            y2: bar_y,
                            color: inline.style.argb,
                            thickness: (base_h * 0.05).max(0.04),
                        });
                    }
                }
                cur_x += frac_w;
                line.width = cur_x;
                line.height = line.height.max(base_h * 1.25);
                continue;
            }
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
                    line_paragraphs.push(inline.style.paragraph.clone());
                    line_has_tab.push(false);
                }
                if segment.is_empty() {
                    continue;
                }
                for (tab_idx, tab_field) in segment.split('\t').enumerate() {
                    if tab_idx > 0 {
                        if let Some(flag) = line_has_tab.last_mut() {
                            *flag = true;
                        }
                        let field_w = measure_piece(tab_field, &inline.style).width;
                        let active_para = line_paragraphs
                            .last()
                            .and_then(|p| p.as_ref())
                            .or(inline.style.paragraph.as_ref());
                        let next_x = next_tab_stop(cur_x, field_w, active_para);
                        cur_x = next_x;
                        if let Some(line) = lines.last_mut() {
                            line.width = line.width.max(cur_x);
                        }
                    }
                    if tab_field.is_empty() {
                        continue;
                    }
                    if max_w.is_finite() {
                        // Word-wrap segment preserving spaces (non-breaking space \u{00A0} does not break!)
                        let mut word_buf = String::new();
                        for ch in tab_field.chars() {
                            word_buf.push(ch);
                            if ch == ' ' {
                                push_run(
                                    &word_buf,
                                    &inline.style,
                                    &mut lines,
                                    &mut line_paragraphs,
                                    &mut line_has_tab,
                                    &mut cur_x,
                                );
                                word_buf.clear();
                            }
                        }
                        if !word_buf.is_empty() {
                            push_run(
                                &word_buf,
                                &inline.style,
                                &mut lines,
                                &mut line_paragraphs,
                                &mut line_has_tab,
                                &mut cur_x,
                            );
                        }
                    } else {
                        push_run(
                            tab_field,
                            &inline.style,
                            &mut lines,
                            &mut line_paragraphs,
                            &mut line_has_tab,
                            &mut cur_x,
                        );
                    }
                }
            }
        }
        if let Some(last) = lines.last_mut() {
            last.is_paragraph_end = true;
        }

        // Compute vertical baseline positions starting from top = 0 going downward (-Y)
        let mut cursor_top = 0.0;
        let mut total_width = 0.0_f64;
        let mut para_idx = 0usize;
        let mut prev_para_end = true;
        for (idx, line) in lines.iter_mut().enumerate() {
            let is_first_line = prev_para_end;
            let para = line_paragraphs.get(idx).and_then(|p| p.as_ref());
            if is_first_line {
                if let Some(p) = para {
                    if p.space_before > 0.0 {
                        cursor_top -= p.space_before * default_h;
                    }
                }
            }
            let lh = if line.height > 1e-9 {
                line.height
            } else {
                default_h
            };
            line.height = lh;
            line.line = idx;
            line.paragraph = para_idx;
            let base_step = if exact_line_spacing {
                default_h * spacing_mult
            } else {
                lh * spacing_mult
            };
            let step = if let Some(pls) = para.and_then(|p| p.line_spacing) {
                let lsv = para.map_or(0.0, |p| p.line_spacing_value);
                if pls.exact && lsv > 0.0 {
                    lsv
                } else if lsv > 0.0 {
                    base_step.max(lsv)
                } else {
                    lh * (5.0 / 3.0) * pls.factor.max(0.25)
                }
            } else {
                base_step
            };
            line.baseline = cursor_top - lh;
            cursor_top -= step;
            let line_right_pad = para.map_or(0.0, |p| p.right_indent.max(0.0) * default_h);
            let line_left_pad = para.map_or(0.0, |p| {
                let base = p.left_indent.max(0.0);
                let first = if is_first_line { p.first_line_indent } else { 0.0 };
                (base + first).max(0.0) * default_h
            });
            total_width = total_width.max(line.width + line_left_pad + line_right_pad);
            if line.is_paragraph_end {
                if let Some(p) = para {
                    if p.space_after > 0.0 {
                        cursor_top -= p.space_after * default_h;
                    }
                }
                para_idx += 1;
            }
            prev_para_end = line.is_paragraph_end;
        }
        let last_after = lines
            .last()
            .and_then(|_| line_paragraphs.last().and_then(|p| p.as_ref()))
            .map_or(0.0, |p| p.space_after.max(0.0) * default_h);
        let total_height = lines
            .last()
            .map_or(default_h, |l| (-l.baseline + last_after).max(default_h));

        // Horizontal alignment & vertical anchor offset from alignment/attachment name
        let align_lower = alignment.to_ascii_lowercase();
        let default_h_factor = if align_lower.contains("center") || align_lower == "middle" {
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
        } else {
            // Bottom, baseline, and default alignment anchor at the bottom edge.
            total_height
        };

        let ref_width = if max_w.is_finite() {
            max_w.max(total_width)
        } else {
            total_width
        };
        let box_x_origin = -ref_width * default_h_factor;

        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        let mut prev_para_end = true;
        for (l_idx, line) in lines.iter_mut().enumerate() {
            let is_first_line = prev_para_end;
            prev_para_end = line.is_paragraph_end;
            let para = line_paragraphs.get(l_idx).and_then(|p| p.as_ref());
            let has_tab = line_has_tab.get(l_idx).copied().unwrap_or(false);
            let para_align = para.map(|p| p.alignment);
            let indent_x = para.map_or(0.0, |p| {
                let base = p.left_indent.max(0.0);
                let first = if is_first_line { p.first_line_indent } else { 0.0 };
                (base + first).max(0.0) * default_h
            });
            let right_indent_x = para.map_or(0.0, |p| p.right_indent.max(0.0) * default_h);
            let avail_w = (ref_width - indent_x - right_indent_x).max(0.0);
            let slack = (avail_w - line.width).max(0.0);

            let effective_x_shift = match para_align {
                Some(ParagraphAlignment::Center) => box_x_origin + indent_x + slack * 0.5,
                Some(ParagraphAlignment::Right) => box_x_origin + indent_x + slack,
                Some(ParagraphAlignment::Left)
                | Some(ParagraphAlignment::Justified)
                | Some(ParagraphAlignment::Distributed) => box_x_origin + indent_x,
                None => {
                    if max_w.is_finite() && default_h_factor > 0.0 {
                        box_x_origin + indent_x + slack * default_h_factor
                    } else {
                        -line.width * default_h_factor + indent_x
                    }
                }
            };

            // Justified / Distributed spacing stretch across inter-word spaces
            let should_justify = !has_tab
                && slack > 1e-6
                && matches!(
                    para_align,
                    Some(ParagraphAlignment::Distributed)
                        | Some(ParagraphAlignment::Justified)
                )
                && (para_align == Some(ParagraphAlignment::Distributed) || !line.is_paragraph_end);
            let mut extra_per_gap = 0.0;
            if should_justify && line.runs.len() > 1 {
                let gaps = line
                    .runs
                    .iter()
                    .take(line.runs.len().saturating_sub(1))
                    .filter(|r| r.text.ends_with(' ') || r.text == " ")
                    .count();
                if gaps > 0 {
                    extra_per_gap = slack / gaps as f64;
                }
            }

            line.left = effective_x_shift;
            line.right = effective_x_shift + line.width + if extra_per_gap > 0.0 { slack } else { 0.0 };
            line.baseline += y_shift;
            for rule in &mut line.rules {
                rule.x1 += effective_x_shift;
                rule.x2 += effective_x_shift;
                rule.y1 += line.baseline;
                rule.y2 += line.baseline;
                rule.start = Vec3::xy(rule.x1, rule.y1);
                rule.end = Vec3::xy(rule.x2, rule.y2);
            }
            let line_h = line.height;
            let run_count = line.runs.len();
            let mut distributed = 0.0;
            for (r_idx, run) in line.runs.iter_mut().enumerate() {
                // Honor inline \A vertical alignment when run height differs from line height
                let va_offset = if (line_h - run.style.height).abs() > 1e-6 && run.y.abs() <= 1e-9 {
                    if run.style.vertical_alignment.eq_ignore_ascii_case("Top") {
                        line_h - run.style.height
                    } else if run.style.vertical_alignment.eq_ignore_ascii_case("Center") {
                        (line_h - run.style.height) * 0.5
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                run.x += effective_x_shift + distributed;
                run.y += line.baseline + va_offset;
                run.origin = Vec3::xy(run.x, run.y);
                let stretch = if extra_per_gap > 0.0
                    && r_idx + 1 < run_count
                    && (run.text.ends_with(' ') || run.text == " ")
                {
                    extra_per_gap
                } else {
                    0.0
                };
                run.advance += stretch;
                distributed += stretch;
                min_x = min_x.min(run.x);
                max_x = max_x.max(run.x + run.advance);
                min_y = min_y.min(run.y);
                max_y = max_y.max(run.y + run.style.height);
                let thickness = (run.style.height * 0.06).max(0.05);
                if run.style.has_underline() {
                    let ry = run.y - run.style.height * 0.12;
                    line.rules.push(TextRule {
                        start: Vec3::xy(run.x, ry),
                        end: Vec3::xy(run.x + run.advance, ry),
                        x1: run.x,
                        y1: ry,
                        x2: run.x + run.advance,
                        y2: ry,
                        color: run.style.argb,
                        thickness,
                    });
                }
                if run.style.has_overline() {
                    let ry = run.y + run.style.height * 1.08;
                    line.rules.push(TextRule {
                        start: Vec3::xy(run.x, ry),
                        end: Vec3::xy(run.x + run.advance, ry),
                        x1: run.x,
                        y1: ry,
                        x2: run.x + run.advance,
                        y2: ry,
                        color: run.style.argb,
                        thickness,
                    });
                }
                if run.style.has_strikethrough() {
                    let ry = run.y + run.style.height * 0.42;
                    line.rules.push(TextRule {
                        start: Vec3::xy(run.x, ry),
                        end: Vec3::xy(run.x + run.advance, ry),
                        x1: run.x,
                        y1: ry,
                        x2: run.x + run.advance,
                        y2: ry,
                        color: run.style.argb,
                        thickness,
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
        let layout_bounds = if ref_width > 0.0 || total_height > 0.0 {
            Bounds2::new(
                box_x_origin,
                y_shift - total_height,
                box_x_origin + ref_width,
                y_shift,
            )
        } else {
            bounds
        };
        RichTextLayoutResult {
            lines,
            runs: all_runs,
            rules: all_rules,
            bounds,
            layout_bounds,
            diagnostics: doc.diagnostics.clone(),
            total_width,
            total_height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_honors_indents_tabs_tracking_and_distributed_alignment() {
        let base = RichTextStyle {
            height: 2.0,
            ..Default::default()
        };
        let doc = RichText::parse(
            "\\pxl2,i1,t5,r10;A\tB",
            base.clone(),
            &RichTextParseOptions::default(),
        );
        let res = RichTextLayout::layout_aligned(&doc, &ApproximateTextLayoutEngine, 1.0, 0.0, "TopLeft");
        assert!(res.runs.len() >= 2);
        // First line indent = (left_indent 2 + first_line_indent 1) * height 2 = 6.0
        assert!((res.runs[0].x - 6.0).abs() < 1e-6);
        // Tab stop at 5 * height 2 = 10.0 relative to line start -> world x = 6.0 + 10.0 = 16.0
        assert!((res.runs[1].x - 16.0).abs() < 1e-6);

        let dist_doc = RichText::parse(
            r"\pxqd;ONE TWO",
            base.clone(),
            &RichTextParseOptions::default(),
        );
        let dist = RichTextLayout::layout_aligned(&dist_doc, &ApproximateTextLayoutEngine, 1.0, 40.0, "TopLeft");
        assert!(dist.runs.len() >= 2);
        let last = dist.runs.last().unwrap();
        assert!(((last.x + last.advance) - 40.0).abs() < 1e-3);

        let tr_doc = RichText::parse(
            r"\T2.0;AB",
            base,
            &RichTextParseOptions::default(),
        );
        let tr = RichTextLayout::layout_aligned(&tr_doc, &ApproximateTextLayoutEngine, 1.0, 0.0, "TopLeft");
        assert_eq!(tr.runs.len(), 2, "tracking != 1.0 should emit per-character positioned runs");
        assert!(tr.runs[1].x > tr.runs[0].x + tr.runs[0].advance);
    }
}

