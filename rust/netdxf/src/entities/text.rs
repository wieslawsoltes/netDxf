use crate::bounding_rectangle::BoundingRectangle;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::entity_object::EntityCommon;
use crate::entities::entity_type::EntityType;
use crate::entities::text_alignment::TextAlignment;
use crate::matrix3::Matrix3;
use crate::tables::TextStyle;
use crate::vector3::Vector3;

/// Represents a DXF `TEXT` (single-line text) entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub common: EntityCommon,
    pub value: String,
    pub position: Vector3,
    pub height: f64,
    pub width_factor: f64,
    pub oblique_angle: f64,
    pub rotation: f64,
    pub alignment: TextAlignment,
    pub is_backward: bool,
    pub is_upside_down: bool,
    pub style: String,
    pub thickness: f64,
    pub second_alignment_point: Option<crate::vector2::Vector2>,
}

impl Text {
    pub const DEFAULT_MIRR_TEXT: bool = false;

    pub fn new(value: impl Into<String>, position: Vector3, height: f64) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Text, DxfObjectCode::TEXT),
            value: value.into(),
            position,
            height: height.abs().max(f64::EPSILON),
            width_factor: 1.0,
            oblique_angle: 0.0,
            rotation: 0.0,
            alignment: TextAlignment::BaselineLeft,
            is_backward: false,
            is_upside_down: false,
            style: TextStyle::DEFAULT_NAME.to_string(),
            thickness: 0.0,
            second_alignment_point: None,
        }
    }

    #[inline]
    pub fn width(&self) -> f64 {
        self.width_factor
    }

    /// Decodes DXF control codes (`%%c`, `%%d`, `%%p`, `%%o`, `%%u`, `%%%`, `%%nnn`) and
    /// `\U+XXXX` / `\M+nXXXX` escapes into plain display text.
    pub fn plain_text(&self) -> String {
        let decoded = crate::io::decode_dxf_escapes(&self.value);
        let mut out = String::with_capacity(decoded.len());
        let mut chars = decoded.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' && chars.peek() == Some(&'%') {
                chars.next();
                match chars.peek().copied() {
                    Some('c' | 'C') => {
                        chars.next();
                        out.push('Ø');
                    }
                    Some('d' | 'D') => {
                        chars.next();
                        out.push('°');
                    }
                    Some('p' | 'P') => {
                        chars.next();
                        out.push('±');
                    }
                    Some('o' | 'O' | 'u' | 'U') => {
                        chars.next();
                    }
                    Some('%') => {
                        chars.next();
                        out.push('%');
                    }
                    Some(d) if d.is_ascii_digit() => {
                        let mut num = String::with_capacity(3);
                        for _ in 0..3 {
                            if let Some(&dc) = chars.peek() {
                                if dc.is_ascii_digit() {
                                    num.push(dc);
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                        }
                        if let Ok(code) = num.parse::<u32>() {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    _ => out.push_str("%%"),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    pub fn transform_by(&mut self, transformation: Matrix3, translation: Vector3) {
        let old_normal = self.common.normal;
        let rad = self.rotation * crate::math_helper::MathHelper::DEG_TO_RAD;
        let old_x = crate::math_helper::MathHelper::transform_ocs_to_wcs(
            crate::vector2::Vector2::new(rad.cos(), rad.sin()),
            old_normal,
            0.0,
        );
        let old_y = crate::math_helper::MathHelper::transform_ocs_to_wcs(
            crate::vector2::Vector2::new(-rad.sin(), rad.cos()),
            old_normal,
            0.0,
        );
        let (_, old_elev) =
            crate::math_helper::MathHelper::transform_wcs_to_ocs(self.position, old_normal);
        let old_second_wcs = self.second_alignment_point.map(|p2| {
            crate::math_helper::MathHelper::transform_ocs_to_wcs(p2, old_normal, old_elev)
        });
        let new_x = transformation * old_x;
        let new_y = transformation * old_y;
        self.position = transformation * self.position + translation;
        if let Some(n) = Vector3::normalize_finite_direction(transformation * old_normal) {
            self.common.normal = n;
        }
        if let Some(s_wcs) = old_second_wcs {
            let new_s_wcs = transformation * s_wcs + translation;
            let (s_ocs, _) = crate::math_helper::MathHelper::transform_wcs_to_ocs(
                new_s_wcs,
                self.common.normal,
            );
            self.second_alignment_point = Some(s_ocs);
        }
        let (x_ocs, _) =
            crate::math_helper::MathHelper::transform_wcs_to_ocs(new_x, self.common.normal);
        if x_ocs.modulus() > f64::EPSILON {
            self.rotation = crate::math_helper::MathHelper::normalize_angle(
                crate::vector2::Vector2::angle(x_ocs)
                    * crate::math_helper::MathHelper::RAD_TO_DEG,
            );
        }
        let sy = new_y.modulus();
        if sy > f64::EPSILON {
            self.height = (self.height * sy).max(f64::EPSILON);
            let sx = new_x.modulus();
            if sx > f64::EPSILON {
                self.width_factor = (self.width_factor * (sx / sy)).max(f64::EPSILON);
            }
        }
    }

    pub fn bounding_rectangle(&self) -> BoundingRectangle {
        BoundingRectangle::new(self.position.to_vector2(), self.position.to_vector2())
    }
}
