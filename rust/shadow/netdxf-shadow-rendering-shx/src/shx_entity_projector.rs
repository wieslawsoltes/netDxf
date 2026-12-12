use crate::{ShxExecutionOptions, ShxFont, ShxFontCatalog, ShxGlyphCompiler};
use netdxf_shadow::{Affine3, ObjectId, ShadowSnapshot, Vec3};
use netdxf_shadow_geometry::{
    CadContour, CadFillRule, CadGeometry, CadRegion, CadStrokeGroup, CadTextProjection, Curve3,
    ICacheableEntityProjector, IEntityProjector, LineCurve,
};
use netdxf_shadow_rendering::{
    ITextLayoutEngine, RichText, RichTextLayout, RichTextParseOptions, RichTextStyle,
    TextRunMetrics,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShxProjectionOptions {
    pub fallback_to_ttf: bool,
    pub maximum_cached_glyphs_per_font: usize,
    pub maximum_characters: usize,
    pub maximum_curves: usize,
    pub maximum_glyph_instructions: usize,
}

impl Default for ShxProjectionOptions {
    fn default() -> Self {
        Self {
            fallback_to_ttf: true,
            maximum_cached_glyphs_per_font: 2_048,
            maximum_characters: 16_384,
            maximum_curves: 100_000,
            maximum_glyph_instructions: 100_000,
        }
    }
}

/// Projects `Text`, `MText`, `Attribute`, `AttributeDefinition`, and `Shape` entities whose style
/// references a loaded SHX font into stroked [`CadGeometry`] contours (`ShxEntityProjector.cs`).
#[derive(Debug, Clone, Default)]
pub struct ShxEntityProjector {
    pub catalog: ShxFontCatalog,
    pub options: ShxProjectionOptions,
}

impl ShxEntityProjector {
    pub fn try_project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        self.project(snapshot, entity_id)
    }

    fn resolve_font<'a>(&'a self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<&'a ShxFont> {
        let reader = snapshot.read(entity_id.clone());
        let style = reader.field("Style");
        let font_file = if style.exists() {
            let f = style.field("FontFile").text().to_string();
            if !f.is_empty() {
                f
            } else {
                let f2 = style.field("File").text().to_string();
                if !f2.is_empty() {
                    f2
                } else {
                    style.text().to_string()
                }
            }
        } else {
            String::new()
        };
        if !font_file.is_empty() {
            if let Some(font) = self.catalog.set.resolve(&font_file) {
                return Some(font);
            }
            let base = font_file.rsplit(['/', '\\']).next().unwrap_or(&font_file);
            if let Some(font) = self.catalog.set.resolve(base) {
                return Some(font);
            }
        }
        None
    }
}

impl IEntityProjector for ShxEntityProjector {
    fn project(&self, snapshot: &ShadowSnapshot, entity_id: &ObjectId) -> Option<CadGeometry> {
        let reader = snapshot.read(entity_id.clone());
        let ty = reader.type_name();
        if !matches!(
            ty,
            "Text" | "MText" | "Shape" | "Attribute" | "AttributeDefinition"
        ) {
            return None;
        }

        let Some(font) = self.resolve_font(snapshot, entity_id) else {
            // If no SHX font is loaded for this entity and fallback is allowed, let the next
            // projector handle it (or return empty if no fallback).
            return if self.options.fallback_to_ttf {
                None
            } else {
                Some(CadGeometry::default())
            };
        };

        let position = reader.field("Position").vector(Vec3::ZERO);
        let normal = reader.field("Normal").vector(Vec3::UNIT_Z);
        let basis = Affine3::object_coordinates(if normal.length() > 0.0 {
            normal
        } else {
            Vec3::UNIT_Z
        });
        let rotation = reader.field("Rotation").number(0.0).to_radians();
        let height = reader
            .field("Height")
            .number(reader.field("Size").number(1.0))
            .max(1e-6);
        let width_factor = reader.field("WidthFactor").number(1.0).max(1e-6);
        let oblique = reader
            .field("ObliqueAngle")
            .number(0.0)
            .clamp(-85.0, 85.0)
            .to_radians()
            .tan();
        let units_above = (font.above as f64).max(1.0);
        let scale = height / units_above;
        let exec_opts = ShxExecutionOptions {
            maximum_instructions: self.options.maximum_glyph_instructions.max(1_000),
            maximum_curves: self.options.maximum_curves.max(1_000),
            ..Default::default()
        };

        let frame = Affine3::move_by(position) * basis * Affine3::rotate_z(rotation);
        let mut out_contours = Vec::new();
        let mut out_stroke_groups: Vec<CadStrokeGroup> = Vec::new();
        let mut out_regions: Vec<CadRegion> = Vec::new();
        let mut total_curves = 0usize;
        let max_curves = self.options.maximum_curves.max(1_000);

        let map_pt = |gx: f64, gy: f64, cursor_x: f64, cursor_y: f64| -> Vec3 {
            let lx = (cursor_x + gx * width_factor + gy * oblique) * scale;
            let ly = (cursor_y + gy) * scale;
            frame.point(Vec3::new(lx, ly, 0.0))
        };

        if ty == "Shape" {
            let shape_name = reader.field("Name").text().to_string();
            let shape_code = font
                .symbols
                .values()
                .find(|s| s.name.eq_ignore_ascii_case(&shape_name))
                .map(|s| s.code);
            if let Some(code) = shape_code {
                if let Some(glyph) = ShxGlyphCompiler::compile(font, code, &exec_opts) {
                    let sample_opts = netdxf_shadow_geometry::SamplingOptions {
                        tolerance: 0.05,
                        ..Default::default()
                    };
                    for c in glyph.contours {
                        let mut curves = Vec::new();
                        for cv in c.curves {
                            match cv {
                                Curve3::Line(l) => {
                                    curves.push(Curve3::Line(LineCurve {
                                        a: map_pt(l.a.x, l.a.y, 0.0, 0.0),
                                        b: map_pt(l.b.x, l.b.y, 0.0, 0.0),
                                    }));
                                }
                                other => {
                                    let pts =
                                        netdxf_shadow_geometry::CurveSampler::sample(&other, &sample_opts);
                                    for w in pts.windows(2) {
                                        curves.push(Curve3::Line(LineCurve {
                                            a: map_pt(w[0].x, w[0].y, 0.0, 0.0),
                                            b: map_pt(w[1].x, w[1].y, 0.0, 0.0),
                                        }));
                                    }
                                }
                            }
                        }
                        if !curves.is_empty() {
                            out_contours.push(CadContour {
                                curves,
                                closed: c.closed,
                                restart_linetype_at_curves: false,
                            });
                        }
                    }
                }
            }
        } else {
            // Use CadTextProjection::read_display_source so AttributeDefinition renders Tag and
            // inherits TextStyle WidthFactor / ObliqueAngle / IsBackward / IsUpsideDown.
            let Some(src) = CadTextProjection::read_display_source(snapshot, entity_id) else {
                return Some(CadGeometry::default());
            };
            let cad_text = src.text;
            let text_frame = Affine3 {
                x: cad_text.x_axis,
                y: cad_text.y_axis,
                z: Vec3::cross(cad_text.x_axis, cad_text.y_axis),
                translation: cad_text.origin,
            };
            let base_style = RichTextStyle {
                font_family: cad_text.font_family.clone(),
                height: cad_text.height,
                width_factor: cad_text.width_factor,
                oblique_degrees: cad_text.oblique_angle,
                ..Default::default()
            };
            let parsed = RichText::parse_with_mode(
                &cad_text.content,
                base_style,
                &RichTextParseOptions::default(),
                cad_text.is_mtext,
            );
            let engine = ShxTextMeasureEngine {
                font,
                units_above,
                exec_opts,
            };
            let layout = RichTextLayout::layout_aligned_with_options(
                &parsed,
                &engine,
                cad_text.line_spacing.factor,
                cad_text.line_spacing.exact,
                cad_text.width,
                &cad_text.alignment,
            );

            let sample_opts = netdxf_shadow_geometry::SamplingOptions {
                tolerance: 0.05,
                ..Default::default()
            };
            let mut emitted_chars = 0usize;
            let max_chars = self.options.maximum_characters.max(1);

            for run in &layout.runs {
                let run_scale = run.style.height.max(1e-6) / units_above;
                let run_wf = run.style.width_factor.max(1e-3);
                let run_oblique = run
                    .style
                    .oblique_degrees
                    .clamp(-85.0, 85.0)
                    .to_radians()
                    .tan();
                let mut cursor_x_local = run.x;
                let base_y_local = run.y;
                let mut run_contours: Vec<CadContour> = Vec::new();

                for ch in run.text.chars() {
                    if emitted_chars >= max_chars || total_curves >= max_curves {
                        break;
                    }
                    emitted_chars += 1;
                    if ch == '\r' || ch == '\n' {
                        continue;
                    }
                    let code = if ch == '\u{00A0}' { ' ' as u32 } else { ch as u32 };
                    if let Some(glyph) = ShxGlyphCompiler::compile(font, code, &exec_opts) {
                        let map_glyph = |gx: f64, gy: f64, cx: f64| -> Vec3 {
                            let lx = cx + (gx * run_wf + gy * run_oblique) * run_scale;
                            let ly = base_y_local + gy * run_scale;
                            text_frame.point(Vec3::new(lx, ly, 0.0))
                        };
                        for c in glyph.contours {
                            let mut curves = Vec::with_capacity(c.curves.len());
                            for cv in c.curves {
                                if total_curves >= max_curves {
                                    break;
                                }
                                match cv {
                                    Curve3::Line(l) => {
                                        curves.push(Curve3::Line(LineCurve {
                                            a: map_glyph(l.a.x, l.a.y, cursor_x_local),
                                            b: map_glyph(l.b.x, l.b.y, cursor_x_local),
                                        }));
                                        total_curves += 1;
                                    }
                                    other => {
                                        let pts = netdxf_shadow_geometry::CurveSampler::sample(
                                            &other,
                                            &sample_opts,
                                        );
                                        for w in pts.windows(2) {
                                            if total_curves >= max_curves {
                                                break;
                                            }
                                            curves.push(Curve3::Line(LineCurve {
                                                a: map_glyph(w[0].x, w[0].y, cursor_x_local),
                                                b: map_glyph(w[1].x, w[1].y, cursor_x_local),
                                            }));
                                            total_curves += 1;
                                        }
                                    }
                                }
                            }
                            if !curves.is_empty() {
                                run_contours.push(CadContour {
                                    curves,
                                    closed: c.closed,
                                    restart_linetype_at_curves: false,
                                });
                            }
                        }
                        let adv = if glyph.advance.abs() > 1e-6 {
                            glyph.advance
                        } else if !glyph.bounds.is_empty() {
                            glyph.bounds.width()
                        } else {
                            units_above * 0.6
                        };
                        cursor_x_local += adv * run_scale * run_wf;
                    } else {
                        cursor_x_local += units_above * 0.6 * run_scale * run_wf;
                    }
                }

                if !run_contours.is_empty() {
                    if let Some(argb) = run.style.argb {
                        out_stroke_groups.push(CadStrokeGroup {
                            contours: run_contours,
                            argb: Some(argb),
                        });
                    } else {
                        out_contours.extend(run_contours);
                    }
                }
            }

            // Emit underline / overline / strikethrough / stacked-fraction bar rules as filled quads
            for rule in &layout.rules {
                if total_curves + 4 > max_curves {
                    break;
                }
                let a = Vec3::xy(rule.x1, rule.y1);
                let b = Vec3::xy(rule.x2, rule.y2);
                let d = b - a;
                let len = d.length();
                if len <= 1e-9 {
                    continue;
                }
                let half_t = (rule.thickness.max(1e-4)) * 0.5;
                let n = Vec3::xy(-d.y / len, d.x / len) * half_t;
                let p0 = text_frame.point(a + n);
                let p1 = text_frame.point(b + n);
                let p2 = text_frame.point(b - n);
                let p3 = text_frame.point(a - n);
                total_curves += 4;
                out_regions.push(CadRegion {
                    contours: vec![CadContour {
                        curves: vec![
                            Curve3::Line(LineCurve { a: p0, b: p1 }),
                            Curve3::Line(LineCurve { a: p1, b: p2 }),
                            Curve3::Line(LineCurve { a: p2, b: p3 }),
                            Curve3::Line(LineCurve { a: p3, b: p0 }),
                        ],
                        closed: true,
                        restart_linetype_at_curves: false,
                    }],
                    fill_rule: CadFillRule::EvenOdd,
                    argb: rule.color,
                    gradient: None,
                });
            }
        }

        Some(CadGeometry {
            contours: out_contours,
            regions: out_regions,
            stroke_groups: out_stroke_groups,
            ..Default::default()
        })
    }
}

struct ShxTextMeasureEngine<'a> {
    font: &'a ShxFont,
    units_above: f64,
    exec_opts: ShxExecutionOptions,
}

impl<'a> ITextLayoutEngine for ShxTextMeasureEngine<'a> {
    fn engine_id(&self) -> &'static str {
        "shx"
    }

    fn measure_run(&self, text: &str, style: &RichTextStyle) -> TextRunMetrics {
        let scale = style.height.max(1e-6) / self.units_above;
        let wf = style.width_factor.max(1e-3);
        let mut width = 0.0;
        for ch in text.chars() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            let code = if ch == '\u{00A0}' { ' ' as u32 } else { ch as u32 };
            let adv = if let Some(glyph) = ShxGlyphCompiler::compile(self.font, code, &self.exec_opts)
            {
                if glyph.advance.abs() > 1e-6 {
                    glyph.advance
                } else if !glyph.bounds.is_empty() {
                    glyph.bounds.width()
                } else {
                    self.units_above * 0.6
                }
            } else {
                self.units_above * 0.6
            };
            width += adv * scale * wf;
        }
        TextRunMetrics {
            width,
            ascent: style.height,
            descent: (self.font.below as f64).max(0.0) * scale,
        }
    }
}

impl ICacheableEntityProjector for ShxEntityProjector {
    fn projector_key(&self) -> &str {
        "shx"
    }

    fn revision(&self) -> i64 {
        self.catalog.set.revision
    }
}
