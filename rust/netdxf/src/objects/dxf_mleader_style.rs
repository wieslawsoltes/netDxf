use crate::aci_color::AciColor;
use crate::entities::multi_leader::MLeaderContentType;
use crate::error::Result;
use crate::tables::{Linetype, TableObject, TableObjectData, TextStyle};

/// Represents a DXF `MLEADERSTYLE` object (`netDxf.Objects.DxfMLeaderStyle`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfMLeaderStyle {
    pub table: TableObjectData,
    pub content_type: MLeaderContentType,
    pub leader_line_type: i16,
    pub leader_line_color: AciColor,
    pub leader_linetype: String,
    pub leader_linetype_handle: Option<String>,
    pub leader_line_weight: i32,
    pub enable_landing: bool,
    pub landing_gap: f64,
    pub enable_dogleg: bool,
    pub dogleg_length: f64,
    pub arrow_head_handle: Option<String>,
    pub arrow_size: f64,
    pub text_style: String,
    pub text_style_handle: Option<String>,
    pub text_left_attachment: i16,
    pub text_right_attachment: i16,
    pub text_angle_type: i16,
    pub text_alignment: i16,
    pub text_top_attachment: i16,
    pub text_bottom_attachment: i16,
    pub text_height: f64,
    pub text_color: AciColor,
    pub block_content_handle: Option<String>,
    pub block_color: AciColor,
    pub block_scale_x: f64,
    pub block_scale_y: f64,
    pub block_scale_z: f64,
    pub block_connection_type: i16,
    pub scale: f64,
}

impl DxfMLeaderStyle {
    pub const DEFAULT_NAME: &'static str = "Standard";

    pub fn new(name: impl Into<String>) -> Result<Self> {
        let mut s = Self::default_style();
        s.table = TableObjectData::new(name, "MLEADERSTYLE", true)?;
        Ok(s)
    }

    pub fn default_style() -> Self {
        Self {
            table: TableObjectData::reserved(Self::DEFAULT_NAME, "MLEADERSTYLE"),
            content_type: MLeaderContentType::MText,
            leader_line_type: 1,
            leader_line_color: AciColor::BY_BLOCK,
            leader_linetype: Linetype::BY_BLOCK_NAME.to_string(),
            leader_linetype_handle: None,
            leader_line_weight: -2,
            enable_landing: true,
            landing_gap: 0.09,
            enable_dogleg: true,
            dogleg_length: 0.36,
            arrow_head_handle: None,
            arrow_size: 0.18,
            text_style: TextStyle::DEFAULT_NAME.to_string(),
            text_style_handle: None,
            text_left_attachment: 1,
            text_right_attachment: 1,
            text_angle_type: 1,
            text_alignment: 0,
            text_top_attachment: 9,
            text_bottom_attachment: 9,
            text_height: 0.18,
            text_color: AciColor::BY_BLOCK,
            block_content_handle: None,
            block_color: AciColor::BY_BLOCK,
            block_scale_x: 1.0,
            block_scale_y: 1.0,
            block_scale_z: 1.0,
            block_connection_type: 0,
            scale: 1.0,
        }
    }

    #[inline]
    pub fn properties(&self) -> crate::entities::mleader_context::MLeaderStyleProperties {
        crate::entities::mleader_context::MLeaderStyleProperties {
            content_type: self.content_type,
            leader_line_type: self.leader_line_type,
            leader_line_color: self.leader_line_color,
            leader_line_type_name: self.leader_linetype.clone(),
            leader_line_weight: self.leader_line_weight,
            enable_landing: self.enable_landing,
            landing_gap: self.landing_gap,
            enable_dogleg: self.enable_dogleg,
            dogleg_length: self.dogleg_length,
            arrow_head: self.arrow_head_handle.clone(),
            arrow_size: self.arrow_size,
            text_style: self.text_style.clone(),
            text_left_attachment: self.text_left_attachment,
            text_right_attachment: self.text_right_attachment,
            text_angle_type: self.text_angle_type,
            text_alignment: self.text_alignment,
            text_top_attachment: self.text_top_attachment,
            text_bottom_attachment: self.text_bottom_attachment,
            text_height: self.text_height,
            text_color: self.text_color,
            block: self.block_content_handle.clone(),
            block_color: self.block_color,
            block_scale_x: self.block_scale_x,
            block_scale_y: self.block_scale_y,
            block_scale_z: self.block_scale_z,
            block_connection_type: self.block_connection_type,
            scale: self.scale,
            ..Default::default()
        }
    }

    #[inline]
    pub fn stored_envelope_value(&self) -> i16 {
        2
    }
}

impl TableObject for DxfMLeaderStyle {
    fn table_data(&self) -> &TableObjectData {
        &self.table
    }
    fn table_data_mut(&mut self) -> &mut TableObjectData {
        &mut self.table
    }
}
