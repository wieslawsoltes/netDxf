use crate::viewport_control::CadViewportControl;
use ferroribbon::controls::Ribbon;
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
    OpenFile,
    SaveFile,
    CommandSearch,
    SamplePicker,
    DraftingSettings,
    HatchSettings,
    LayerStateTransfer,
    WorkspaceTransfer,
    BlockManagerDialog,
    CommandTextWindow,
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
    pub rename_block_new: Signal<String>,
    pub explorer_filter: Signal<String>,
    pub symbol_filter: Signal<String>,
    pub symbol_discipline_filter: Signal<String>,
    pub prop_edit_name: Signal<String>,
    pub prop_edit_value: Signal<String>,
    pub new_snapshot_name: Signal<String>,
    pub new_workspace_name: Signal<String>,
    pub transfer_json_input: Signal<String>,
    pub las_state_name: Signal<String>,
    pub las_payload_input: Signal<String>,
    pub agent_prompt_input: Signal<String>,
    pub mcp_tool_name: Signal<String>,
    pub mcp_args_input: Signal<String>,
    pub external_host_path: Signal<String>,
    pub text_draft_input: Signal<String>,
    pub attr_edit_id: Signal<String>,
    pub attr_edit_value: Signal<String>,
    pub workflow_name_input: Signal<String>,
    pub ref_root_input: Signal<String>,
    pub viewport_control: RefCell<Option<Ref<CadViewportControl>>>,
    pub ribbon_control: RefCell<Option<Ref<Ribbon>>>,
}

impl StudioAppState {
    pub fn new(initial_sample: &str, initial_file: Option<&str>) -> Rc<Self> {
        let mut ctrl = StudioController::new(initial_sample);
        let _ = ctrl.load_preferences_from_disk();
        if let Some(path) = initial_file
            && let Err(e) = ctrl.open_file_path(std::path::Path::new(path))
        {
            ctrl.log_error(e);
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
            rename_block_new: signal("RenamedBlock".to_string()),
            explorer_filter: signal(String::new()),
            symbol_filter: signal(String::new()),
            symbol_discipline_filter: signal("All".to_string()),
            prop_edit_name: signal("Layer".to_string()),
            prop_edit_value: signal("0".to_string()),
            new_snapshot_name: signal("Checkpoint1".to_string()),
            new_workspace_name: signal("My Workspace".to_string()),
            transfer_json_input: signal(String::new()),
            las_state_name: signal("State1".to_string()),
            las_payload_input: signal(String::new()),
            agent_prompt_input: signal(String::new()),
            mcp_tool_name: signal("shadow.drawing.stats".to_string()),
            mcp_args_input: signal("{}".to_string()),
            external_host_path: signal("shadow-agent-host".to_string()),
            text_draft_input: signal("NOTE".to_string()),
            attr_edit_id: signal(String::new()),
            attr_edit_value: signal(String::new()),
            workflow_name_input: signal("Session1".to_string()),
            ref_root_input: signal(String::new()),
            viewport_control: RefCell::new(None),
            ribbon_control: RefCell::new(None),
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

    /// Saves current UI & Ribbon preferences to `~/.config/netdxf-shadow-studio/preferences.json`.
    pub fn persist_preferences(&self) {
        let ribbon_json = self
            .ribbon_control
            .borrow()
            .as_ref()
            .and_then(|r| r.save_state_to_json().ok())
            .and_then(|s| s.to_utf8().ok());
        let mut ctrl = self.controller.borrow_mut();
        if ribbon_json.is_some() {
            ctrl.ribbon_state_json = ribbon_json;
        }
        let _ = ctrl.save_preferences_to_disk();
    }
}

/// Dark CAD Studio palette helpers (`studio.css` / `cad.css`).
pub fn solid_brush(a: u8, r: u8, g: u8, b: u8) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(Color::new(a, r, g, b)))
}

pub fn brush_bg_chrome() -> Rc<dyn IBrush> {
    solid_brush(0xFF, 0x1E, 0x22, 0x2B)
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

pub fn brush_warn_bg() -> Rc<dyn IBrush> {
    solid_brush(0xEE, 0x7C, 0x2D, 0x12)
}

pub fn brush_info_bg() -> Rc<dyn IBrush> {
    solid_brush(0xEE, 0x1E, 0x3A, 0x5F)
}

pub fn brush_ok_bg() -> Rc<dyn IBrush> {
    solid_brush(0xEE, 0x14, 0x53, 0x2D)
}
