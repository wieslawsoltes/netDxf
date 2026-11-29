use crate::blocks::Block;
use crate::bounding_rectangle::BoundingRectangle;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::attribute::Attribute;
use crate::entities::entity_object::{EntityCommon, EntityObject};
use crate::entities::entity_type::EntityType;
use crate::math_helper::MathHelper;
use crate::matrix3::Matrix3;
use crate::units::DrawingUnits;
use crate::vector3::Vector3;

/// Represents a DXF `INSERT` (block reference) entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub common: EntityCommon,
    pub block_name: String,
    pub position: Vector3,
    pub scale: Vector3,
    /// Rotation angle in degrees.
    pub rotation: f64,
    pub attributes: Vec<Attribute>,
    pub column_count: i16,
    pub row_count: i16,
    pub column_spacing: f64,
    pub row_spacing: f64,
    pub attribute_sequence_end_handle: Option<String>,
}

impl Insert {
    pub const DEFAULT_INS_UNITS: DrawingUnits = DrawingUnits::Unitless;

    pub fn new(block_name: impl Into<String>) -> Self {
        Self {
            common: EntityCommon::new(EntityType::Insert, DxfObjectCode::INSERT),
            block_name: block_name.into(),
            position: Vector3::ZERO,
            scale: Vector3::new(1.0, 1.0, 1.0),
            rotation: 0.0,
            attributes: Vec::new(),
            column_count: 1,
            row_count: 1,
            column_spacing: 0.0,
            row_spacing: 0.0,
            attribute_sequence_end_handle: None,
        }
    }

    pub fn with_position(block_name: impl Into<String>, position: Vector3) -> Self {
        let mut ins = Self::new(block_name);
        ins.position = position;
        ins
    }

    /// Creates an `Insert` for `block` and populates `attributes` from the block's `attribute_definitions`.
    pub fn create_with_attributes(block: &Block, position: Vector3) -> Self {
        let mut ins = Self::with_position(block.table.name.clone(), position);
        ins.sync_attributes(block);
        ins
    }

    #[inline]
    pub fn block(&self) -> &str {
        &self.block_name
    }

    #[inline]
    pub fn end_sequence_record(&self) -> Option<&str> {
        self.attribute_sequence_end_handle.as_deref()
    }

    pub fn ensure_attribute_sequence_end(&mut self) {
        if !self.attributes.is_empty() && self.attribute_sequence_end_handle.is_none() {
            self.attribute_sequence_end_handle = Some("SEQEND".to_string());
        }
    }

    #[inline]
    pub fn instance_count(&self) -> usize {
        (self.row_count.max(1) as usize) * (self.column_count.max(1) as usize)
    }

    #[inline]
    pub fn is_multiple(&self) -> bool {
        self.instance_count() > 1
    }

    pub fn prepare_attribute_replacement(
        &self,
        tag: impl Into<String>,
        replacement: Attribute,
    ) -> crate::entities::InsertAttributeReplacement {
        crate::entities::InsertAttributeReplacement {
            tag: tag.into(),
            replacement,
        }
    }

    pub fn replace_attributes(&mut self, attributes: Vec<Attribute>) {
        self.attributes = attributes;
        if self.attributes.is_empty() {
            self.attribute_sequence_end_handle = None;
        } else {
            self.ensure_attribute_sequence_end();
        }
    }

    pub fn set_attribute_sequence_end(&mut self, handle: Option<String>) {
        self.attribute_sequence_end_handle = handle;
    }

    pub fn sync(&mut self, block: &Block) {
        self.sync_attributes(block);
    }

    pub fn transform_attributes(&mut self) {
        let lin = self.get_transformation();
        for attr in &mut self.attributes {
            attr.transform_by(lin, self.position);
        }
    }

    pub fn get_transformation(&self) -> Matrix3 {
        let ocs_to_wcs = MathHelper::arbitrary_axis(self.common.normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let scale = Matrix3::scale(self.scale.x, self.scale.y, self.scale.z);
        ocs_to_wcs * rot * scale
    }

    pub fn get_grid_position(&self, row: usize, column: usize) -> Vector3 {
        let ocs_to_wcs = MathHelper::arbitrary_axis(self.common.normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let grid_local = Vector3::new(
            column as f64 * self.column_spacing,
            row as f64 * self.row_spacing,
            0.0,
        );
        self.position + ocs_to_wcs * (rot * grid_local)
    }

    pub fn explode_cell(&self, block: &Block, row: usize, column: usize) -> Vec<EntityObject> {
        let lin = self.get_transformation();
        let translation = self.get_grid_position(row, column) - (lin * block.origin);
        block
            .entities
            .iter()
            .map(|ent| {
                let mut cloned = ent.clone();
                cloned.transform_by(lin, translation);
                cloned
            })
            .collect()
    }

    pub fn explode_enumerable(&self, block: &Block) -> Vec<EntityObject> {
        self.explode(block)
    }

    /// Synchronizes `attributes` against `block.attribute_definitions`, preserving existing values by tag.
    pub fn sync_attributes(&mut self, block: &Block) {
        let ocs_to_wcs = MathHelper::arbitrary_axis(self.common.normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let scale = Matrix3::scale(self.scale.x, self.scale.y, self.scale.z);
        let lin = ocs_to_wcs * rot * scale;
        let existing = std::mem::take(&mut self.attributes);
        for attdef in block.attribute_definitions.values() {
            if let Some(prev) = existing
                .iter()
                .find(|a| a.tag.eq_ignore_ascii_case(&attdef.tag))
            {
                self.attributes.push(prev.clone());
            } else {
                let mut attr = Attribute::new(attdef.tag.clone(), attdef.value.clone());
                attr.position = self.position + lin * (attdef.position - block.origin);
                attr.height = (attdef.height * self.scale.y.abs()).max(f64::EPSILON);
                attr.rotation = MathHelper::normalize_angle(attdef.rotation + self.rotation);
                attr.style = attdef.style.clone();
                attr.layer = attdef.layer.clone();
                attr.color = attdef.color;
                self.attributes.push(attr);
            }
        }
    }

    /// Explodes this `Insert` against its `Block` definition into world-space entities
    /// (including `row_count x column_count` MINSERT grid instances).
    pub fn explode(&self, block: &Block) -> Vec<EntityObject> {
        let ocs_to_wcs = MathHelper::arbitrary_axis(self.common.normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let scale = Matrix3::scale(self.scale.x, self.scale.y, self.scale.z);
        let lin = ocs_to_wcs * rot * scale;

        let rows = self.row_count.max(1) as usize;
        let cols = self.column_count.max(1) as usize;
        let mut out = Vec::with_capacity(block.entities.len() * rows * cols);

        for r in 0..rows {
            for c in 0..cols {
                let grid_local = Vector3::new(
                    c as f64 * self.column_spacing,
                    r as f64 * self.row_spacing,
                    0.0,
                );
                let grid_offset = ocs_to_wcs * (rot * grid_local);
                let translation = self.position + grid_offset - (lin * block.origin);
                for ent in &block.entities {
                    let mut cloned = ent.clone();
                    cloned.transform_by(lin, translation);
                    out.push(cloned);
                }
            }
        }
        out
    }

    pub fn transform_by(&mut self, transformation: Matrix3, translation: Vector3) {
        let old_normal = self.common.normal;
        let ocs_to_wcs = MathHelper::arbitrary_axis(old_normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let scale = Matrix3::scale(self.scale.x, self.scale.y, self.scale.z);
        let combined = transformation * (ocs_to_wcs * rot * scale);
        let new_x = combined * Vector3::UNIT_X;
        let new_y = combined * Vector3::UNIT_Y;
        let new_z = combined * Vector3::UNIT_Z;

        self.position = transformation * self.position + translation;
        let new_normal = Vector3::normalize_finite_direction(transformation * old_normal)
            .unwrap_or(Vector3::UNIT_Z);
        self.common.normal = new_normal;

        let (x_ocs, _) = MathHelper::transform_wcs_to_ocs(new_x, new_normal);
        let (y_ocs, _) = MathHelper::transform_wcs_to_ocs(new_y, new_normal);
        let sx = new_x.modulus();
        let sy = new_y.modulus();
        let sz = new_z.modulus();
        let det = x_ocs.x * y_ocs.y - x_ocs.y * y_ocs.x;
        let sy_signed = if det < 0.0 { -sy } else { sy };
        if sx > f64::EPSILON {
            self.rotation = MathHelper::normalize_angle(
                crate::vector2::Vector2::angle(x_ocs) * MathHelper::RAD_TO_DEG,
            );
            self.scale.x = sx;
        }
        if sy > f64::EPSILON {
            self.scale.y = sy_signed;
        }
        if sz > f64::EPSILON {
            self.scale.z = if Vector3::dot_product(new_z, new_normal) < 0.0 {
                -sz
            } else {
                sz
            };
        }
        for attr in &mut self.attributes {
            attr.position = transformation * attr.position + translation;
            let rad = attr.rotation * MathHelper::DEG_TO_RAD;
            let ax = MathHelper::transform_ocs_to_wcs(
                crate::vector2::Vector2::new(rad.cos(), rad.sin()),
                old_normal,
                0.0,
            );
            let (nax, _) = MathHelper::transform_wcs_to_ocs(transformation * ax, new_normal);
            if nax.modulus() > f64::EPSILON {
                attr.rotation = MathHelper::normalize_angle(
                    crate::vector2::Vector2::angle(nax) * MathHelper::RAD_TO_DEG,
                );
            }
            if sy > f64::EPSILON {
                let scale_factor = (transformation * Vector3::UNIT_Y).modulus();
                if scale_factor > f64::EPSILON {
                    attr.height = (attr.height * scale_factor).max(f64::EPSILON);
                }
            }
        }
    }

    pub fn bounding_rectangle(&self) -> BoundingRectangle {
        BoundingRectangle::new(self.position.to_vector2(), self.position.to_vector2())
    }
}
