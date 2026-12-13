use crate::blocks::{Block, BlockTypeFlags};
use crate::entities::{
    Arc, Circle, Dimension, DimensionType, Line, MText, MTextAttachmentPoint,
    OrdinateDimensionAxis, Point, Solid,
};
use crate::math_helper::MathHelper;
use crate::tables::{
    DimensionStyle, DimensionStyleTextVerticalPlacement, DimensionStyleTolerancesDisplayMethod,
};
use crate::units::LinearUnitType;
use crate::vector2::Vector2;

/// Synthesizes anonymous `*D<n>` dimension block geometry (`netDxf.Entities.DimensionBlock`).
pub struct DimensionBlock;

impl DimensionBlock {
    pub fn build_linear(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_aligned(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_radial(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_diametric(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_angular2_line(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_angular3_point(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_ordinate(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    pub fn build_arc_length(
        dim: &Dimension,
        style: &DimensionStyle,
        block_name: impl Into<String>,
    ) -> Block {
        Self::build(dim, style, block_name)
    }

    /// Builds a complete anonymous dimension block containing defpoints, extension lines,
    /// dimension lines/arcs, styled arrowheads/ticks/dots, center marks, tolerance frames,
    /// and formatted dimension text for all 8 DXF dimension types.
    pub fn build(dim: &Dimension, style: &DimensionStyle, block_name: impl Into<String>) -> Block {
        let mut block = Block::new_unchecked(block_name, false);
        block.flags |= BlockTypeFlags::ANONYMOUS_BLOCK;

        let scale = style.dim_scale_overall.max(f64::EPSILON);
        let arrow_len = style.arrow_size * scale;
        let text_height = (style.text_height * scale).max(f64::EPSILON);
        let ext_offset = style.ext_line_offset * scale;
        let ext_extend = style.ext_line_extend * scale;
        let dim_extend = style.dim_line_extend * scale;

        match dim.dimension_type {
            DimensionType::Linear | DimensionType::Aligned => {
                let p1 = dim.first_reference_point.to_vector2();
                let p2 = dim.second_reference_point.to_vector2();
                let def = dim.definition_point.to_vector2();

                let dir = if dim.dimension_type == DimensionType::Linear {
                    let rad = dim.rotation * MathHelper::DEG_TO_RAD;
                    Vector2::new(rad.cos(), rad.sin())
                } else {
                    let d = Vector2::normalize(p2 - p1);
                    if Vector2::is_nan(d) {
                        Vector2::UNIT_X
                    } else {
                        d
                    }
                };
                let perp = Vector2::perpendicular(dir);

                let d1 = p1 + perp * Vector2::dot_product(def - p1, perp);
                let d2 = p2 + perp * Vector2::dot_product(def - p2, perp);

                Self::add_defpoint(&mut block, p1);
                Self::add_defpoint(&mut block, p2);
                Self::add_defpoint(&mut block, d2);

                if !style.ext_line1_off {
                    Self::add_extension_line(
                        &mut block,
                        p1,
                        d1,
                        ext_offset,
                        ext_extend,
                        &style.ext_line1_linetype,
                        style,
                    );
                }
                if !style.ext_line2_off {
                    Self::add_extension_line(
                        &mut block,
                        p2,
                        d2,
                        ext_offset,
                        ext_extend,
                        &style.ext_line2_linetype,
                        style,
                    );
                }

                let line_dir = Vector2::normalize(d2 - d1);
                let mid = Vector2::mid_point(d1, d2);
                let ext_vec = if Vector2::is_nan(line_dir) {
                    Vector2::ZERO
                } else {
                    line_dir * dim_extend
                };

                // Independently honor dim_line1_off and dim_line2_off
                if !style.dim_line1_off && !style.dim_line2_off {
                    Self::add_dim_line(&mut block, d1 - ext_vec, d2 + ext_vec, style);
                } else if !style.dim_line1_off {
                    Self::add_dim_line(&mut block, d1 - ext_vec, mid, style);
                } else if !style.dim_line2_off {
                    Self::add_dim_line(&mut block, mid, d2 + ext_vec, style);
                }

                if !Vector2::is_nan(line_dir) && arrow_len > 0.0 {
                    if !style.dim_line1_off {
                        Self::add_styled_arrow(
                            &mut block,
                            d1,
                            line_dir,
                            arrow_len,
                            style.dim_arrow1.as_deref(),
                            style,
                        );
                    }
                    if !style.dim_line2_off {
                        Self::add_styled_arrow(
                            &mut block,
                            d2,
                            -line_dir,
                            arrow_len,
                            style.dim_arrow2.as_deref(),
                            style,
                        );
                    }
                }

                let v_offset = match style.text_vertical_placement {
                    DimensionStyleTextVerticalPlacement::Centered => 0.0,
                    DimensionStyleTextVerticalPlacement::Below => {
                        -(style.text_offset * scale + text_height * 0.5)
                    }
                    _ => style.text_offset * scale + text_height * 0.5,
                };
                let text_pos = if dim.text_position_manually_set_flag {
                    dim.text_reference_point
                } else {
                    mid + perp * v_offset
                };
                let text_rot = if style.text_inside_horizontal {
                    0.0
                } else {
                    Vector2::angle(dir) * MathHelper::RAD_TO_DEG
                };
                let text_str = Self::format_measurement(dim, style);
                Self::add_dimension_text(
                    &mut block,
                    &text_str,
                    text_pos,
                    dim.elevation,
                    text_height,
                    text_rot,
                    MTextAttachmentPoint::MiddleCenter,
                    style,
                );
            }
            DimensionType::Radius | DimensionType::Diameter => {
                // In DXF: for Radius, definition_point = center, first_reference_point = circle edge;
                // for Diameter, definition_point and first_reference_point are opposite points on the circle.
                let p_def = dim.definition_point.to_vector2();
                let edge = dim.first_reference_point.to_vector2();
                Self::add_defpoint(&mut block, p_def);
                Self::add_defpoint(&mut block, edge);

                let center = if dim.dimension_type == DimensionType::Diameter {
                    (p_def + edge) * 0.5
                } else {
                    p_def
                };
                let radius = Vector2::distance(center, edge);
                let dir = Vector2::normalize(edge - p_def);
                let start = p_def;

                Self::add_dim_line(&mut block, start, edge, style);

                if !Vector2::is_nan(dir) && arrow_len > 0.0 {
                    Self::add_styled_arrow(
                        &mut block,
                        edge,
                        -dir,
                        arrow_len,
                        style.dim_arrow1.as_deref(),
                        style,
                    );
                    if dim.dimension_type == DimensionType::Diameter {
                        Self::add_styled_arrow(
                            &mut block,
                            start,
                            dir,
                            arrow_len,
                            style.dim_arrow2.as_deref(),
                            style,
                        );
                    }
                }

                // Center mark cross (positive) or full center lines (negative center_mark_size)
                let cm = style.center_mark_size.abs() * scale;
                if cm > 0.0 {
                    Self::add_dim_line(
                        &mut block,
                        Vector2::new(center.x - cm, center.y),
                        Vector2::new(center.x + cm, center.y),
                        style,
                    );
                    Self::add_dim_line(
                        &mut block,
                        Vector2::new(center.x, center.y - cm),
                        Vector2::new(center.x, center.y + cm),
                        style,
                    );
                    if style.center_mark_size < 0.0 && radius > cm * 2.0 {
                        let gap = cm * 1.5;
                        let ext = radius + cm;
                        Self::add_dim_line(
                            &mut block,
                            Vector2::new(center.x + gap, center.y),
                            Vector2::new(center.x + ext, center.y),
                            style,
                        );
                        Self::add_dim_line(
                            &mut block,
                            Vector2::new(center.x - ext, center.y),
                            Vector2::new(center.x - gap, center.y),
                            style,
                        );
                        Self::add_dim_line(
                            &mut block,
                            Vector2::new(center.x, center.y + gap),
                            Vector2::new(center.x, center.y + ext),
                            style,
                        );
                        Self::add_dim_line(
                            &mut block,
                            Vector2::new(center.x, center.y - ext),
                            Vector2::new(center.x, center.y - gap),
                            style,
                        );
                    }
                }

                let text_pos = if dim.text_position_manually_set_flag {
                    dim.text_reference_point
                } else {
                    Vector2::mid_point(start, edge)
                };
                let prefix = if dim.dimension_type == DimensionType::Diameter {
                    "%%c"
                } else {
                    "R"
                };
                let text_str = Self::format_with_prefix(dim, style, prefix, "");
                Self::add_dimension_text(
                    &mut block,
                    &text_str,
                    text_pos,
                    dim.elevation,
                    text_height,
                    0.0,
                    MTextAttachmentPoint::MiddleCenter,
                    style,
                );
            }
            DimensionType::Angular | DimensionType::Angular3Point | DimensionType::ArcLength => {
                let p1 = dim.first_reference_point.to_vector2();
                let p2 = dim.second_reference_point.to_vector2();
                let arc_pt = dim.arc_definition_point.to_vector2();
                let center = if dim.dimension_type == DimensionType::Angular {
                    // 2-line angular: intersect (definition_point -> arc_pt) or fall back to definition_point
                    let def = dim.definition_point.to_vector2();
                    line_intersection_2d(p1, def, p2, arc_pt).unwrap_or(def)
                } else {
                    dim.definition_point.to_vector2()
                };

                Self::add_defpoint(&mut block, center);
                Self::add_defpoint(&mut block, p1);
                Self::add_defpoint(&mut block, p2);
                Self::add_defpoint(&mut block, arc_pt);

                let radius = Vector2::distance(center, arc_pt)
                    .max(Vector2::distance(center, p1) * 0.5)
                    .max(f64::EPSILON);
                let a1 = Vector2::angle(p1 - center);
                let a2 = Vector2::angle(p2 - center);
                let start_deg = MathHelper::normalize_angle(a1 * MathHelper::RAD_TO_DEG);
                let end_deg = MathHelper::normalize_angle(a2 * MathHelper::RAD_TO_DEG);

                let arc_start = center + Vector2::new(a1.cos(), a1.sin()) * radius;
                let arc_end = center + Vector2::new(a2.cos(), a2.sin()) * radius;
                if !style.ext_line1_off {
                    Self::add_extension_line(
                        &mut block,
                        p1,
                        arc_start,
                        ext_offset,
                        ext_extend,
                        &style.ext_line1_linetype,
                        style,
                    );
                }
                if !style.ext_line2_off {
                    Self::add_extension_line(
                        &mut block,
                        p2,
                        arc_end,
                        ext_offset,
                        ext_extend,
                        &style.ext_line2_linetype,
                        style,
                    );
                }
                let mut dim_arc =
                    Arc::new(center.to_vector3(dim.elevation), radius, start_deg, end_deg);
                dim_arc.common.color = style.dim_line_color;
                dim_arc.common.linetype = style.dim_line_linetype.clone();
                dim_arc.common.lineweight = style.dim_line_lineweight;
                block.add_entity(dim_arc);

                if arrow_len > 0.0 {
                    let t1 = Vector2::new(-a1.sin(), a1.cos());
                    let t2 = Vector2::new(a2.sin(), -a2.cos());
                    Self::add_styled_arrow(
                        &mut block,
                        arc_start,
                        t1,
                        arrow_len,
                        style.dim_arrow1.as_deref(),
                        style,
                    );
                    Self::add_styled_arrow(
                        &mut block,
                        arc_end,
                        t2,
                        arrow_len,
                        style.dim_arrow2.as_deref(),
                        style,
                    );
                }

                let sweep = MathHelper::normalize_angle(end_deg - start_deg);
                let mid_rad = (start_deg + sweep * 0.5) * MathHelper::DEG_TO_RAD;
                let text_pos = if dim.text_position_manually_set_flag {
                    dim.text_reference_point
                } else {
                    center
                        + Vector2::new(mid_rad.cos(), mid_rad.sin())
                            * (radius + style.text_offset * scale + text_height * 0.5)
                };
                let text_str = if dim.dimension_type == DimensionType::ArcLength {
                    match style.arc_length_symbol {
                        0 => Self::format_with_prefix(dim, style, "\\U+2312", ""),
                        1 => Self::format_with_prefix(dim, style, "\\U+2312\\P", ""),
                        _ => Self::format_with_prefix(dim, style, "", ""),
                    }
                } else {
                    Self::format_angular_measurement(dim, style)
                };
                Self::add_dimension_text(
                    &mut block,
                    &text_str,
                    text_pos,
                    dim.elevation,
                    text_height,
                    0.0,
                    MTextAttachmentPoint::MiddleCenter,
                    style,
                );
            }
            DimensionType::Ordinate => {
                let origin = dim.definition_point.to_vector2();
                let feature = dim.first_reference_point.to_vector2();
                let leader_end = dim.second_reference_point.to_vector2();
                Self::add_defpoint(&mut block, origin);
                Self::add_defpoint(&mut block, feature);
                Self::add_defpoint(&mut block, leader_end);

                // Orthogonal 2-segment ordinate leader respecting OrdinateDimensionAxis
                let (p_start, dogleg1, dogleg2, text_rot) = match dim.ordinate_axis {
                    OrdinateDimensionAxis::X => {
                        let sy = if leader_end.y >= feature.y { 1.0 } else { -1.0 };
                        let s = Vector2::new(feature.x, feature.y + sy * ext_offset);
                        let mid_y = feature.y + (leader_end.y - feature.y) * 0.6;
                        let k1 = Vector2::new(feature.x, mid_y);
                        let k2 = Vector2::new(leader_end.x, mid_y);
                        (s, k1, k2, 90.0)
                    }
                    OrdinateDimensionAxis::Y => {
                        let sx = if leader_end.x >= feature.x { 1.0 } else { -1.0 };
                        let s = Vector2::new(feature.x + sx * ext_offset, feature.y);
                        let mid_x = feature.x + (leader_end.x - feature.x) * 0.6;
                        let k1 = Vector2::new(mid_x, feature.y);
                        let k2 = Vector2::new(mid_x, leader_end.y);
                        (s, k1, k2, 0.0)
                    }
                };
                for (a, b) in [(p_start, dogleg1), (dogleg1, dogleg2), (dogleg2, leader_end)] {
                    if Vector2::distance(a, b) > 1e-9 {
                        let mut seg = Line::new_2d(a, b);
                        seg.common.color = style.ext_line_color;
                        seg.common.linetype = style.ext_line1_linetype.clone();
                        seg.common.lineweight = style.ext_line_lineweight;
                        block.add_entity(seg);
                    }
                }

                let text_pos = if dim.text_position_manually_set_flag {
                    dim.text_reference_point
                } else {
                    leader_end
                };
                let text_str = Self::format_measurement(dim, style);
                Self::add_dimension_text(
                    &mut block,
                    &text_str,
                    text_pos,
                    dim.elevation,
                    text_height,
                    if style.text_outside_horizontal {
                        0.0
                    } else {
                        text_rot
                    },
                    MTextAttachmentPoint::MiddleLeft,
                    style,
                );
            }
        }

        block
    }

    fn add_defpoint(block: &mut Block, pt: Vector2) {
        let mut p = Point::new(pt.to_vector3(0.0));
        p.common.layer = "Defpoints".to_string();
        block.add_entity(p);
    }

    fn add_dim_line(block: &mut Block, a: Vector2, b: Vector2, style: &DimensionStyle) {
        let mut line = Line::new_2d(a, b);
        line.common.color = style.dim_line_color;
        line.common.linetype = style.dim_line_linetype.clone();
        line.common.lineweight = style.dim_line_lineweight;
        block.add_entity(line);
    }

    fn add_extension_line(
        block: &mut Block,
        origin: Vector2,
        target: Vector2,
        offset: f64,
        extend: f64,
        linetype: &str,
        style: &DimensionStyle,
    ) {
        let d = Vector2::normalize(target - origin);
        if Vector2::is_nan(d) {
            return;
        }
        let start = if style.ext_line_fixed {
            let fixed = style.ext_line_fixed_length.max(0.0) * style.dim_scale_overall.max(f64::EPSILON);
            target - d * fixed
        } else {
            origin + d * offset
        };
        let end = target + d * extend;
        let mut line = Line::new_2d(start, end);
        line.common.color = style.ext_line_color;
        line.common.linetype = linetype.to_string();
        line.common.lineweight = style.ext_line_lineweight;
        block.add_entity(line);
    }

    fn add_styled_arrow(
        block: &mut Block,
        tip: Vector2,
        dir_into_line: Vector2,
        length: f64,
        arrow_name: Option<&str>,
        style: &DimensionStyle,
    ) {
        let name = arrow_name.unwrap_or("").to_ascii_uppercase();
        if style.tick_size_value > 0.0 || name.contains("ARCHTICK") || name.contains("OBLIQUE") {
            let tick = if style.tick_size_value > 0.0 {
                style.tick_size_value * style.dim_scale_overall.max(f64::EPSILON)
            } else {
                length
            };
            let diag = Vector2::normalize(dir_into_line + Vector2::perpendicular(dir_into_line));
            if !Vector2::is_nan(diag) {
                let half = diag * (tick * 0.5);
                Self::add_dim_line(block, tip - half, tip + half, style);
            }
            return;
        }
        if name.contains("DOT") {
            let mut c = Circle::new(tip.to_vector3(0.0), (length * 0.25).max(f64::EPSILON));
            c.common.color = style.dim_line_color;
            block.add_entity(c);
            return;
        }
        let perp = Vector2::perpendicular(dir_into_line);
        let half_w = length / 6.0;
        let base = tip + dir_into_line * length;
        let b1 = base + perp * half_w;
        let b2 = base - perp * half_w;
        if name.contains("OPEN") {
            Self::add_dim_line(block, tip, b1, style);
            Self::add_dim_line(block, tip, b2, style);
        } else {
            let mut arrow = Solid::new(tip, b1, b2, b2);
            arrow.common.color = style.dim_line_color;
            block.add_entity(arrow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_dimension_text(
        block: &mut Block,
        text_str: &str,
        pos: Vector2,
        elevation: f64,
        text_height: f64,
        rotation: f64,
        attachment: MTextAttachmentPoint,
        style: &DimensionStyle,
    ) {
        let mut mtext = MText::new(text_str, pos.to_vector3(elevation), text_height);
        mtext.attachment_point = attachment;
        mtext.style = style.text_style.clone();
        mtext.common.color = style.text_color;
        mtext.rotation = rotation;
        block.add_entity(mtext);

        // Basic tolerance mode draws a rectangular frame around the dimension text
        if style.tolerances.display_method == DimensionStyleTolerancesDisplayMethod::Basic {
            let gap = (style.text_offset.abs() * style.dim_scale_overall.max(f64::EPSILON))
                .max(text_height * 0.25);
            let half_w = (text_str.chars().count().max(2) as f64) * text_height * 0.35 + gap;
            let half_h = text_height * 0.5 + gap;
            let corners = [
                Vector2::new(pos.x - half_w, pos.y - half_h),
                Vector2::new(pos.x + half_w, pos.y - half_h),
                Vector2::new(pos.x + half_w, pos.y + half_h),
                Vector2::new(pos.x - half_w, pos.y + half_h),
            ];
            for i in 0..4 {
                Self::add_dim_line(block, corners[i], corners[(i + 1) % 4], style);
            }
        }
    }

    fn format_with_prefix(
        dim: &Dimension,
        style: &DimensionStyle,
        prefix: &str,
        suffix: &str,
    ) -> String {
        let base = format!("{prefix}{}{suffix}", Self::format_core_value(dim.measurement, style));
        if let Some(ut) = &dim.user_text {
            if !ut.is_empty() {
                if ut == "<>" {
                    return base;
                }
                if ut.contains("<>") {
                    return ut.replace("<>", &base);
                }
                return ut.clone();
            }
        }
        base
    }

    fn format_angular_measurement(dim: &Dimension, style: &DimensionStyle) -> String {
        let raw_prec = if style.angular_precision < 0 {
            style.length_precision
        } else {
            style.angular_precision
        };
        let prec = raw_prec.clamp(0, 8) as usize;
        let mut formatted = format!("{:.prec$}", dim.measurement);
        if style.suppress_angular_leading_zeros && formatted.starts_with("0.") {
            formatted.remove(0);
        }
        if style.decimal_separator != '.' && style.decimal_separator != '\0' {
            formatted = formatted.replace('.', &style.decimal_separator.to_string());
        }
        let base = format!("{formatted}°");
        if let Some(ut) = &dim.user_text {
            if !ut.is_empty() {
                if ut == "<>" {
                    return base;
                }
                if ut.contains("<>") {
                    return ut.replace("<>", &base);
                }
                return ut.clone();
            }
        }
        base
    }

    fn format_core_value(raw_measurement: f64, style: &DimensionStyle) -> String {
        let mut value = raw_measurement * style.dim_scale_linear;
        if style.dim_roundoff > 0.0 {
            value = MathHelper::round_to_nearest(value, style.dim_roundoff);
        }
        let prec = style.length_precision.clamp(0, 8) as usize;
        let formatted = match style.dim_length_units {
            LinearUnitType::Scientific => {
                let mut s = format!("{value:.prec$E}");
                if style.decimal_separator != '.' && style.decimal_separator != '\0' {
                    s = s.replace('.', &style.decimal_separator.to_string());
                }
                s
            }
            LinearUnitType::Engineering => {
                let sign = if value < 0.0 { "-" } else { "" };
                let abs_in = value.abs();
                let feet = (abs_in / 12.0).floor() as i64;
                let inches = abs_in - (feet as f64) * 12.0;
                let mut inch_str = format!("{inches:.prec$}");
                if style.suppress_linear_trailing_zeros && prec > 0 && inch_str.contains('.') {
                    while inch_str.ends_with('0') {
                        inch_str.pop();
                    }
                    if inch_str.ends_with('.') {
                        inch_str.pop();
                    }
                }
                if style.decimal_separator != '.' && style.decimal_separator != '\0' {
                    inch_str = inch_str.replace('.', &style.decimal_separator.to_string());
                }
                if feet == 0 && style.suppress_zero_feet {
                    format!("{sign}{inch_str}\"")
                } else if inches.abs() < 1e-9 && style.suppress_zero_inches {
                    format!("{sign}{feet}'")
                } else {
                    format!("{sign}{feet}'-{inch_str}\"")
                }
            }
            LinearUnitType::Architectural => {
                let sign = if value < 0.0 { "-" } else { "" };
                let denom = 1i64 << prec.min(8);
                let total_ticks = (value.abs() * denom as f64).round() as i64;
                let feet = total_ticks / (12 * denom);
                let rem_ticks = total_ticks % (12 * denom);
                let whole_in = rem_ticks / denom;
                let mut num = rem_ticks % denom;
                let mut den = denom;
                while num > 0 && num % 2 == 0 && den % 2 == 0 {
                    num /= 2;
                    den /= 2;
                }
                let inch_part = if num == 0 {
                    format!("{whole_in}\"")
                } else if whole_in == 0 {
                    format!("{num}/{den}\"")
                } else {
                    format!("{whole_in} {num}/{den}\"")
                };
                if feet == 0 && style.suppress_zero_feet {
                    format!("{sign}{inch_part}")
                } else if rem_ticks == 0 && style.suppress_zero_inches {
                    format!("{sign}{feet}'")
                } else {
                    format!("{sign}{feet}'-{inch_part}")
                }
            }
            LinearUnitType::Fractional => {
                let sign = if value < 0.0 { "-" } else { "" };
                let denom = 1i64 << prec.min(8);
                let total_ticks = (value.abs() * denom as f64).round() as i64;
                let whole = total_ticks / denom;
                let mut num = total_ticks % denom;
                let mut den = denom;
                while num > 0 && num % 2 == 0 && den % 2 == 0 {
                    num /= 2;
                    den /= 2;
                }
                if num == 0 {
                    format!("{sign}{whole}")
                } else if whole == 0 {
                    format!("{sign}{num}/{den}")
                } else {
                    format!("{sign}{whole} {num}/{den}")
                }
            }
            LinearUnitType::Decimal | LinearUnitType::WindowsDesktop => {
                let mut s = format!("{value:.prec$}");
                if style.suppress_linear_trailing_zeros && prec > 0 && s.contains('.') {
                    while s.ends_with('0') {
                        s.pop();
                    }
                    if s.ends_with('.') {
                        s.pop();
                    }
                }
                if style.suppress_linear_leading_zeros && s.starts_with("0.") {
                    s.remove(0);
                }
                if style.decimal_separator != '.' && style.decimal_separator != '\0' {
                    s = s.replace('.', &style.decimal_separator.to_string());
                }
                s
            }
        };

        // Tolerance suffixes
        let tol_prec = style.tolerances.precision.clamp(0, 8) as usize;
        let tol = match style.tolerances.display_method {
            DimensionStyleTolerancesDisplayMethod::Symmetrical => {
                format!(" %%p{:.tol_prec$}", style.tolerances.upper_limit.abs())
            }
            DimensionStyleTolerancesDisplayMethod::Deviation => {
                format!(
                    "{{\\S+{:.tol_prec$}^-{:.tol_prec$};}}",
                    style.tolerances.upper_limit.abs(),
                    style.tolerances.lower_limit.abs()
                )
            }
            DimensionStyleTolerancesDisplayMethod::Limits => {
                let hi = value + style.tolerances.upper_limit.abs();
                let lo = value - style.tolerances.lower_limit.abs();
                return format!(
                    "{}{{\\S{hi:.prec$}^{lo:.prec$};}}{}",
                    style.dim_prefix, style.dim_suffix
                );
            }
            _ => String::new(),
        };

        let alt = if style.alternate_units.enabled {
            let mut av = raw_measurement * style.alternate_units.multiplier;
            if style.alternate_units.roundoff > 0.0 {
                av = MathHelper::round_to_nearest(av, style.alternate_units.roundoff);
            }
            let aprec = style.alternate_units.length_precision.clamp(0, 8) as usize;
            format!(
                " [{}{av:.aprec$}{}]",
                style.alternate_units.prefix, style.alternate_units.suffix
            )
        } else {
            String::new()
        };

        format!("{}{formatted}{tol}{}{alt}", style.dim_prefix, style.dim_suffix)
    }

    pub fn format_measurement(dim: &Dimension, style: &DimensionStyle) -> String {
        Self::format_with_prefix(dim, style, "", "")
    }
}

fn line_intersection_2d(p1: Vector2, p2: Vector2, p3: Vector2, p4: Vector2) -> Option<Vector2> {
    let d1 = p2 - p1;
    let d2 = p4 - p3;
    let denom = d1.x * d2.y - d1.y * d2.x;
    if denom.abs() < 1e-12 {
        return None;
    }
    let diff = p3 - p1;
    let t = (diff.x * d2.y - diff.y * d2.x) / denom;
    Some(p1 + d1 * t)
}
