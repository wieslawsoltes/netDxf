//! Exact Shadow Studio dark graphite color system (`cad/cad.css` + `cad/workspace-shell.css`
//! + `cad/ribbon.css` + `cad/palette-docking.css` + `agents/agents.css`).

use ferroui_base::media::immutable::{
    ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutableSolidColorBrush,
};
use ferroui_base::media::{Color, GradientSpreadMethod, IBrush};
use ferroui_base::{RelativePoint, RelativeUnit};
use std::rc::Rc;

// Root shell palette
pub const COLOR_BG_ROOT: u32 = 0x20252D;
pub const COLOR_TITLEBAR: u32 = 0x202328;
pub const COLOR_MENUBAR: u32 = 0x252A31;
pub const COLOR_CHROME: u32 = 0x353A42;
pub const COLOR_PANEL: u32 = 0x292E36;
pub const COLOR_CARD: u32 = 0x2B3037;
pub const COLOR_INPUT_BG: u32 = 0x20242A;
pub const COLOR_INPUT_BORDER: u32 = 0x505863;
pub const COLOR_EDGE: u32 = 0x181B21;
pub const COLOR_BORDER_SUBTLE: u32 = 0x464F5D;
pub const COLOR_BORDER_DOCK: u32 = 0x555D67;
pub const COLOR_SPLITTER: u32 = 0x19212B;

// Text & accents
pub const COLOR_TEXT_PRIMARY: u32 = 0xE1E5EC;
pub const COLOR_TEXT_BRIGHT: u32 = 0xF1F5FA;
pub const COLOR_TEXT_MUTED: u32 = 0xAAB2BF;
pub const COLOR_ACCENT: u32 = 0x68BAFF;
pub const COLOR_ACCENT_STRONG: u32 = 0x58BAFF;
pub const COLOR_PRIMARY_BTN: u32 = 0x246B9E;
pub const COLOR_PRIMARY_BORDER: u32 = 0x64A7D9;
pub const COLOR_SELECTED_ROW: u32 = 0x245272;
pub const COLOR_HOVER_BG: u32 = 0x46515F;

// App menu crimson button
pub const COLOR_APP_MENU_TOP: u32 = 0xE63D47;
pub const COLOR_APP_MENU_BOT: u32 = 0xA61B2B;
pub const COLOR_APP_MENU_EDGE: u32 = 0x76202A;

// Ribbon & Document Bar
pub const COLOR_RIBBON_TAB_BAR: u32 = 0x272B31;
pub const COLOR_RIBBON_TAB_ACTIVE: u32 = 0x3A4049;
pub const COLOR_RIBBON_TOP: u32 = 0x363C44;
pub const COLOR_RIBBON_BOT: u32 = 0x30363E;
pub const COLOR_DOC_BAR: u32 = 0x20242B;
pub const COLOR_DOC_TAB_INACTIVE: u32 = 0x2B3038;
pub const COLOR_DOC_TAB_ACTIVE: u32 = 0x3F4855;
pub const COLOR_DOC_TAB_ACCENT: u32 = 0x63B8EE;

// Palette Docking & Rails
pub const COLOR_DOCK_COL: u32 = 0x282D34;
pub const COLOR_DOCK_TITLE: u32 = 0x3C434D;
pub const COLOR_DOCK_TAB_STRIP: u32 = 0x20242A;
pub const COLOR_DOCK_TAB_ACTIVE: u32 = 0x3B424C;
pub const COLOR_DOCK_TAB_ACCENT: u32 = 0x62BBF5;
pub const COLOR_RAIL_BG: u32 = 0x252A31;
pub const COLOR_RAIL_BTN: u32 = 0x333A44;
pub const COLOR_RAIL_ACTIVE: u32 = 0x3A5168;

// Command Line, Layout Bar & Status Bar
pub const COLOR_CMD_BG: u32 = 0x282D35;
pub const COLOR_CMD_INPUT_BG: u32 = 0x343C48;
pub const COLOR_CMD_INPUT_BORDER: u32 = 0x444C59;
pub const COLOR_CMD_PROMPT: u32 = 0x8BB7DC;
pub const COLOR_CMD_ERR: u32 = 0xFF9FA9;
pub const COLOR_CMD_OK: u32 = 0x9AD3B0;
pub const COLOR_CMD_ECHO: u32 = 0xA4CCED;

pub const COLOR_LAYOUT_BAR: u32 = 0x242A33;
pub const COLOR_LAYOUT_ACTIVE: u32 = 0x3C4857;
pub const COLOR_LAYOUT_ACCENT: u32 = 0x6DBAF0;

pub const COLOR_STATUS_BAR: u32 = 0x252B34;
pub const COLOR_STATUS_BTN_OFF: u32 = 0x2B323D;
pub const COLOR_STATUS_BTN_ON: u32 = 0x196593;
pub const COLOR_STATUS_BTN_ON_BORDER: u32 = 0x2E82B6;
pub const COLOR_STATUS_LOCK_ON: u32 = 0x745C27;
pub const COLOR_STATUS_LOCK_BORDER: u32 = 0xAA8947;
pub const COLOR_STATUS_LOCAL: u32 = 0x78BF96;

// Viewport & Overlays
pub const COLOR_VIEWPORT_BG: u32 = 0x20272F;
pub const COLOR_VIEW_NOTICE_BG: u32 = 0x72592B;
pub const COLOR_VIEW_NOTICE_BORDER: u32 = 0xB39255;
pub const COLOR_TOAST_BG: u32 = 0x422E32;
pub const COLOR_TOAST_BORDER: u32 = 0xBA7B82;
pub const COLOR_TOAST_TEXT: u32 = 0xFFD5D9;
pub const COLOR_CTX_MENU_BG: u32 = 0x333E4D;
pub const COLOR_CTX_MENU_BORDER: u32 = 0x718397;
pub const COLOR_DIALOG_BG: u32 = 0x303741;
pub const COLOR_DIALOG_HEADER: u32 = 0x414B58;
pub const COLOR_DIALOG_BORDER: u32 = 0x718398;
pub const COLOR_DYN_BG: u32 = 0xF0F3F7;
pub const COLOR_DYN_TEXT: u32 = 0x1B2531;
pub const COLOR_DYN_BORDER: u32 = 0x7A9BBB;

// Agent Workspace
pub const COLOR_AGENT_BG: u32 = 0x202630;
pub const COLOR_AGENT_PANEL: u32 = 0x272F3B;
pub const COLOR_AGENT_EDGE: u32 = 0x3C495B;
pub const COLOR_AGENT_TEXT: u32 = 0xE3EAF3;
pub const COLOR_AGENT_MUTED: u32 = 0x9DACC0;
pub const COLOR_AGENT_ACCENT: u32 = 0x7BCBFF;

// Semantic Ribbon Icon Tones (cad/ribbon.css:81-85)
pub const TONE_GEOMETRY: u32 = 0x94CCEB;
pub const TONE_MODIFY: u32 = 0xEDCF94;
pub const TONE_ANNOTATION: u32 = 0xC4B9EF;
pub const TONE_RESOURCE: u32 = 0xA3D5BC;
pub const TONE_UTILITY: u32 = 0xC4D0DE;

// Status / severity badges
pub const COLOR_OK_BG: u32 = 0x1F4635;
pub const COLOR_WARN_BG: u32 = 0x5C451C;
pub const COLOR_ERR_BG: u32 = 0x5E262E;
pub const COLOR_INFO_BG: u32 = 0x1D4A6E;

// 12-color topology component palette (cad/graph-visualization.mjs:3)
pub const GRAPH_COMPONENT_PALETTE: [u32; 12] = [
    0x5BC0EB, 0xFFBA49, 0x9BC53D, 0xE879B9, 0xA99AF5, 0x48D6BB, 0xFA9075, 0xA8C5FF, 0xD6D16E,
    0xC39C79, 0x75CFEC, 0xF7A8A8,
];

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
