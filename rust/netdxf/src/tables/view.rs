use crate::aci_color::AciColor;
use crate::dxf_object_code::DxfObjectCode;
use crate::error::Result;
use crate::tables::table_object::{TableObject, TableObjectData};
use crate::tables::view_ucs::ViewUcs;
use crate::vector2::Vector2;
use crate::vector3::Vector3;

/// Represents a named view (`VIEW`).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub table: TableObjectData,
    pub target: Vector3,
    pub camera: Vector3,
    pub view_center_dcs: Vector2,
    pub height: f64,
    pub width: f64,
    pub rotation: f64,
    pub front_clipping_plane: f64,
    pub back_clipping_plane: f64,
    pub fov: f64,
    pub lens_length: f64,
    pub flags: i16,
    pub view_mode_flags: i16,
    pub is_paper_space: bool,
    pub is_camera_plottable: bool,
    pub live_section: Option<String>,
    pub render_mode_value: i16,
    pub sun_handle: Option<String>,
    pub background_handle: Option<String>,
    pub shade_plot_handle: Option<String>,
    pub visual_style_handle: Option<String>,
    pub default_lighting_on: Option<bool>,
    pub default_lighting_type: Option<i16>,
    pub brightness: Option<f64>,
    pub contrast: Option<f64>,
    pub ambient_light_color: Option<AciColor>,
    pub ambient_light_color_name: Option<String>,
    pub ucs_name: Option<String>,
    pub view_ucs: Option<ViewUcs>,
}

impl View {
    pub fn new(name: impl Into<String>) -> Result<Self> {
        Ok(Self {
            table: TableObjectData::new(name, DxfObjectCode::VIEW, true)?,
            target: Vector3::ZERO,
            camera: Vector3::UNIT_Z,
            view_center_dcs: Vector2::ZERO,
            height: 1.0,
            width: 1.0,
            rotation: 0.0,
            front_clipping_plane: 0.0,
            back_clipping_plane: 0.0,
            fov: 40.0,
            lens_length: 50.0,
            flags: 0,
            view_mode_flags: 0,
            is_paper_space: false,
            is_camera_plottable: false,
            live_section: None,
            render_mode_value: 0,
            sun_handle: None,
            background_handle: None,
            shade_plot_handle: None,
            visual_style_handle: None,
            default_lighting_on: None,
            default_lighting_type: None,
            brightness: None,
            contrast: None,
            ambient_light_color: None,
            ambient_light_color_name: None,
            ucs_name: None,
            view_ucs: None,
        })
    }

    #[inline]
    pub fn has_stored_live_section(&self) -> bool {
        self.live_section.as_deref().is_some_and(|s| !s.is_empty())
    }

    pub fn clear_live_section_reference(&mut self) {
        self.live_section = None;
    }

    #[inline] pub fn render_mode(&self) -> i16 { self.render_mode_value }
    #[inline] pub fn sun(&self) -> Option<&str> { self.sun_handle.as_deref() }
    #[inline] pub fn ucs(&self) -> Option<&str> { self.ucs_name.as_deref() }
    #[inline] pub fn view_center(&self) -> Vector2 { self.view_center_dcs }
    #[inline] pub fn view_direction(&self) -> Vector3 { self.camera }
    #[inline] pub fn view_mode(&self) -> i16 { self.view_mode_flags }
    #[inline] pub fn viewmode(&self) -> i16 { self.view_mode_flags }
}

impl TableObject for View {
    fn table_data(&self) -> &TableObjectData {
        &self.table
    }
    fn table_data_mut(&mut self) -> &mut TableObjectData {
        &mut self.table
    }
}
