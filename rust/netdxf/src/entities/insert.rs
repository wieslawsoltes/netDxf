use crate::blocks::Block;
use crate::bounding_rectangle::BoundingRectangle;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::attribute::Attribute;
use crate::entities::entity_object::{EntityCommon, EntityObject};
use crate::entities::entity_type::EntityType;
use crate::entities::text::Text;
use crate::lineweight::Lineweight;
use crate::math_helper::MathHelper;
use crate::matrix3::Matrix3;
use crate::tables::{Layer, Linetype};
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

    fn resolve_by_block(&self, common: &mut EntityCommon, inherit_layer_zero: bool) {
        if common.color.is_by_block() {
            common.color = self.common.color;
            if !self.common.color_name.is_empty() {
                common.color_name = self.common.color_name.clone();
            }
        }
        if common.linetype.eq_ignore_ascii_case(Linetype::BY_BLOCK_NAME) {
            common.linetype = self.common.linetype.clone();
        }
        if common.lineweight == Lineweight::ByBlock {
            common.lineweight = self.common.lineweight;
        }
        if common.transparency.is_by_block() {
            common.transparency = self.common.transparency;
        }
        if inherit_layer_zero && common.layer.eq_ignore_ascii_case(Layer::DEFAULT_NAME) {
            common.layer = self.common.layer.clone();
        }
    }

    fn explode_attribute(&self, attr: &Attribute, grid_offset: Vector3) -> EntityObject {
        if let Some(ref am) = attr.mtext {
            let mut mt = am.to_mtext();
            if mt.value.is_empty() && !attr.value.is_empty() {
                mt.value = attr.value.clone();
            }
            mt.position += grid_offset;
            mt.common.layer = attr.layer.clone();
            mt.common.color = attr.color;
            mt.common.color_name = attr.color_name.clone();
            mt.common.linetype = attr.linetype.clone();
            mt.common.lineweight = attr.lineweight;
            mt.common.transparency = attr.transparency;
            mt.common.linetype_scale = attr.linetype_scale_value;
            mt.common.is_visible = attr.is_entity_visible && attr.is_visible();
            mt.common.is_paper_space = attr.is_paper_space || self.common.is_paper_space;
            mt.common.shadow_mode = attr.shadow_mode_value;
            mt.common.material_handle = attr.material_handle.clone();
            mt.common.plot_style_handle = attr.plot_style_handle.clone();
            mt.common.object.x_data = attr.object.x_data.clone();
            self.resolve_by_block(&mut mt.common, false);
            EntityObject::MText(Box::new(mt))
        } else {
            let mut txt = Text::new(attr.value.clone(), attr.position + grid_offset, attr.height);
            txt.width_factor = attr.width_factor;
            txt.oblique_angle = attr.oblique_angle;
            txt.rotation = attr.rotation;
            txt.alignment = attr.alignment;
            txt.is_backward = attr.is_backward;
            txt.is_upside_down = attr.is_upside_down;
            txt.style = attr.style.clone();
            txt.thickness = attr.thickness;
            txt.second_alignment_point = attr.second_alignment_point.map(|p2| {
                if grid_offset == Vector3::ZERO {
                    p2
                } else {
                    let (off_ocs, _) = MathHelper::transform_wcs_to_ocs(grid_offset, attr.normal);
                    p2 + off_ocs
                }
            });
            txt.common.normal = attr.normal;
            txt.common.layer = attr.layer.clone();
            txt.common.color = attr.color;
            txt.common.color_name = attr.color_name.clone();
            txt.common.linetype = attr.linetype.clone();
            txt.common.lineweight = attr.lineweight;
            txt.common.transparency = attr.transparency;
            txt.common.linetype_scale = attr.linetype_scale_value;
            txt.common.is_visible = attr.is_entity_visible && attr.is_visible();
            txt.common.is_paper_space = attr.is_paper_space || self.common.is_paper_space;
            txt.common.shadow_mode = attr.shadow_mode_value;
            txt.common.material_handle = attr.material_handle.clone();
            txt.common.plot_style_handle = attr.plot_style_handle.clone();
            txt.common.object.x_data = attr.object.x_data.clone();
            self.resolve_by_block(&mut txt.common, false);
            EntityObject::Text(Box::new(txt))
        }
    }

    fn clear_exploded_handles(ent: &mut EntityObject) {
        let common = ent.common_mut();
        common.object.handle = None;
        common.object.owner_handle = None;
        match ent {
            EntityObject::Insert(ins) => {
                ins.attribute_sequence_end_handle = None;
                for attr in &mut ins.attributes {
                    attr.object.handle = None;
                    attr.object.owner_handle = None;
                }
            }
            EntityObject::Polyline2D(pl) => pl.end_sequence_handle = None,
            EntityObject::Polyline3D(pl) => pl.end_sequence_handle = None,
            EntityObject::PolyfaceMesh(pf) => pf.end_sequence_handle = None,
            EntityObject::PolygonMesh(pm) => pm.end_sequence_handle = None,
            EntityObject::Image(img) => img.reactor_handle = None,
            _ => {}
        }
    }

    pub fn explode_cell(&self, block: &Block, row: usize, column: usize) -> Vec<EntityObject> {
        let lin = self.get_transformation();
        let grid_pos = self.get_grid_position(row, column);
        let grid_offset = grid_pos - self.position;
        let translation = grid_pos - (lin * block.origin);
        let mut out = Vec::with_capacity(block.entities.len().saturating_add(self.attributes.len()));
        for ent in &block.entities {
            let mut cloned = ent.clone();
            Self::clear_exploded_handles(&mut cloned);
            cloned.common_mut().is_paper_space |= self.common.is_paper_space;
            cloned.transform_by(lin, translation);
            self.resolve_by_block(cloned.common_mut(), true);
            out.push(cloned);
        }
        for attr in &self.attributes {
            out.push(self.explode_attribute(attr, grid_offset));
        }
        out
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
    /// (including `row_count x column_count` MINSERT grid instances and attached attributes).
    pub fn explode(&self, block: &Block) -> Vec<EntityObject> {
        let ocs_to_wcs = MathHelper::arbitrary_axis(self.common.normal);
        let rot = Matrix3::rotation_z(self.rotation * MathHelper::DEG_TO_RAD);
        let scale = Matrix3::scale(self.scale.x, self.scale.y, self.scale.z);
        let lin = ocs_to_wcs * rot * scale;

        const MAX_MINSERT_EXPLODE_CELLS: usize = 65_536;
        let rows = self.row_count.max(1) as usize;
        let cols = self.column_count.max(1) as usize;
        let per_cell = block.entities.len().saturating_add(self.attributes.len());
        if per_cell == 0 {
            return Vec::new();
        }
        let total_cells = rows.saturating_mul(cols).min(MAX_MINSERT_EXPLODE_CELLS);
        let mut out = Vec::with_capacity(total_cells.saturating_mul(per_cell).min(65_536));

        let mut cells_emitted = 0usize;
        for r in 0..rows {
            for c in 0..cols {
                if cells_emitted >= MAX_MINSERT_EXPLODE_CELLS {
                    return out;
                }
                cells_emitted += 1;
                let grid_local = Vector3::new(
                    c as f64 * self.column_spacing,
                    r as f64 * self.row_spacing,
                    0.0,
                );
                let grid_offset = ocs_to_wcs * (rot * grid_local);
                let translation = self.position + grid_offset - (lin * block.origin);
                for ent in &block.entities {
                    let mut cloned = ent.clone();
                    Self::clear_exploded_handles(&mut cloned);
                    cloned.common_mut().is_paper_space |= self.common.is_paper_space;
                    cloned.transform_by(lin, translation);
                    self.resolve_by_block(cloned.common_mut(), true);
                    out.push(cloned);
                }
                for attr in &self.attributes {
                    out.push(self.explode_attribute(attr, grid_offset));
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
