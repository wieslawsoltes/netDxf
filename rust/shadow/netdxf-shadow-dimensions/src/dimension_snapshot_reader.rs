use crate::DimensionProjectionOptions;
use netdxf::entities::{
    Dimension, DimensionType, MTextAttachmentPoint, MTextLineSpacingStyle, OrdinateDimensionAxis,
};
use netdxf::tables::{
    DimensionStyle, DimensionStyleFitOptions, DimensionStyleFitTextMove, DimensionStyleOverride,
    DimensionStyleOverrideType, DimensionStyleOverrideValue, DimensionStyleTextHorizontalPlacement,
    DimensionStyleTextVerticalPlacement, DimensionStyleTolerancesDisplayMethod,
    DimensionStyleTolerancesVerticalPlacement,
};
use netdxf::units::{AngleUnitType, LinearUnitType};
use netdxf::{AciColor, Lineweight, Vector2, Vector3};
use netdxf_shadow::{ShadowReader, ShadowSnapshot, Vec3};

/// Rehydrates a native [`netdxf::entities::Dimension`] and [`netdxf::tables::DimensionStyle`]
/// from a detached [`ShadowSnapshot`] entity node (mirroring `DimensionSnapshotReader.cs`).
pub struct DimensionSnapshotReader;

impl DimensionSnapshotReader {
    /// Returns `true` if `type_name` is a supported DXF dimension entity type.
    pub fn is_dimension_type(type_name: &str) -> bool {
        matches!(
            type_name,
            "LinearDimension"
                | "AlignedDimension"
                | "RadialDimension"
                | "DiametricDimension"
                | "Angular2LineDimension"
                | "Angular3PointDimension"
                | "OrdinateDimension"
                | "ArcLengthDimension"
                | "Dimension"
        )
    }

    /// Reads a dimension entity and its effective style (with `StyleOverrides` applied) from `snapshot`.
    pub fn read(
        snapshot: &ShadowSnapshot,
        entity: &ShadowReader<'_>,
        options: &DimensionProjectionOptions,
    ) -> Option<(Dimension, DimensionStyle)> {
        let ty = entity.type_name();
        if !Self::is_dimension_type(ty) {
            return None;
        }

        let mut style = Self::read_style(snapshot, entity);

        let p1 = to_v2(entity.field("FirstReferencePoint").vector(Vec3::ZERO));
        let p2 = to_v2(entity.field("SecondReferencePoint").vector(Vec3::ZERO));
        let def = to_v2(entity.field("DefinitionPoint").vector(Vec3::ZERO));
        let offset = entity.field("Offset").number(1.0);
        let rotation = entity.field("Rotation").number(0.0);

        let explicit_def = entity.field("DefinitionPoint").exists();
        let mut dim = match ty {
            "LinearDimension" => Dimension::linear(p1, p2, offset, rotation),
            "AlignedDimension" => Dimension::aligned(p1, p2, offset),
            "RadialDimension" => {
                let center = to_v2(entity.field("CenterPoint").vector(Vec3::ZERO));
                let reference =
                    to_v2(entity.field("ReferencePoint").vector(Vec3::new(1.0, 0.0, 0.0)));
                Dimension::radial(center, reference)
            }
            "DiametricDimension" => {
                let center = to_v2(entity.field("CenterPoint").vector(Vec3::ZERO));
                let reference =
                    to_v2(entity.field("ReferencePoint").vector(Vec3::new(1.0, 0.0, 0.0)));
                Dimension::diametric(center, reference)
            }
            "Angular2LineDimension" => {
                let mut d = Dimension::linear(p1, p2, offset, 0.0);
                d.dimension_type = DimensionType::Angular;
                d.first_reference_point = to_v3(entity.field("StartFirstLine").vector(Vec3::ZERO));
                d.second_reference_point =
                    to_v3(entity.field("EndFirstLine").vector(Vec3::new(1.0, 0.0, 0.0)));
                d.arc_definition_point = to_v3(entity.field("StartSecondLine").vector(Vec3::ZERO));
                d.definition_point =
                    to_v3(entity.field("EndSecondLine").vector(Vec3::new(0.0, 1.0, 0.0)));
                d
            }
            "Angular3PointDimension" => {
                let mut d = Dimension::linear(p1, p2, offset, 0.0);
                d.dimension_type = DimensionType::Angular3Point;
                d.definition_point = to_v3(entity.field("CenterPoint").vector(Vec3::ZERO));
                d.first_reference_point =
                    to_v3(entity.field("StartPoint").vector(Vec3::new(1.0, 0.0, 0.0)));
                d.second_reference_point =
                    to_v3(entity.field("EndPoint").vector(Vec3::new(0.0, 1.0, 0.0)));
                d
            }
            "OrdinateDimension" => {
                let mut d = Dimension::linear(p1, p2, offset, 0.0);
                d.dimension_type = DimensionType::Ordinate;
                d.first_reference_point = to_v3(entity.field("FeaturePoint").vector(Vec3::ZERO));
                d.second_reference_point =
                    to_v3(entity.field("LeaderEndPoint").vector(Vec3::new(1.0, 1.0, 0.0)));
                d
            }
            "ArcLengthDimension" => {
                let mut d = Dimension::linear(p1, p2, offset, 0.0);
                d.dimension_type = DimensionType::ArcLength;
                d.first_reference_point = Vector3::new(p1.x, p1.y, 0.0);
                d.second_reference_point = Vector3::new(p2.x, p2.y, 0.0);
                d.definition_point = Vector3::new(def.x, def.y, 0.0);
                d
            }
            _ => {
                let dim_type_field = entity.field("DimensionType");
                let dim_type_str = dim_type_field.text();
                let dim_type = match dim_type_str {
                    "Aligned" => DimensionType::Aligned,
                    "Angular" => DimensionType::Angular,
                    "Diameter" => DimensionType::Diameter,
                    "Radius" => DimensionType::Radius,
                    "Angular3Point" => DimensionType::Angular3Point,
                    "Ordinate" => DimensionType::Ordinate,
                    "ArcLength" => DimensionType::ArcLength,
                    _ => DimensionType::Linear,
                };
                let mut d = Dimension::linear(p1, p2, offset, rotation);
                d.dimension_type = dim_type;
                d.first_reference_point =
                    to_v3(entity.field("FirstReferencePoint").vector(Vec3::ZERO));
                d.second_reference_point =
                    to_v3(entity.field("SecondReferencePoint").vector(Vec3::ZERO));
                d.definition_point = to_v3(entity.field("DefinitionPoint").vector(Vec3::ZERO));
                if entity.field("ArcDefinitionPoint").exists() {
                    d.arc_definition_point =
                        to_v3(entity.field("ArcDefinitionPoint").vector(Vec3::ZERO));
                }
                if entity.field("ObliqueAngle").exists() {
                    d.oblique_angle = entity.field("ObliqueAngle").number(0.0);
                }
                if entity.field("Measurement").exists() {
                    d.measurement = entity.field("Measurement").number(0.0);
                }
                d
            }
        };

        if entity.field("SecondArcDefinitionPoint").exists() {
            dim.second_arc_definition_point =
                to_v3(entity.field("SecondArcDefinitionPoint").vector(Vec3::ZERO));
        }
        if entity.field("HorizontalDirection").exists() {
            dim.horizontal_direction = entity.field("HorizontalDirection").number(0.0);
        }
        if entity.field("IsPartial").exists() {
            dim.is_partial = entity.field("IsPartial").boolean(false);
        }
        if entity.field("ArcStartParameter").exists() {
            dim.arc_start_parameter = entity.field("ArcStartParameter").number(0.0);
        }
        if entity.field("ArcEndParameter").exists() {
            dim.arc_end_parameter = entity.field("ArcEndParameter").number(0.0);
        }
        if entity.field("HasLeader").exists() {
            dim.has_leader = entity.field("HasLeader").boolean(false);
        }
        if entity.field("LeaderPoint1").exists() {
            dim.leader_point1 = Some(to_v3(entity.field("LeaderPoint1").vector(Vec3::ZERO)));
        }
        if entity.field("LeaderPoint2").exists() {
            dim.leader_point2 = Some(to_v3(entity.field("LeaderPoint2").vector(Vec3::ZERO)));
        }
        if entity.field("LeaderLength").exists() {
            dim.leader_length = entity.field("LeaderLength").number(0.0);
        }
        if entity.field("OrdinateAxis").exists() {
            let axis_f = entity.field("OrdinateAxis");
            let axis_txt = axis_f.text();
            dim.ordinate_axis = if axis_txt.eq_ignore_ascii_case("Y") {
                OrdinateDimensionAxis::Y
            } else {
                OrdinateDimensionAxis::X
            };
        }
        if entity.field("TextPositionManuallySet").exists() {
            dim.text_position_manually_set_flag =
                entity.field("TextPositionManuallySet").boolean(false);
        }
        if entity.field("AttachmentPoint").exists() {
            dim.attachment_point = parse_attachment_point(entity.field("AttachmentPoint").text());
        }
        if entity.field("LineSpacingStyle").exists() {
            dim.line_spacing_style =
                if entity.field("LineSpacingStyle").text().eq_ignore_ascii_case("Exact") {
                    MTextLineSpacingStyle::Exact
                } else {
                    MTextLineSpacingStyle::AtLeast
                };
        }
        if entity.field("LineSpacingFactor").exists() {
            let f = entity.field("LineSpacingFactor").number(1.0);
            if f.is_finite() && f > 0.0 {
                dim.line_spacing_factor = f;
            }
        }
        if entity.field("Elevation").exists() {
            dim.elevation = entity.field("Elevation").number(0.0);
        }
        if entity.field("Normal").exists() {
            let n = entity.field("Normal").vector(Vec3::UNIT_Z);
            if n.is_finite() && n.length() > 0.0 {
                dim.common.normal = to_v3(n.normalized());
            }
        }
        if entity.field("TextRotation").exists() {
            dim.text_rotation = entity.field("TextRotation").number(0.0);
        }
        if entity.field("UserText").exists() {
            let user_text = entity.field("UserText").text().to_string();
            if user_text.len() <= options.maximum_text_length {
                dim.user_text = Some(user_text);
            }
        }
        if entity.field("TextReferencePoint").exists() {
            dim.text_reference_point = to_v2(entity.field("TextReferencePoint").vector(Vec3::ZERO));
        }

        // Rehydrate per-dimension StyleOverrides onto both `dim.style_overrides_list` and `style`
        Self::apply_style_overrides(entity, &mut dim, &mut style);

        if !explicit_def {
            dim.update();
        }
        Some((dim, style))
    }

    fn read_style(snapshot: &ShadowSnapshot, entity: &ShadowReader<'_>) -> DimensionStyle {
        let mut style = DimensionStyle::default();
        let s_field = entity.field("Style");
        let style_lookup_id = if s_field.exists() && s_field.id().is_none() {
            let name = s_field.text();
            if !name.is_empty() {
                Some(netdxf_shadow::ObjectId::new(format!("O:DimensionStyle:{name}")))
            } else {
                None
            }
        } else {
            None
        };
        let resolved_by_name = style_lookup_id.map(|id| snapshot.read(id));
        let s = if let Some(ref r) = resolved_by_name {
            if r.exists() { r } else { &s_field }
        } else {
            &s_field
        };
        if s.exists() {
            if s.field("DimScaleOverall").exists() {
                let v = s.field("DimScaleOverall").number(1.0);
                if v > 0.0 && v.is_finite() {
                    style.dim_scale_overall = v;
                }
            }
            if s.field("ArrowSize").exists() {
                let v = s.field("ArrowSize").number(style.arrow_size);
                if v >= 0.0 && v.is_finite() {
                    style.arrow_size = v;
                }
            }
            if s.field("TickSize").exists() {
                let v = s.field("TickSize").number(0.0);
                if v >= 0.0 && v.is_finite() {
                    style.tick_size_value = v;
                }
            }
            if s.field("DimArrow1").exists() {
                let txt = s.field("DimArrow1").text().to_string();
                if !txt.is_empty() {
                    style.dim_arrow1 = Some(txt);
                }
            }
            if s.field("DimArrow2").exists() {
                let txt = s.field("DimArrow2").text().to_string();
                if !txt.is_empty() {
                    style.dim_arrow2 = Some(txt);
                }
            }
            if s.field("LeaderArrow").exists() {
                let txt = s.field("LeaderArrow").text().to_string();
                if !txt.is_empty() {
                    style.leader_arrow = Some(txt);
                }
            }
            if s.field("TextStyle").exists() {
                let txt = s.field("TextStyle").text().to_string();
                if !txt.is_empty() {
                    style.text_style = txt;
                }
            }
            if s.field("TextHeight").exists() {
                let v = s.field("TextHeight").number(style.text_height);
                if v > 0.0 && v.is_finite() {
                    style.text_height = v;
                }
            }
            if s.field("TextOffset").exists() {
                let v = s.field("TextOffset").number(style.text_offset);
                if v.is_finite() {
                    style.text_offset = v;
                }
            }
            if s.field("TextVerticalPlacement").exists() {
                style.text_vertical_placement =
                    parse_text_v_placement(s.field("TextVerticalPlacement").text());
            }
            if s.field("TextHorizontalPlacement").exists() {
                style.text_horizontal_placement =
                    parse_text_h_placement(s.field("TextHorizontalPlacement").text());
            }
            if s.field("TextInsideHorizontal").exists() {
                style.text_inside_horizontal = s.field("TextInsideHorizontal").boolean(true);
            }
            if s.field("TextOutsideHorizontal").exists() {
                style.text_outside_horizontal = s.field("TextOutsideHorizontal").boolean(true);
            }
            if s.field("ExtLineOffset").exists() {
                style.ext_line_offset = s.field("ExtLineOffset").number(style.ext_line_offset);
            }
            if s.field("ExtLineExtend").exists() {
                style.ext_line_extend = s.field("ExtLineExtend").number(style.ext_line_extend);
            }
            if s.field("DimLineExtend").exists() {
                style.dim_line_extend = s.field("DimLineExtend").number(style.dim_line_extend);
            }
            if s.field("ExtLine1Off").exists() {
                style.ext_line1_off = s.field("ExtLine1Off").boolean(false);
            }
            if s.field("ExtLine2Off").exists() {
                style.ext_line2_off = s.field("ExtLine2Off").boolean(false);
            }
            if s.field("DimLine1Off").exists() {
                style.dim_line1_off = s.field("DimLine1Off").boolean(false);
            }
            if s.field("DimLine2Off").exists() {
                style.dim_line2_off = s.field("DimLine2Off").boolean(false);
            }
            if s.field("ExtLineFixed").exists() {
                style.ext_line_fixed = s.field("ExtLineFixed").boolean(false);
            }
            if s.field("ExtLineFixedLength").exists() {
                style.ext_line_fixed_length = s.field("ExtLineFixedLength").number(1.0);
            }
            if let Some(c) = read_aci_color(&s.field("DimLineColor")) {
                style.dim_line_color = c;
            }
            if let Some(c) = read_aci_color(&s.field("ExtLineColor")) {
                style.ext_line_color = c;
            }
            if let Some(c) = read_aci_color(&s.field("TextColor")) {
                style.text_color = c;
            }
            if let Some(c) = read_aci_color(&s.field("TextFillColor")) {
                style.text_fill_color = Some(c);
            }
            if s.field("DimLineLineweight").exists() {
                if let Some(lw) =
                    Lineweight::from_i16(s.field("DimLineLineweight").number(-2.0).round() as i16)
                {
                    style.dim_line_lineweight = lw;
                }
            }
            if s.field("ExtLineLineweight").exists() {
                if let Some(lw) =
                    Lineweight::from_i16(s.field("ExtLineLineweight").number(-2.0).round() as i16)
                {
                    style.ext_line_lineweight = lw;
                }
            }
            if s.field("DimLineLinetype").exists() {
                let f = s.field("DimLineLinetype");
                let t = f.text();
                if !t.is_empty() {
                    style.dim_line_linetype = t.to_string();
                }
            }
            if s.field("ExtLine1Linetype").exists() {
                let f = s.field("ExtLine1Linetype");
                let t = f.text();
                if !t.is_empty() {
                    style.ext_line1_linetype = t.to_string();
                }
            }
            if s.field("ExtLine2Linetype").exists() {
                let f = s.field("ExtLine2Linetype");
                let t = f.text();
                if !t.is_empty() {
                    style.ext_line2_linetype = t.to_string();
                }
            }
            if s.field("LengthPrecision").exists() {
                style.length_precision = s.field("LengthPrecision").number(4.0).round() as i16;
            }
            if s.field("AngularPrecision").exists() {
                style.angular_precision = s.field("AngularPrecision").number(0.0).round() as i16;
            }
            if s.field("DimScaleLinear").exists() {
                let v = s.field("DimScaleLinear").number(1.0);
                if v > 0.0 && v.is_finite() {
                    style.dim_scale_linear = v;
                }
            }
            if s.field("DimPrefix").exists() {
                style.dim_prefix = s.field("DimPrefix").text().to_string();
            }
            if s.field("DimSuffix").exists() {
                style.dim_suffix = s.field("DimSuffix").text().to_string();
            }
            if s.field("DecimalSeparator").exists() {
                if let Some(ch) = s.field("DecimalSeparator").text().chars().next() {
                    style.decimal_separator = ch;
                }
            }
            if s.field("DimLengthUnits").exists() {
                style.dim_length_units = parse_linear_units(s.field("DimLengthUnits").text());
            }
            if s.field("DimAngularUnits").exists() {
                style.dim_angular_units = parse_angle_units(s.field("DimAngularUnits").text());
            }
            if s.field("SuppressLinearLeadingZeros").exists() {
                style.suppress_linear_leading_zeros =
                    s.field("SuppressLinearLeadingZeros").boolean(false);
            }
            if s.field("SuppressLinearTrailingZeros").exists() {
                style.suppress_linear_trailing_zeros =
                    s.field("SuppressLinearTrailingZeros").boolean(false);
            }
            if s.field("SuppressAngularLeadingZeros").exists() {
                style.suppress_angular_leading_zeros =
                    s.field("SuppressAngularLeadingZeros").boolean(false);
            }
            if s.field("SuppressAngularTrailingZeros").exists() {
                style.suppress_angular_trailing_zeros =
                    s.field("SuppressAngularTrailingZeros").boolean(false);
            }
            if s.field("SuppressZeroFeet").exists() {
                style.suppress_zero_feet = s.field("SuppressZeroFeet").boolean(true);
            }
            if s.field("SuppressZeroInches").exists() {
                style.suppress_zero_inches = s.field("SuppressZeroInches").boolean(true);
            }
            if s.field("DimRoundoff").exists() {
                style.dim_roundoff = s.field("DimRoundoff").number(0.0);
            }
            if s.field("CenterMarkSize").exists() {
                style.center_mark_size = s.field("CenterMarkSize").number(style.center_mark_size);
            }
            if s.field("ArcLengthSymbol").exists() {
                style.arc_length_symbol = s.field("ArcLengthSymbol").number(0.0).round() as i16;
            }
            if s.field("FitDimLineForce").exists() {
                style.fit_dim_line_force = s.field("FitDimLineForce").boolean(false);
            }
            if s.field("FitDimLineInside").exists() {
                style.fit_dim_line_inside = s.field("FitDimLineInside").boolean(false);
            }
            if s.field("FitTextInside").exists() {
                style.fit_text_inside = s.field("FitTextInside").boolean(false);
            }
            if s.field("FitOptions").exists() {
                style.fit_options = parse_fit_options(s.field("FitOptions").text());
            }
            if s.field("FitTextMove").exists() {
                style.fit_text_move = parse_fit_text_move(s.field("FitTextMove").text());
            }
            let tol = s.field("Tolerances");
            if tol.exists() {
                if tol.field("DisplayMethod").exists() {
                    style.tolerances.display_method =
                        parse_tol_display(tol.field("DisplayMethod").text());
                }
                if tol.field("Precision").exists() {
                    style.tolerances.precision = tol.field("Precision").number(4.0).round() as i16;
                }
                if tol.field("UpperLimit").exists() {
                    style.tolerances.upper_limit = tol.field("UpperLimit").number(0.0);
                }
                if tol.field("LowerLimit").exists() {
                    style.tolerances.lower_limit = tol.field("LowerLimit").number(0.0);
                }
                if tol.field("VerticalPlacement").exists() {
                    style.tolerances.vertical_placement =
                        parse_tol_v_placement(tol.field("VerticalPlacement").text());
                }
                if tol.field("SuppressLinearLeadingZeros").exists() {
                    style.tolerances.suppress_linear_leading_zeros =
                        tol.field("SuppressLinearLeadingZeros").boolean(false);
                }
                if tol.field("SuppressLinearTrailingZeros").exists() {
                    style.tolerances.suppress_linear_trailing_zeros =
                        tol.field("SuppressLinearTrailingZeros").boolean(false);
                }
                if tol.field("SuppressZeroFeet").exists() {
                    style.tolerances.suppress_zero_feet =
                        tol.field("SuppressZeroFeet").boolean(true);
                }
                if tol.field("SuppressZeroInches").exists() {
                    style.tolerances.suppress_zero_inches =
                        tol.field("SuppressZeroInches").boolean(true);
                }
                if tol.field("AlternatePrecision").exists() {
                    style.tolerances.alternate_precision =
                        tol.field("AlternatePrecision").number(2.0).round() as i16;
                }
            }
            let alt = s.field("AlternateUnits");
            if alt.exists() {
                if alt.field("Enabled").exists() {
                    style.alternate_units.enabled = alt.field("Enabled").boolean(false);
                }
                if alt.field("LengthUnits").exists() {
                    style.alternate_units.length_units =
                        parse_linear_units(alt.field("LengthUnits").text());
                }
                if alt.field("StackedUnits").exists() {
                    style.alternate_units.stacked_units = alt.field("StackedUnits").boolean(false);
                }
                if alt.field("LengthPrecision").exists() {
                    style.alternate_units.length_precision =
                        alt.field("LengthPrecision").number(2.0).round() as i16;
                }
                if alt.field("Multiplier").exists() {
                    let m = alt.field("Multiplier").number(25.4);
                    if m > 0.0 && m.is_finite() {
                        style.alternate_units.multiplier = m;
                    }
                }
                if alt.field("Roundoff").exists() {
                    style.alternate_units.roundoff = alt.field("Roundoff").number(0.0);
                }
                if alt.field("Prefix").exists() {
                    style.alternate_units.prefix = alt.field("Prefix").text().to_string();
                }
                if alt.field("Suffix").exists() {
                    style.alternate_units.suffix = alt.field("Suffix").text().to_string();
                }
                if alt.field("SuppressLinearLeadingZeros").exists() {
                    style.alternate_units.suppress_linear_leading_zeros =
                        alt.field("SuppressLinearLeadingZeros").boolean(false);
                }
                if alt.field("SuppressLinearTrailingZeros").exists() {
                    style.alternate_units.suppress_linear_trailing_zeros =
                        alt.field("SuppressLinearTrailingZeros").boolean(false);
                }
                if alt.field("SuppressZeroFeet").exists() {
                    style.alternate_units.suppress_zero_feet =
                        alt.field("SuppressZeroFeet").boolean(true);
                }
                if alt.field("SuppressZeroInches").exists() {
                    style.alternate_units.suppress_zero_inches =
                        alt.field("SuppressZeroInches").boolean(true);
                }
                if alt.field("SubUnitFactor").exists() {
                    style.alternate_units.sub_unit_factor =
                        alt.field("SubUnitFactor").number(100.0);
                }
                if alt.field("SubUnitSuffix").exists() {
                    style.alternate_units.sub_unit_suffix =
                        alt.field("SubUnitSuffix").text().to_string();
                }
            }
        }
        style
    }

    fn apply_style_overrides(
        entity: &ShadowReader<'_>,
        dim: &mut Dimension,
        style: &mut DimensionStyle,
    ) {
        let overrides = entity.field("StyleOverrides").items();
        for ov in overrides {
            let ty_f = ov.field("Type");
            let ty_str = ty_f.text();
            let val = ov.field("Value");
            match ty_str {
                "DimScaleOverall" => {
                    let v = val.number(style.dim_scale_overall);
                    if v > 0.0 && v.is_finite() {
                        style.dim_scale_overall = v;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::DimScaleOverall,
                            DimensionStyleOverrideValue::Float64(v),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "ArrowSize" => {
                    let v = val.number(style.arrow_size);
                    if v >= 0.0 && v.is_finite() {
                        style.arrow_size = v;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::ArrowSize,
                            DimensionStyleOverrideValue::Float64(v),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "TickSize" => {
                    let v = val.number(style.tick_size_value);
                    if v >= 0.0 && v.is_finite() {
                        style.tick_size_value = v;
                    }
                }
                "TextHeight" => {
                    let v = val.number(style.text_height);
                    if v > 0.0 && v.is_finite() {
                        style.text_height = v;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::TextHeight,
                            DimensionStyleOverrideValue::Float64(v),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "TextOffset" => {
                    let v = val.number(style.text_offset);
                    if v.is_finite() {
                        style.text_offset = v;
                    }
                }
                "ExtLineOffset" => {
                    let v = val.number(style.ext_line_offset);
                    if v >= 0.0 && v.is_finite() {
                        style.ext_line_offset = v;
                    }
                }
                "ExtLineExtend" => {
                    let v = val.number(style.ext_line_extend);
                    if v >= 0.0 && v.is_finite() {
                        style.ext_line_extend = v;
                    }
                }
                "DimLineExtend" => {
                    let v = val.number(style.dim_line_extend);
                    if v >= 0.0 && v.is_finite() {
                        style.dim_line_extend = v;
                    }
                }
                "DimLine1Off" => style.dim_line1_off = val.boolean(style.dim_line1_off),
                "DimLine2Off" => style.dim_line2_off = val.boolean(style.dim_line2_off),
                "ExtLine1Off" => style.ext_line1_off = val.boolean(style.ext_line1_off),
                "ExtLine2Off" => style.ext_line2_off = val.boolean(style.ext_line2_off),
                "DimLineColor" => {
                    if let Some(c) = read_aci_color(&val) {
                        style.dim_line_color = c;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::DimLineColor,
                            DimensionStyleOverrideValue::Color(c),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "ExtLineColor" => {
                    if let Some(c) = read_aci_color(&val) {
                        style.ext_line_color = c;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::ExtLineColor,
                            DimensionStyleOverrideValue::Color(c),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "TextColor" => {
                    if let Some(c) = read_aci_color(&val) {
                        style.text_color = c;
                        if let Ok(o) = DimensionStyleOverride::new(
                            DimensionStyleOverrideType::TextColor,
                            DimensionStyleOverrideValue::Color(c),
                        ) {
                            dim.style_overrides_list.push(o);
                        }
                    }
                }
                "TextFillColor" => {
                    style.text_fill_color = read_aci_color(&val);
                }
                "LengthPrecision" => {
                    style.length_precision = val.number(style.length_precision as f64).round() as i16;
                }
                "AngularPrecision" => {
                    style.angular_precision =
                        val.number(style.angular_precision as f64).round() as i16;
                }
                "DimScaleLinear" => {
                    let v = val.number(style.dim_scale_linear);
                    if v.is_finite() {
                        style.dim_scale_linear = v;
                    }
                }
                "DimPrefix" => style.dim_prefix = val.text().to_string(),
                "DimSuffix" => style.dim_suffix = val.text().to_string(),
                "DecimalSeparator" => {
                    if let Some(ch) = val.text().chars().next() {
                        style.decimal_separator = ch;
                    }
                }
                "DimArrow1" => {
                    let s = val.text().to_string();
                    style.dim_arrow1 = if s.is_empty() { None } else { Some(s) };
                }
                "DimArrow2" => {
                    let s = val.text().to_string();
                    style.dim_arrow2 = if s.is_empty() { None } else { Some(s) };
                }
                "TextVerticalPlacement" => {
                    style.text_vertical_placement = parse_text_v_placement(val.text());
                }
                "TextHorizontalPlacement" => {
                    style.text_horizontal_placement = parse_text_h_placement(val.text());
                }
                "TextInsideAlign" | "TextInsideHorizontal" => {
                    style.text_inside_horizontal = val.boolean(style.text_inside_horizontal);
                }
                "TextOutsideAlign" | "TextOutsideHorizontal" => {
                    style.text_outside_horizontal = val.boolean(style.text_outside_horizontal);
                }
                "DimLengthUnits" => {
                    style.dim_length_units = parse_linear_units(val.text());
                }
                "DimAngularUnits" => {
                    style.dim_angular_units = parse_angle_units(val.text());
                }
                "SuppressLinearLeadingZeros" => {
                    style.suppress_linear_leading_zeros = val.boolean(false);
                }
                "SuppressLinearTrailingZeros" => {
                    style.suppress_linear_trailing_zeros = val.boolean(false);
                }
                "DimRoundoff" => style.dim_roundoff = val.number(0.0),
                "CenterMarkSize" => style.center_mark_size = val.number(style.center_mark_size),
                "TolerancesDisplayMethod" => {
                    style.tolerances.display_method = parse_tol_display(val.text());
                }
                "TolerancesUpperLimit" => style.tolerances.upper_limit = val.number(0.0),
                "TolerancesLowerLimit" => style.tolerances.lower_limit = val.number(0.0),
                "AltUnitsEnabled" => style.alternate_units.enabled = val.boolean(false),
                "AltUnitsMultiplier" => {
                    let v = val.number(style.alternate_units.multiplier);
                    if v > 0.0 && v.is_finite() {
                        style.alternate_units.multiplier = v;
                    }
                }
                _ => {}
            }
        }
    }
}

fn read_aci_color(reader: &ShadowReader<'_>) -> Option<AciColor> {
    if !reader.exists() {
        return None;
    }
    if reader.field("UseTrueColor").boolean(false) {
        let r = reader.field("R").number(255.0).round().clamp(0.0, 255.0) as u8;
        let g = reader.field("G").number(255.0).round().clamp(0.0, 255.0) as u8;
        let b = reader.field("B").number(255.0).round().clamp(0.0, 255.0) as u8;
        return Some(AciColor::from_rgb(r, g, b));
    }
    if reader.field("IsByBlock").boolean(false) {
        return Some(AciColor::BY_BLOCK);
    }
    if reader.field("IsByLayer").boolean(false) {
        return Some(AciColor::BY_LAYER);
    }
    let idx = reader.field("Index").number(0.0).round() as i16;
    if idx == 0 {
        Some(AciColor::BY_BLOCK)
    } else if idx == 256 {
        Some(AciColor::BY_LAYER)
    } else {
        AciColor::from_index(idx).ok()
    }
}

fn parse_attachment_point(s: &str) -> MTextAttachmentPoint {
    match s {
        "TopLeft" => MTextAttachmentPoint::TopLeft,
        "TopCenter" => MTextAttachmentPoint::TopCenter,
        "TopRight" => MTextAttachmentPoint::TopRight,
        "MiddleLeft" => MTextAttachmentPoint::MiddleLeft,
        "MiddleRight" => MTextAttachmentPoint::MiddleRight,
        "BottomLeft" => MTextAttachmentPoint::BottomLeft,
        "BottomCenter" => MTextAttachmentPoint::BottomCenter,
        "BottomRight" => MTextAttachmentPoint::BottomRight,
        _ => MTextAttachmentPoint::MiddleCenter,
    }
}

fn parse_text_v_placement(s: &str) -> DimensionStyleTextVerticalPlacement {
    match s {
        "Above" => DimensionStyleTextVerticalPlacement::Above,
        "Outside" => DimensionStyleTextVerticalPlacement::Outside,
        "JIS" => DimensionStyleTextVerticalPlacement::JIS,
        "Below" => DimensionStyleTextVerticalPlacement::Below,
        _ => DimensionStyleTextVerticalPlacement::Centered,
    }
}

fn parse_text_h_placement(s: &str) -> DimensionStyleTextHorizontalPlacement {
    match s {
        "AtExtLine1" => DimensionStyleTextHorizontalPlacement::AtExtLine1,
        "AtExtLine2" => DimensionStyleTextHorizontalPlacement::AtExtLine2,
        "OverExtLine1" => DimensionStyleTextHorizontalPlacement::OverExtLine1,
        "OverExtLine2" => DimensionStyleTextHorizontalPlacement::OverExtLine2,
        _ => DimensionStyleTextHorizontalPlacement::Centered,
    }
}

fn parse_linear_units(s: &str) -> LinearUnitType {
    match s {
        "Scientific" => LinearUnitType::Scientific,
        "Engineering" => LinearUnitType::Engineering,
        "Architectural" => LinearUnitType::Architectural,
        "Fractional" => LinearUnitType::Fractional,
        "WindowsDesktop" => LinearUnitType::WindowsDesktop,
        _ => LinearUnitType::Decimal,
    }
}

fn parse_angle_units(s: &str) -> AngleUnitType {
    match s {
        "DegreesMinutesSeconds" => AngleUnitType::DegreesMinutesSeconds,
        "Gradians" => AngleUnitType::Gradians,
        "Radians" => AngleUnitType::Radians,
        "SurveyorUnits" => AngleUnitType::SurveyorUnits,
        _ => AngleUnitType::DecimalDegrees,
    }
}

fn parse_fit_options(s: &str) -> DimensionStyleFitOptions {
    match s {
        "TextAndArrows" => DimensionStyleFitOptions::TextAndArrows,
        "ArrowsFirst" => DimensionStyleFitOptions::ArrowsFirst,
        "TextFirst" => DimensionStyleFitOptions::TextFirst,
        _ => DimensionStyleFitOptions::BestFit,
    }
}

fn parse_fit_text_move(s: &str) -> DimensionStyleFitTextMove {
    match s {
        "OverDimLineWithLeader" => DimensionStyleFitTextMove::OverDimLineWithLeader,
        "OverDimLineWithoutLeader" => DimensionStyleFitTextMove::OverDimLineWithoutLeader,
        _ => DimensionStyleFitTextMove::BesideDimLine,
    }
}

fn parse_tol_display(s: &str) -> DimensionStyleTolerancesDisplayMethod {
    match s {
        "Symmetrical" => DimensionStyleTolerancesDisplayMethod::Symmetrical,
        "Deviation" => DimensionStyleTolerancesDisplayMethod::Deviation,
        "Limits" => DimensionStyleTolerancesDisplayMethod::Limits,
        "Basic" => DimensionStyleTolerancesDisplayMethod::Basic,
        _ => DimensionStyleTolerancesDisplayMethod::None,
    }
}

fn parse_tol_v_placement(s: &str) -> DimensionStyleTolerancesVerticalPlacement {
    match s {
        "Bottom" => DimensionStyleTolerancesVerticalPlacement::Bottom,
        "Top" => DimensionStyleTolerancesVerticalPlacement::Top,
        _ => DimensionStyleTolerancesVerticalPlacement::Middle,
    }
}

fn to_v2(v: Vec3) -> Vector2 {
    Vector2::new(v.x, v.y)
}

fn to_v3(v: Vec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}
