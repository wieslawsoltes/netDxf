use crate::aci_color::AciColor;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::entity_object::EntityCommon;
use crate::entities::entity_type::EntityType;
use crate::math_helper::MathHelper;
use crate::matrix3::Matrix3;
use crate::tables::DimensionStyle;
use crate::vector2::Vector2;
use crate::vector3::Vector3;

/// Leader path type (group code 72).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum LeaderPathType {
    #[default]
    StraightLineSegments = 0,
    Spline = 1,
}

/// Represents a DXF `LEADER` entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Leader {
    pub common: EntityCommon,
    pub style: String,
    pub show_arrowhead: bool,
    pub path_type: LeaderPathType,
    pub vertexes: Vec<Vector2>,
    pub elevation: f64,
    pub has_hookline: bool,
    pub line_color: AciColor,
    pub offset: Vector2,
    pub direction: Vector2,
    pub horizontal_direction: Vector3,
    pub block_offset: Vector3,
    pub annotation_offset: Vector3,
    pub annotation_type: i16,
    pub hookline_direction: i16,
    pub annotation_height: f64,
    pub annotation_width: f64,
    pub annotation_handle: Option<String>,
    pub style_overrides_list: Vec<crate::tables::DimensionStyleOverride>,
}

impl Leader {
    pub fn new(vertexes: Vec<Vector2>) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Leader, DxfObjectCode::LEADER),
            style: DimensionStyle::DEFAULT_NAME.to_string(),
            show_arrowhead: true,
            path_type: LeaderPathType::StraightLineSegments,
            vertexes,
            elevation: 0.0,
            has_hookline: false,
            line_color: AciColor::BY_LAYER,
            offset: Vector2::ZERO,
            direction: Vector2::UNIT_X,
            horizontal_direction: Vector3::UNIT_X,
            block_offset: Vector3::ZERO,
            annotation_offset: Vector3::ZERO,
            annotation_type: 3,
            hookline_direction: 1,
            annotation_height: 0.0,
            annotation_width: 0.0,
            annotation_handle: None,
            style_overrides_list: Vec::new(),
        }
    }

    pub fn update(&mut self, hook_length: f64) {
        if self.has_hookline && self.vertexes.len() >= 2 {
            let last = *self.vertexes.last().unwrap();
            let prev = self.vertexes[self.vertexes.len() - 2];
            let sign = if last.x >= prev.x { 1.0 } else { -1.0 };
            self.direction = Vector2::new(sign, 0.0);
            if hook_length > 0.0 {
                let hook_pt = Vector2::new(last.x + sign * hook_length, last.y);
                self.vertexes.push(hook_pt);
            }
        }
    }

    pub fn transform_by(&mut self, transformation: Matrix3, translation: Vector3) {
        let old_normal = self.common.normal;
        let basis = MathHelper::arbitrary_axis(old_normal);
        let tu = transformation * Vector3::new(basis.m11, basis.m21, basis.m31);
        let tv = transformation * Vector3::new(basis.m12, basis.m22, basis.m32);
        let cross = Vector3::cross_product(tu, tv);
        let mapped_normal = transformation * old_normal;
        let oriented_cross = if Vector3::dot_product(cross, mapped_normal) < 0.0 {
            -cross
        } else {
            cross
        };
        let new_normal = Vector3::normalize_finite_direction(oriented_cross)
            .or_else(|| Vector3::normalize_finite_direction(mapped_normal))
            .unwrap_or(Vector3::UNIT_Z);
        let mut elev_sum = 0.0;
        let count = self.vertexes.len();
        for v in &mut self.vertexes {
            let wcs = transformation
                * MathHelper::transform_ocs_to_wcs(*v, old_normal, self.elevation)
                + translation;
            let (ocs, elev) = MathHelper::transform_wcs_to_ocs(wcs, new_normal);
            *v = ocs;
            elev_sum += elev;
        }
        if count > 0 {
            self.elevation = elev_sum / count as f64;
        } else {
            let origin_wcs = transformation
                * MathHelper::transform_ocs_to_wcs(Vector2::ZERO, old_normal, self.elevation)
                + translation;
            let (_, elev) = MathHelper::transform_wcs_to_ocs(origin_wcs, new_normal);
            self.elevation = elev;
        }
        let base_h = if self.horizontal_direction != Vector3::UNIT_X
            || self.direction == Vector2::UNIT_X
        {
            self.horizontal_direction
        } else {
            MathHelper::transform_ocs_to_wcs(self.direction, old_normal, 0.0)
        };
        if let Some(h) = Vector3::normalize_finite_direction(transformation * base_h) {
            self.horizontal_direction = h;
            let (dir_ocs, _) = MathHelper::transform_wcs_to_ocs(h, new_normal);
            let len = dir_ocs.modulus();
            if len.is_finite() && len > f64::EPSILON {
                self.direction = dir_ocs / len;
            }
        }
        if self.offset != Vector2::ZERO {
            let off_wcs =
                transformation * MathHelper::transform_ocs_to_wcs(self.offset, old_normal, 0.0);
            let (off_ocs, _) = MathHelper::transform_wcs_to_ocs(off_wcs, new_normal);
            self.offset = off_ocs;
        }
        self.block_offset = transformation * self.block_offset;
        self.annotation_offset = transformation * self.annotation_offset;
        self.common.normal = new_normal;
    }

    #[inline] pub fn annotation(&self) -> Option<&str> { self.annotation_handle.as_deref() }
    #[inline] pub fn hook(&self) -> Vector2 { self.direction }
    #[inline] pub fn normal(&self) -> Vector3 { self.common.normal }
    #[inline] pub fn style_overrides(&self) -> &[crate::tables::DimensionStyleOverride] { &self.style_overrides_list }
}
