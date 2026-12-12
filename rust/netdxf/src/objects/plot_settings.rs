use crate::objects::PlotType;
use crate::vector2::Vector2;

/// Plot paper units (group code 72).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum PlotPaperUnits {
    Inches = 0,
    #[default]
    Millimeters = 1,
    Pixels = 2,
}

impl PlotPaperUnits {
    /// Upstream C# `PlotPaperUnits.Milimeters` compatibility alias.
    pub const MILIMETERS: Self = Self::Millimeters;
}

/// Plot rotation (group code 73).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum PlotRotation {
    #[default]
    NoRotation = 0,
    Degrees90 = 1,
    Degrees180 = 2,
    Degrees270 = 3,
}

/// Paper margins in millimeters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperMargin {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

impl Default for PaperMargin {
    fn default() -> Self {
        Self {
            left: 7.5,
            bottom: 20.0,
            right: 7.5,
            top: 20.0,
        }
    }
}

/// Represents DXF `PLOTSETTINGS` for a `Layout`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotSettings {
    pub page_setup_name: String,
    pub plotter_name: String,
    pub paper_size_name: String,
    pub plot_view_name: String,
    pub current_style_sheet: String,
    pub paper_margin: PaperMargin,
    pub paper_size: Vector2,
    pub origin: Vector2,
    pub plot_window_min: Vector2,
    pub plot_window_max: Vector2,
    pub paper_image_origin: Vector2,
    pub paper_units: PlotPaperUnits,
    pub paper_rotation: PlotRotation,
    pub plot_type: PlotType,
    pub flags: i16,
    pub print_scale_numerator: f64,
    pub print_scale_denominator: f64,
    pub scale_factor: f64,
    pub standard_scale_type_value: i16,
    pub scale_to_fit: bool,
    pub shade_plot_mode: i16,
    pub shade_plot_resolution_mode: i16,
    pub shade_plot_dpi: i16,
    pub shade_plot_object: Option<String>,
}

impl PlotSettings {
    #[inline]
    pub fn print_scale(&self) -> f64 {
        if self.print_scale_denominator.abs() > f64::EPSILON {
            self.print_scale_numerator / self.print_scale_denominator
        } else {
            1.0
        }
    }

    #[inline] pub fn standard_scale_factor(&self) -> f64 { self.scale_factor }
    #[inline] pub fn standard_scale_type(&self) -> i16 { self.standard_scale_type_value }
    #[inline] pub fn view_name(&self) -> &str { &self.plot_view_name }
    #[inline] pub fn window_bottom_left(&self) -> Vector2 { self.plot_window_min }
    #[inline] pub fn window_up_right(&self) -> Vector2 { self.plot_window_max }
}

impl Default for PlotSettings {
    fn default() -> Self {
        Self {
            page_setup_name: String::new(),
            plotter_name: "none_device".to_string(),
            paper_size_name: "ISO_A4_(210.00_x_297.00_MM)".to_string(),
            plot_view_name: String::new(),
            current_style_sheet: String::new(),
            paper_margin: PaperMargin::default(),
            paper_size: Vector2::new(210.0, 297.0),
            origin: Vector2::ZERO,
            plot_window_min: Vector2::ZERO,
            plot_window_max: Vector2::ZERO,
            paper_image_origin: Vector2::ZERO,
            paper_units: PlotPaperUnits::Millimeters,
            paper_rotation: PlotRotation::Degrees90,
            plot_type: PlotType::LayoutInformation,
            flags: 688,
            print_scale_numerator: 1.0,
            print_scale_denominator: 1.0,
            scale_factor: 1.0,
            standard_scale_type_value: 0,
            scale_to_fit: false,
            shade_plot_mode: 0,
            shade_plot_resolution_mode: 2,
            shade_plot_dpi: 300,
            shade_plot_object: None,
        }
    }
}
