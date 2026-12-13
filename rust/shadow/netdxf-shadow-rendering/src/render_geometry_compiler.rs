use crate::{
    ITextLayoutEngine, RenderContour, RenderRegion, RenderStrokeGroup, RichTextLayoutResult,
};
use netdxf_shadow::{Bounds2, Vec3};
use netdxf_shadow_geometry::{CadContour, CadGeometry, Curve3, CurveSampler, SamplingOptions};

/// Compiled render geometry data produced from a [`CadGeometry`] (`RenderGeometryCompiler.cs`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderGeometryData {
    pub contours: Vec<RenderContour>,
    pub regions: Vec<RenderRegion>,
    pub strokes: Vec<RenderStrokeGroup>,
    pub bounds: Bounds2,
    pub text_layout: Option<RichTextLayoutResult>,
    pub text_layouts: Vec<Option<RichTextLayoutResult>>,
}

/// Samples analytic [`CadGeometry`] curves, regions, stroke groups, text, and images into
/// bounded render contours (`RenderGeometryCompiler.cs`).
pub struct RenderGeometryCompiler;

impl RenderGeometryCompiler {
    pub const MAXIMUM_ENTITY_POINTS: usize = 4_000_000;

    pub fn compile(
        geometry: &CadGeometry,
        sampling: &SamplingOptions,
        text_engine: &dyn ITextLayoutEngine,
    ) -> RenderGeometryData {
        let mut bounds = Bounds2::EMPTY;
        let mut total_points = 0usize;

        let mut contours =
            compile_contours(&geometry.contours, sampling, &mut bounds, &mut total_points);
        let mut regions = Vec::with_capacity(geometry.regions.len());
        for region in &geometry.regions {
            regions.push(RenderRegion {
                contours: compile_contours(&region.contours, sampling, &mut bounds, &mut total_points),
                fill_rule: region.fill_rule,
                argb: region.argb,
                gradient: region.gradient.clone(),
                is_background_mask: region.argb == Some(netdxf_shadow_geometry::BACKGROUND_MASK_ARGB),
            });
        }
        let mut strokes = Vec::with_capacity(geometry.stroke_groups.len());
        for group in &geometry.stroke_groups {
            strokes.push(RenderStrokeGroup {
                contours: compile_contours(&group.contours, sampling, &mut bounds, &mut total_points),
                argb: group.argb,
            });
        }

        let text_layout = None;
        let mut text_layouts = Vec::with_capacity(geometry.texts.len());
        for text in &geometry.texts {
            if text.height > 0.0 && !text.content.is_empty() {
                let doc = crate::RichText::parse_with_mode(
                    &text.content,
                    crate::RichTextStyle {
                        font: if text.font.is_empty() {
                            "Arial".into()
                        } else {
                            text.font.clone()
                        },
                        font_family: if text.font_family.is_empty() {
                            "Arial".into()
                        } else {
                            text.font_family.clone()
                        },
                        height: text.height,
                        width_factor: text.width_factor.max(1e-3),
                        oblique_degrees: text.oblique_angle,
                        ..Default::default()
                    },
                    &crate::RichTextParseOptions::default(),
                    text.multiline,
                );
                let layout = crate::RichTextLayout::layout_aligned_with_options(
                    &doc,
                    text_engine,
                    text.line_spacing.factor,
                    text.line_spacing.exact,
                    text.width,
                    &text.alignment,
                );
                if !layout.bounds.is_empty() {
                    let b = layout.bounds;
                    for x in [b.min_x, b.max_x] {
                        for y in [b.min_y, b.max_y] {
                            let pt = text.origin + text.x_axis * x + text.y_axis * y;
                            bounds = bounds.include(pt);
                        }
                    }
                }
                text_layouts.push(Some(layout));
            } else {
                text_layouts.push(None);
            }
        }

        // Refine MText background mask and text frame bounds from compiled RichTextLayout.layout_bounds.
        // Strictly gate on explicit background-mask / text-frame tags so arbitrary 4-vertex
        // contours or regions (e.g. tables, leaders, tolerances) are never clobbered.
        if !geometry.texts.is_empty() && geometry.texts.iter().all(|t| t.multiline) {
            let base_t = &geometry.texts[0];
            let has_mask = regions.len() == 1
                && (regions[0].is_background_mask || base_t.has_background_mask)
                && regions[0].contours.len() == 1
                && regions[0].contours[0].closed
                && (regions[0].contours[0].points.len() == 4
                    || regions[0].contours[0].points.len() == 5);
            let has_frame = base_t.has_text_frame
                && contours.len() == 1
                && contours[0].closed
                && (contours[0].points.len() == 4 || contours[0].points.len() == 5);
            if has_mask || has_frame {
                let x_len_sq = base_t.x_axis.length() * base_t.x_axis.length();
                let y_len_sq = base_t.y_axis.length() * base_t.y_axis.length();
                if x_len_sq > 1e-12 && y_len_sq > 1e-12 {
                    let mut min_lx = f64::INFINITY;
                    let mut max_lx = f64::NEG_INFINITY;
                    let mut min_ly = f64::INFINITY;
                    let mut max_ly = f64::NEG_INFINITY;
                    for (t, opt_lay) in geometry.texts.iter().zip(text_layouts.iter()) {
                        let Some(ref lay) = opt_lay else {
                            continue;
                        };
                        let lb = if !lay.layout_bounds.is_empty() {
                            lay.layout_bounds
                        } else {
                            lay.bounds
                        };
                        if lb.is_empty() {
                            continue;
                        }
                        for cx in [lb.min_x, lb.max_x] {
                            for cy in [lb.min_y, lb.max_y] {
                                let wpt = t.origin + t.x_axis * cx + t.y_axis * cy;
                                let rel = wpt - base_t.origin;
                                let lx = Vec3::dot(rel, base_t.x_axis) / x_len_sq;
                                let ly = Vec3::dot(rel, base_t.y_axis) / y_len_sq;
                                min_lx = min_lx.min(lx);
                                max_lx = max_lx.max(lx);
                                min_ly = min_ly.min(ly);
                                max_ly = max_ly.max(ly);
                            }
                        }
                    }
                    if min_lx.is_finite() && max_lx > min_lx && max_ly > min_ly {
                        let scale = base_t.background_border_factor;
                        let margin = if scale.is_finite() && scale >= 1.0 {
                            base_t.height * (scale - 1.0) * 0.5
                        } else {
                            (base_t.height * 0.25).max(1e-3)
                        };
                        let x0 = min_lx - margin;
                        let x1 = max_lx + margin;
                        let y0 = min_ly - margin;
                        let y1 = max_ly + margin;
                        let quad = vec![
                            base_t.origin + base_t.x_axis * x0 + base_t.y_axis * y0,
                            base_t.origin + base_t.x_axis * x1 + base_t.y_axis * y0,
                            base_t.origin + base_t.x_axis * x1 + base_t.y_axis * y1,
                            base_t.origin + base_t.x_axis * x0 + base_t.y_axis * y1,
                        ];
                        for &qp in &quad {
                            bounds = bounds.include(qp);
                        }
                        let quad_contour = RenderContour {
                            points: quad,
                            closed: true,
                        };
                        if has_mask {
                            regions[0].contours = vec![quad_contour.clone()];
                        }
                        if has_frame {
                            contours = vec![quad_contour];
                        }
                    }
                }
            }
        }

        for image in &geometry.images {
            if image.visible {
                for &corner in &image.corners {
                    bounds = bounds.include(corner);
                }
            }
        }

        for &pt in &geometry.points {
            bounds = bounds.include(pt);
        }

        RenderGeometryData {
            contours,
            regions,
            strokes,
            bounds,
            text_layout,
            text_layouts,
        }
    }
}

fn compile_contours(
    source: &[CadContour],
    sampling: &SamplingOptions,
    bounds: &mut Bounds2,
    total_points: &mut usize,
) -> Vec<RenderContour> {
    let mut result = Vec::with_capacity(source.len());
    for contour in source {
        if contour.restart_linetype_at_curves() && contour.curves.len() > 1 {
            for curve in &contour.curves {
                let mut vertices: Vec<Vec3> = Vec::with_capacity(4);
                append_curve_points(curve, sampling, bounds, total_points, &mut vertices);
                if !vertices.is_empty() {
                    result.push(RenderContour {
                        points: vertices,
                        closed: false,
                    });
                }
            }
            continue;
        }
        let mut vertices: Vec<Vec3> = Vec::with_capacity(contour.curves.len().min(1023) + 1);
        for curve in &contour.curves {
            append_curve_points(curve, sampling, bounds, total_points, &mut vertices);
        }
        result.push(RenderContour {
            points: vertices,
            closed: contour.closed,
        });
    }
    result
}

fn append_curve_points(
    curve: &Curve3,
    sampling: &SamplingOptions,
    bounds: &mut Bounds2,
    total_points: &mut usize,
    vertices: &mut Vec<Vec3>,
) {
    match curve {
        Curve3::Line(line) => {
            let skip_first = vertices
                .last()
                .copied()
                .is_some_and(|last| Vec3::distance(last, line.a) < 1e-12);
            if !skip_first && *total_points < RenderGeometryCompiler::MAXIMUM_ENTITY_POINTS {
                *total_points += 1;
                vertices.push(line.a);
                *bounds = bounds.include(line.a);
            }
            if *total_points < RenderGeometryCompiler::MAXIMUM_ENTITY_POINTS {
                *total_points += 1;
                vertices.push(line.b);
                *bounds = bounds.include(line.b);
            }
        }
        other => {
            let sampled = CurveSampler::sample(other, sampling);
            let start_idx = if !sampled.is_empty()
                && vertices
                    .last()
                    .copied()
                    .is_some_and(|last| Vec3::distance(last, sampled[0]) < 1e-12)
            {
                1
            } else {
                0
            };
            for &pt in sampled.iter().skip(start_idx) {
                if *total_points >= RenderGeometryCompiler::MAXIMUM_ENTITY_POINTS {
                    break;
                }
                *total_points += 1;
                vertices.push(pt);
                *bounds = bounds.include(pt);
            }
        }
    }
}
