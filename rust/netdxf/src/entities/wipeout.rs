use crate::clipping_boundary::ClippingBoundary;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::entity_object::EntityCommon;
use crate::entities::entity_type::EntityType;
use crate::entities::image::ImageDisplayFlags;

/// Represents a DXF `WIPEOUT` entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Wipeout {
    pub common: EntityCommon,
    pub clipping_boundary: ClippingBoundary,
    pub elevation: f64,
    pub display_options: ImageDisplayFlags,
    pub clipping: bool,
    pub clip_mode_inverted: bool,
    pub brightness: i16,
    pub contrast: i16,
    pub fade: i16,
}

impl Wipeout {
    pub fn new(clipping_boundary: ClippingBoundary) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Wipeout, DxfObjectCode::WIPEOUT),
            clipping_boundary,
            elevation: 0.0,
            display_options: ImageDisplayFlags::SHOW_IMAGE
                | ImageDisplayFlags::SHOW_IMAGE_WHEN_NOT_ALIGNED_WITH_SCREEN
                | ImageDisplayFlags::USE_CLIPPING_BOUNDARY,
            clipping: true,
            clip_mode_inverted: false,
            brightness: 50,
            contrast: 50,
            fade: 0,
        }
    }

    pub fn transform_by(&mut self, transformation: crate::Matrix3, translation: crate::Vector3) {
        let new_normal =
            crate::Vector3::normalize_finite_direction(transformation * self.common.normal)
                .unwrap_or(crate::Vector3::UNIT_Z);
        let old_normal = self.common.normal;
        let old_elevation = self.elevation;
        let mut new_elevation = old_elevation;
        for v in &mut self.clipping_boundary.vertexes {
            let wcs = transformation
                * crate::MathHelper::transform_ocs_to_wcs(*v, old_normal, old_elevation)
                + translation;
            let (ocs, elev) = crate::MathHelper::transform_wcs_to_ocs(wcs, new_normal);
            *v = ocs;
            new_elevation = elev;
        }
        self.elevation = new_elevation;
        self.common.normal = new_normal;
    }
}
