//! Fluent WinUI 3 Dark CAD color tokens, typography, corner radii, and interactive hover styles
//! harmonized with Shadow Studio's high-contrast engineering dark palette.

use ferroui_base::layout::{Layoutable, VerticalAlignment};
use ferroui_base::media::immutable::{
    ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutableSolidColorBrush,
};
use ferroui_base::media::{Color, FontFamily, GradientSpreadMethod, IBrush, Typeface};
use ferroui_base::styling::{Selectors, Setter, Style};
use ferroui_base::{BoxedValue, CornerRadius, Ref, RelativePoint, RelativeUnit, Thickness};
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::{Application, Button, ContentControl, TextBox};
use std::rc::Rc;

// Unified Fluent WinUI 3 Corner Radii & Typography Scale
pub const RADIUS_SM: f64 = 3.0;
pub const RADIUS_MD: f64 = 4.0;
pub const RADIUS_LG: f64 = 6.0;
pub const RADIUS_OVERLAY: f64 = 8.0;

pub const FONT_XS: f64 = 10.0;
pub const FONT_SM: f64 = 11.0;
pub const FONT_MD: f64 = 12.0;
pub const FONT_TITLE: f64 = 13.5;

// Root Fluent WinUI 3 dark graphite shell palette
pub const COLOR_BG_ROOT: u32 = 0x1C2026;
pub const COLOR_TITLEBAR: u32 = 0x1A1E24;
pub const COLOR_MENUBAR: u32 = 0x20252C;
pub const COLOR_CHROME: u32 = 0x2B313B;
pub const COLOR_PANEL: u32 = 0x232830;
pub const COLOR_CARD: u32 = 0x2A303A;
pub const COLOR_SURFACE_ELEVATED: u32 = 0x2E3540;
pub const COLOR_POPUP_BG: u32 = 0x272D37;
pub const COLOR_POPUP_BORDER: u32 = 0x4C586A;
pub const COLOR_INPUT_BG: u32 = 0x1E232A;
pub const COLOR_INPUT_BORDER: u32 = 0x4A5463;
pub const COLOR_EDGE: u32 = 0x16191F;
pub const COLOR_BORDER_SUBTLE: u32 = 0x3D4654;
pub const COLOR_BORDER_DOCK: u32 = 0x4E5868;
pub const COLOR_SPLITTER: u32 = 0x192029;

// Text & Fluent WinUI cyan-blue accents
pub const COLOR_TEXT_PRIMARY: u32 = 0xE6EBF2;
pub const COLOR_TEXT_BRIGHT: u32 = 0xF5F8FC;
pub const COLOR_TEXT_MUTED: u32 = 0xA6B0BE;
pub const COLOR_ACCENT: u32 = 0x60CDFF;
pub const COLOR_ACCENT_STRONG: u32 = 0x3DA9F5;
pub const COLOR_PRIMARY_BTN: u32 = 0x1F6DA8;
pub const COLOR_PRIMARY_BTN_HOVER: u32 = 0x2980C2;
pub const COLOR_PRIMARY_BTN_PRESSED: u32 = 0x185888;
pub const COLOR_PRIMARY_BORDER: u32 = 0x60B5EE;
pub const COLOR_SELECTED_ROW: u32 = 0x224E70;
pub const COLOR_HOVER_BG: u32 = 0x37414F;
pub const COLOR_PRESSED_BG: u32 = 0x252C36;

// App menu crimson emblem button
pub const COLOR_APP_MENU_TOP: u32 = 0xE63D47;
pub const COLOR_APP_MENU_BOT: u32 = 0xA61B2B;
pub const COLOR_APP_MENU_EDGE: u32 = 0x76202A;

// Ribbon & Document Bar
pub const COLOR_RIBBON_TAB_BAR: u32 = 0x21262E;
pub const COLOR_RIBBON_TAB_ACTIVE: u32 = 0x303743;
pub const COLOR_RIBBON_TOP: u32 = 0x2C323C;
pub const COLOR_RIBBON_BOT: u32 = 0x272D36;
pub const COLOR_DOC_BAR: u32 = 0x1D2128;
pub const COLOR_DOC_TAB_INACTIVE: u32 = 0x262C35;
pub const COLOR_DOC_TAB_ACTIVE: u32 = 0x343D4B;
pub const COLOR_DOC_TAB_ACCENT: u32 = 0x60CDFF;

// Palette Docking & Rails
pub const COLOR_DOCK_COL: u32 = 0x232830;
pub const COLOR_DOCK_TITLE: u32 = 0x2E3540;
pub const COLOR_DOCK_TITLE_ACTIVE: u32 = 0x394352;
pub const COLOR_DOCK_TAB_STRIP: u32 = 0x1D2128;
pub const COLOR_DOCK_TAB_ACTIVE: u32 = 0x333B48;
pub const COLOR_DOCK_TAB_ACCENT: u32 = 0x60CDFF;
pub const COLOR_RAIL_BG: u32 = 0x21262E;
pub const COLOR_RAIL_BTN: u32 = 0x2E3540;
pub const COLOR_RAIL_ACTIVE: u32 = 0x344E68;

// Command Line, Layout Bar & Status Bar (harmonized with Shadow Studio dark graphite)
pub const COLOR_CMD_BG: u32 = 0x262C34;
pub const COLOR_CMD_INPUT_BG: u32 = 0x323A46;
pub const COLOR_CMD_INPUT_BORDER: u32 = 0x444C59;
pub const COLOR_CMD_PROMPT: u32 = 0x7CC3F4;
pub const COLOR_CMD_ERR: u32 = 0xFF99A4;
pub const COLOR_CMD_OK: u32 = 0x6CCB5F;
pub const COLOR_CMD_ECHO: u32 = 0x9BD1F7;

pub const COLOR_LAYOUT_BAR: u32 = 0x232932;
pub const COLOR_LAYOUT_ACTIVE: u32 = 0x3A4656;
pub const COLOR_LAYOUT_ACCENT: u32 = 0x60CDFF;

pub const COLOR_STATUS_BAR: u32 = 0x242A33;
pub const COLOR_STATUS_BTN_OFF: u32 = 0x29303B;
pub const COLOR_STATUS_BTN_ON: u32 = 0x1B6698;
pub const COLOR_STATUS_BTN_ON_BORDER: u32 = 0x45A3DF;
pub const COLOR_STATUS_LOCK_ON: u32 = 0x745C27;
pub const COLOR_STATUS_LOCK_BORDER: u32 = 0xB89348;
pub const COLOR_STATUS_LOCAL: u32 = 0x6CCB5F;

// Viewport & Overlays
pub const COLOR_VIEWPORT_BG: u32 = 0x1E242C;
pub const COLOR_GRID_MINOR: u32 = 0x272F39;
pub const COLOR_GRID_MAJOR: u32 = 0x323C4A;
pub const COLOR_AXIS_X: u32 = 0x9E434D;
pub const COLOR_AXIS_Y: u32 = 0x3B8263;
pub const COLOR_VIEW_NOTICE_BG: u32 = 0x6B5226;
pub const COLOR_VIEW_NOTICE_BORDER: u32 = 0xBD9957;
pub const COLOR_TOAST_BG: u32 = 0x44272B;
pub const COLOR_TOAST_BORDER: u32 = 0xC27882;
pub const COLOR_TOAST_TEXT: u32 = 0xFFD9DD;
pub const COLOR_CTX_MENU_BG: u32 = 0x2A323F;
pub const COLOR_CTX_MENU_BORDER: u32 = 0x5C6D82;
pub const COLOR_DIALOG_BG: u32 = 0x272D36;
pub const COLOR_DIALOG_HEADER: u32 = 0x323A46;
pub const COLOR_DIALOG_BORDER: u32 = 0x56657A;
pub const COLOR_DYN_BG: u32 = 0xF2F5F9;
pub const COLOR_DYN_TEXT: u32 = 0x18212C;
pub const COLOR_DYN_BORDER: u32 = 0x62A6DE;

// Agent Workspace
pub const COLOR_AGENT_BG: u32 = 0x1E232C;
pub const COLOR_AGENT_PANEL: u32 = 0x262D38;
pub const COLOR_AGENT_EDGE: u32 = 0x3B4657;
pub const COLOR_AGENT_TEXT: u32 = 0xE6EDF5;
pub const COLOR_AGENT_MUTED: u32 = 0x9AA9BC;
pub const COLOR_AGENT_ACCENT: u32 = 0x60CDFF;

// Semantic Ribbon Icon Tones (verbatim web Shadow Studio `cad/ribbon.css:81-85`)
pub const TONE_GEOMETRY: u32 = 0x94CCEB;
pub const TONE_MODIFY: u32 = 0xEDCF94;
pub const TONE_ANNOTATION: u32 = 0xC4B9EF;
pub const TONE_RESOURCE: u32 = 0xA3D5BC;
pub const TONE_UTILITY: u32 = 0xC4D0DE;

// Status / severity badges (WinUI 3 semantic tones)
pub const COLOR_OK_BG: u32 = 0x1E4634;
pub const COLOR_WARN_BG: u32 = 0x57421B;
pub const COLOR_ERR_BG: u32 = 0x5C252C;
pub const COLOR_INFO_BG: u32 = 0x1B496E;

// 12-color topology component palette
pub const GRAPH_COMPONENT_PALETTE: [u32; 12] = [
    0x5BC0EB, 0xFFBA49, 0x9BC53D, 0xE879B9, 0xA99AF5, 0x48D6BB, 0xFA9075, 0xA8C5FF, 0xD6D16E,
    0xC39C79, 0x75CFEC, 0xF7A8A8,
];

/// Cross-platform Fluent UI sans-serif typeface.
pub fn ui_typeface() -> Typeface {
    let family = if cfg!(target_os = "macos") {
        "-apple-system, SF Pro Text, Helvetica Neue, sans-serif"
    } else if cfg!(target_os = "windows") {
        "Segoe UI Variable Text, Segoe UI, sans-serif"
    } else {
        "Inter, Noto Sans, DejaVu Sans, sans-serif"
    };
    Typeface::new(FontFamily::parse(family).unwrap_or_default())
}

/// Cross-platform crisp engineering monospace typeface for coordinates and command text.
pub fn mono_typeface() -> Typeface {
    let family = if cfg!(target_os = "macos") {
        "SF Mono, Menlo, Monaco, monospace"
    } else if cfg!(target_os = "windows") {
        "Cascadia Mono, Consolas, monospace"
    } else {
        "JetBrains Mono, DejaVu Sans Mono, monospace"
    };
    Typeface::new(FontFamily::parse(family).unwrap_or_default())
}

/// Installs cohesive Fluent WinUI 3 dark theme resource overrides and interactive
/// `:pointerover` / `:pressed` button style classes onto the application.
pub fn install_fluent_cad_styles(app: &Ref<Application>) {
    let res = app.resources();
    let set_color = |key: &str, hex: u32| {
        res.set(key.to_string(), Some(Rc::new(color_rgb(hex)) as BoxedValue));
    };
    let set_brush = |key: &str, hex: u32| {
        res.set(key.to_string(), Some(Rc::new(brush_rgb(hex)) as BoxedValue));
    };

    // Harmonize WinUI 3 dark system accent & chrome surfaces with our engineering graphite palette
    set_color("SystemAccentColor", COLOR_ACCENT_STRONG);
    set_color("SystemAccentColorLight1", 0x52B7F8);
    set_color("SystemAccentColorLight2", COLOR_ACCENT);
    set_color("SystemAccentColorLight3", 0x99E0FF);
    set_color("SystemAccentColorDark1", 0x2689CE);
    set_color("SystemAccentColorDark2", 0x1A6AA5);
    set_color("SystemAccentColorDark3", 0x124D7A);

    set_color("SolidBackgroundFillColorBase", COLOR_BG_ROOT);
    set_brush("SolidBackgroundFillColorBaseBrush", COLOR_BG_ROOT);
    set_color("SolidBackgroundFillColorSecondary", COLOR_PANEL);
    set_brush("SolidBackgroundFillColorSecondaryBrush", COLOR_PANEL);
    set_color("SolidBackgroundFillColorTertiary", COLOR_CARD);
    set_brush("SolidBackgroundFillColorTertiaryBrush", COLOR_CARD);
    set_color("SolidBackgroundFillColorQuarternary", COLOR_SURFACE_ELEVATED);
    set_brush("SolidBackgroundFillColorQuarternaryBrush", COLOR_SURFACE_ELEVATED);
    set_brush("ApplicationPageBackgroundThemeBrush", COLOR_BG_ROOT);
    set_brush("AccentFillColorDefaultBrush", COLOR_PRIMARY_BTN);
    set_brush("AccentFillColorSecondaryBrush", COLOR_PRIMARY_BTN_HOVER);
    set_brush("AccentFillColorTertiaryBrush", COLOR_PRIMARY_BTN_PRESSED);
    set_brush("AccentTextFillColorPrimaryBrush", COLOR_ACCENT);

    // Fluent WinUI 3 dark input, flyout, checkbox, toggle, and scrollbar surface harmonization
    set_brush("TextControlBackground", COLOR_INPUT_BG);
    set_brush("TextControlBackgroundPointerOver", 0x252C35);
    set_brush("TextControlBackgroundFocused", 0x1A1F26);
    set_brush("TextControlBorderBrush", COLOR_INPUT_BORDER);
    set_brush("TextControlBorderBrushPointerOver", 0x627084);
    set_brush("TextControlBorderBrushFocused", COLOR_ACCENT);
    set_brush("TextControlForeground", COLOR_TEXT_BRIGHT);
    set_brush("TextControlPlaceholderForeground", COLOR_TEXT_MUTED);
    set_brush("ComboBoxBackground", COLOR_CARD);
    set_brush("ComboBoxBackgroundPointerOver", COLOR_HOVER_BG);
    set_brush("ComboBoxBorderBrush", COLOR_BORDER_SUBTLE);
    set_brush("ComboBoxDropDownBackground", COLOR_POPUP_BG);
    set_brush("ComboBoxDropDownBorderBrush", COLOR_POPUP_BORDER);
    set_brush("MenuFlyoutPresenterBackground", COLOR_POPUP_BG);
    set_brush("MenuFlyoutPresenterBorderBrush", COLOR_POPUP_BORDER);
    set_brush("CheckBoxCheckBackgroundFillChecked", COLOR_PRIMARY_BTN);
    set_brush("CheckBoxCheckBackgroundFillCheckedPointerOver", COLOR_PRIMARY_BTN_HOVER);
    set_brush("CheckBoxCheckBackgroundStrokeChecked", COLOR_ACCENT);
    set_brush("ToggleSwitchFillOn", COLOR_PRIMARY_BTN);
    set_brush("ToggleSwitchFillOnPointerOver", COLOR_PRIMARY_BTN_HOVER);
    set_brush("ToggleSwitchKnobFillOn", COLOR_TEXT_BRIGHT);
    set_brush("ScrollBarThumbFill", 0x4A5566);
    set_brush("ScrollBarThumbFillPointerOver", 0x64748B);
    set_brush("ScrollBarThumbFillPressed", COLOR_ACCENT);
    set_brush("FocusStrokeColorOuterBrush", COLOR_ACCENT);

    res.set(
        "ControlCornerRadius".to_string(),
        Some(Rc::new(CornerRadius::uniform(RADIUS_MD)) as BoxedValue),
    );
    res.set(
        "OverlayCornerRadius".to_string(),
        Some(Rc::new(CornerRadius::uniform(RADIUS_OVERLAY)) as BoxedValue),
    );

    // Interactive Fluent WinUI hover/pressed styles for CAD chrome, accent, icon & nav buttons
    let add_btn_class_states = |class_name: &str,
                                normal_bg: Rc<dyn IBrush>,
                                hover_bg: Rc<dyn IBrush>,
                                pressed_bg: Rc<dyn IBrush>,
                                normal_border: Option<Rc<dyn IBrush>>,
                                hover_border: Option<Rc<dyn IBrush>>| {
        let base_style = Style::with_selector(Selectors::of_type::<Button>().class(class_name));
        base_style
            .setters()
            .add(Setter::new(TemplatedControl::background_property(), Some(normal_bg)));
        base_style.setters().add(Setter::new(
            ContentControl::vertical_content_alignment_property(),
            VerticalAlignment::Center,
        ));
        base_style
            .setters()
            .add(Setter::new(Layoutable::min_height_property(), 0.0_f64));
        if let Some(nb) = normal_border {
            base_style
                .setters()
                .add(Setter::new(TemplatedControl::border_brush_property(), Some(nb)));
        }
        app.styles().add(base_style);

        let hover_style = Style::with_selector(
            Selectors::of_type::<Button>()
                .class(class_name)
                .class(":pointerover"),
        );
        hover_style
            .setters()
            .add(Setter::new(TemplatedControl::background_property(), Some(hover_bg)));
        if let Some(hb) = hover_border {
            hover_style
                .setters()
                .add(Setter::new(TemplatedControl::border_brush_property(), Some(hb)));
        }
        app.styles().add(hover_style);

        let pressed_style = Style::with_selector(
            Selectors::of_type::<Button>()
                .class(class_name)
                .class(":pressed"),
        );
        pressed_style
            .setters()
            .add(Setter::new(TemplatedControl::background_property(), Some(pressed_bg)));
        app.styles().add(pressed_style);
    };

    add_btn_class_states(
        "cad-chrome-btn",
        brush_rgb(COLOR_CARD),
        brush_rgb(COLOR_HOVER_BG),
        brush_rgb(COLOR_PRESSED_BG),
        Some(brush_rgb(COLOR_BORDER_SUBTLE)),
        Some(brush_rgb(COLOR_ACCENT)),
    );
    add_btn_class_states(
        "cad-accent-btn",
        brush_rgb(COLOR_PRIMARY_BTN),
        brush_rgb(COLOR_PRIMARY_BTN_HOVER),
        brush_rgb(COLOR_PRIMARY_BTN_PRESSED),
        Some(brush_rgb(COLOR_PRIMARY_BORDER)),
        Some(brush_rgb(COLOR_ACCENT)),
    );
    add_btn_class_states(
        "cad-icon-btn",
        brush_argb(0, 0),
        brush_argb(0x40, 0x60CDFF),
        brush_argb(0x28, 0x60CDFF),
        None,
        None,
    );
    add_btn_class_states(
        "cad-nav-btn",
        brush_argb(0, 0),
        brush_argb(0x55, 0x4A586B),
        brush_argb(0x75, 0x1F6DA8),
        None,
        None,
    );
    add_btn_class_states(
        "cad-nav-btn-active",
        brush_rgb(COLOR_STATUS_BTN_ON),
        brush_rgb(COLOR_PRIMARY_BTN_HOVER),
        brush_rgb(COLOR_PRIMARY_BTN_PRESSED),
        Some(brush_rgb(COLOR_STATUS_BTN_ON_BORDER)),
        Some(brush_rgb(COLOR_ACCENT)),
    );

    // Compact vertically centered Fluent TextBox defaults + hover/focus/disabled states
    let tb_base = Style::with_selector(Selectors::of_type::<TextBox>());
    tb_base
        .setters()
        .add(Setter::new(Layoutable::min_height_property(), 0.0_f64));
    tb_base.setters().add(Setter::new(
        TextBox::vertical_content_alignment_property(),
        VerticalAlignment::Center,
    ));
    tb_base.setters().add(Setter::new(
        TemplatedControl::padding_property(),
        Thickness::new(7.0, 2.0, 7.0, 2.0),
    ));
    tb_base.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(brush_rgb(COLOR_INPUT_BG)),
    ));
    tb_base.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(brush_rgb(COLOR_INPUT_BORDER)),
    ));
    app.styles().add(tb_base);

    let tb_hover = Style::with_selector(Selectors::of_type::<TextBox>().class(":pointerover"));
    tb_hover.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(brush_rgb(0x627084)),
    ));
    app.styles().add(tb_hover);

    let tb_focus = Style::with_selector(Selectors::of_type::<TextBox>().class(":focus"));
    tb_focus.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(brush_rgb(COLOR_ACCENT)),
    ));
    app.styles().add(tb_focus);

    let tb_multi = Style::with_selector(Selectors::of_type::<TextBox>().class("cad-multiline"));
    tb_multi.setters().add(Setter::new(
        TextBox::vertical_content_alignment_property(),
        VerticalAlignment::Top,
    ));
    tb_multi.setters().add(Setter::new(
        TemplatedControl::padding_property(),
        Thickness::new(7.0, 5.0, 7.0, 5.0),
    ));
    app.styles().add(tb_multi);

    // Crisp keyboard focus ring on interactive buttons
    let btn_focus = Style::with_selector(Selectors::of_type::<Button>().class(":focus-visible"));
    btn_focus.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(brush_rgb(COLOR_ACCENT)),
    ));
    app.styles().add(btn_focus);

    let btn_disabled = Style::with_selector(Selectors::of_type::<Button>().class(":disabled"));
    btn_disabled.setters().add(Setter::new(
        ferroui_base::Visual::opacity_property(),
        0.48_f64,
    ));
    app.styles().add(btn_disabled);
}

#[inline]
pub fn color_rgb(hex: u32) -> Color {
    Color::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

#[inline]
pub fn color_argb(a: u8, hex: u32) -> Color {
    Color::from_argb(
        a,
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

#[inline]
pub fn brush_rgb(hex: u32) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(color_rgb(hex)))
}

#[inline]
pub fn brush_argb(a: u8, hex: u32) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(color_argb(a, hex)))
}

pub fn brush_linear_v(top_hex: u32, bottom_hex: u32) -> Rc<dyn IBrush> {
    let stops = [
        ImmutableGradientStop::new(0.0, color_rgb(top_hex)),
        ImmutableGradientStop::new(1.0, color_rgb(bottom_hex)),
    ];
    Rc::new(ImmutableLinearGradientBrush::new(
        &stops,
        1.0,
        None,
        None,
        GradientSpreadMethod::Pad,
        Some(RelativePoint::new(0.0, 0.0, RelativeUnit::Relative)),
        Some(RelativePoint::new(0.0, 1.0, RelativeUnit::Relative)),
        None,
    ))
}

pub fn brush_linear_diag(top_left_hex: u32, bottom_right_hex: u32) -> Rc<dyn IBrush> {
    let stops = [
        ImmutableGradientStop::new(0.0, color_rgb(top_left_hex)),
        ImmutableGradientStop::new(1.0, color_rgb(bottom_right_hex)),
    ];
    Rc::new(ImmutableLinearGradientBrush::new(
        &stops,
        1.0,
        None,
        None,
        GradientSpreadMethod::Pad,
        Some(RelativePoint::new(0.0, 0.0, RelativeUnit::Relative)),
        Some(RelativePoint::new(1.0, 1.0, RelativeUnit::Relative)),
        None,
    ))
}

pub fn brush_app_menu_red() -> Rc<dyn IBrush> {
    brush_linear_diag(COLOR_APP_MENU_TOP, COLOR_APP_MENU_BOT)
}

pub fn brush_ribbon_surface() -> Rc<dyn IBrush> {
    brush_linear_v(COLOR_RIBBON_TOP, COLOR_RIBBON_BOT)
}
