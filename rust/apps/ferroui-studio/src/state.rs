use crate::viewport_control::CadViewportControl;
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::Ref;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::StudioController;
use std::cell::RefCell;
use std::rc::Rc;

/// Active modal dialog overlay in the FerroUI Studio window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioModal {
    None,
    FileMenu,
    OpenFile,
    SaveFile,
    CommandSearch,
    SamplePicker,
    DraftingSettings,
    Help,
}

/// Shared reactive application state bridging `StudioController` and all FerroUI views.
pub struct StudioAppState {
    pub controller: RefCell<StudioController>,
    pub rev: Signal<u64>,
    pub cursor_text: Signal<String>,
    pub modal: Signal<StudioModal>,
    pub cmd_input: Signal<String>,
    pub cmd_search_query: Signal<String>,
    pub file_path_input: Signal<String>,
    pub layer_filter: Signal<String>,
    pub new_layer_name: Signal<String>,
    pub new_block_name: Signal<String>,
    pub explorer_filter: Signal<String>,
    pub symbol_filter: Signal<String>,
    pub prop_edit_name: Signal<String>,
    pub prop_edit_value: Signal<String>,
    pub new_snapshot_name: Signal<String>,
    pub new_workspace_name: Signal<String>,
    pub agent_prompt_input: Signal<String>,
    pub mcp_tool_name: Signal<String>,
    pub mcp_args_input: Signal<String>,
    pub external_host_path: Signal<String>,
    pub text_draft_input: Signal<String>,
    pub viewport_control: RefCell<Option<Ref<CadViewportControl>>>,
}

impl StudioAppState {
    pub fn new(initial_sample: &str, initial_file: Option<&str>) -> Rc<Self> {
        let mut ctrl = StudioController::new(initial_sample);
        if let Some(path) = initial_file {
            if let Err(e) = ctrl.open_file_path(std::path::Path::new(path)) {
                ctrl.log_error(e);
            }
        }
        Rc::new(Self {
            controller: RefCell::new(ctrl),
            rev: signal(0u64),
            cursor_text: signal("0.0000, 0.0000, 0.0000".to_string()),
            modal: signal(StudioModal::None),
            cmd_input: signal(String::new()),
            cmd_search_query: signal(String::new()),
            file_path_input: signal(initial_file.unwrap_or("drawing.dxf").to_string()),
            layer_filter: signal(String::new()),
            new_layer_name: signal("NEW_LAYER".to_string()),
            new_block_name: signal("CustomBlock".to_string()),
            explorer_filter: signal(String::new()),
            symbol_filter: signal(String::new()),
            prop_edit_name: signal("Layer".to_string()),
            prop_edit_value: signal("0".to_string()),
            new_snapshot_name: signal("Checkpoint1".to_string()),
            new_workspace_name: signal("My Workspace".to_string()),
            agent_prompt_input: signal(String::new()),
            mcp_tool_name: signal("shadow.drawing.stats".to_string()),
            mcp_args_input: signal("{}".to_string()),
            external_host_path: signal("shadow-agent-host".to_string()),
            text_draft_input: signal("NOTE".to_string()),
            viewport_control: RefCell::new(None),
        })
    }

    /// Triggers a reactive UI refresh AND invalidates the custom CAD viewport canvas.
    pub fn refresh(&self) {
        self.rev.update(|r| *r += 1);
        self.invalidate_viewport();
    }

    /// Repaints the CAD viewport canvas without rebuilding the chrome/palette tree.
    pub fn invalidate_viewport(&self) {
        if let Some(ref vp) = *self.viewport_control.borrow() {
            vp.invalidate_visual();
        }
    }

    pub fn update_cursor_hud(&self) {
        let w = self.controller.borrow().cursor_world;
        self.cursor_text
            .set(format!("{:.4}, {:.4}, {:.4}", w.x, w.y, w.z));
    }
}

/// Dark CAD Studio palette helpers (`studio.css` / `cad.css`).
pub fn solid_brush(a: u8, r: u8, g: u8, b: u8) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(Color::new(a, r, g, b)))
}

pub fn brush_bg_chrome() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x1E, 0x22, 0x2B)
}

pub fn brush_bg_ribbon() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x24, 0x29, 0x34)
}

pub fn brush_bg_panel() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x1A, 0x1D, 0x24)
}

pub fn brush_bg_card() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x26, 0x2C, 0x38)
}

pub fn brush_border() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x38, 0x40, 0x52)
}

pub fn brush_accent() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x3B, 0x82, 0xF6)
}

pub fn brush_text_primary() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0xEC, 0xF0, 0xF7)
}

pub fn brush_text_muted() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x9C, 0xA8, 0xBC)
}

pub fn brush_text_accent() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x60, 0xA5, 0xFA)
}
