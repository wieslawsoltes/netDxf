use crate::viewport_control::CadViewportControl;
use ferrodock_model::core::IFactory;
use ferroribbon::controls::Ribbon;
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::Ref;
use ferroui_cad_controls::theme;
use ferroui_controls::Window;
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
    LayerFilters,
    LinetypeManager,
    TextStyleManager,
    AnnotationScale,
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
    pub explorer_tree_mode: Signal<bool>,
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
    // Shadow Studio shell preferences & dock chrome signals
    pub cmd_history_open: Signal<bool>,
    pub status_show_labels: Signal<bool>,
    pub status_show_coords: Signal<bool>,
    pub lock_ui_mask: Signal<u8>,
    pub agent_dock_open: Signal<bool>,
    pub right_auto_hide: Signal<bool>,
    pub linetype_scale: Signal<f64>,
    pub annotation_scale: Signal<f64>,
    pub window: RefCell<Option<Ref<Window>>>,
    pub viewport_control: RefCell<Option<Ref<CadViewportControl>>>,
    pub ribbon_control: RefCell<Option<Ref<Ribbon>>>,
    pub dock_host: RefCell<Option<Rc<crate::dock_workspace::StudioDockHost>>>,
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
            explorer_tree_mode: signal(true),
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
            cmd_history_open: signal(true),
            status_show_labels: signal(false),
            status_show_coords: signal(true),
            lock_ui_mask: signal(0u8),
            agent_dock_open: signal(false),
            right_auto_hide: signal(false),
            linetype_scale: signal(1.0),
            annotation_scale: signal(1.0),
            window: RefCell::new(None),
            viewport_control: RefCell::new(None),
            ribbon_control: RefCell::new(None),
            dock_host: RefCell::new(None),
        })
    }

    /// Triggers a reactive UI refresh AND invalidates the custom CAD viewport canvas.
    pub fn refresh(&self) {
        self.rev.update(|r| *r += 1);
        self.invalidate_viewport();
        self.update_window_title();
    }

    /// Activates the current controller `active_palette` tab inside `FerroDock`.
    pub fn sync_dock_active_palette(&self) {
        let pid = self.controller.borrow().active_palette;
        if let Some(ref host) = *self.dock_host.borrow() {
            host.activate_palette(pid);
        }
    }

    /// Rebuilds the `FerroDock` workspace to reflect dock side (`Left`/`Right`/`Dual`) and
    /// independent Shadow Agent open state.
    pub fn sync_dock_layout(&self) {
        let (pid, side, pal_open, clean) = {
            let c = self.controller.borrow();
            (c.active_palette, c.palette_dock, c.palette_open, c.clean_screen)
        };
        let agent_open = self.agent_dock_open.get_untracked() && !clean;
        if let Some(ref host) = *self.dock_host.borrow() {
            if !pal_open || clean {
                host.rebuild_layout(pid, side, agent_open);
                if !pal_open || clean {
                    for p in [
                        netdxf_shadow_studio_ui::PaletteId::Properties,
                        netdxf_shadow_studio_ui::PaletteId::Layers,
                        netdxf_shadow_studio_ui::PaletteId::Blocks,
                        netdxf_shadow_studio_ui::PaletteId::Symbols,
                        netdxf_shadow_studio_ui::PaletteId::Explorer,
                        netdxf_shadow_studio_ui::PaletteId::Graph,
                        netdxf_shadow_studio_ui::PaletteId::References,
                        netdxf_shadow_studio_ui::PaletteId::Health,
                        netdxf_shadow_studio_ui::PaletteId::Modules,
                        netdxf_shadow_studio_ui::PaletteId::Workspaces,
                        netdxf_shadow_studio_ui::PaletteId::EditPreviews,
                        netdxf_shadow_studio_ui::PaletteId::Workflows,
                        netdxf_shadow_studio_ui::PaletteId::Diagnostics,
                    ] {
                        host.factory
                            .hide_dockable_by_id(crate::dock_workspace::palette_tool_id(p).to_string());
                    }
                }
            } else {
                host.rebuild_layout(pid, side, agent_open);
            }
        }
    }

    /// Toggles the independent Shadow Agent `FerroDock` pane.
    pub fn toggle_agent_dock(&self) {
        self.agent_dock_open.update(|v| *v = !*v);
        self.sync_dock_layout();
        self.refresh();
    }

    /// Resets `FerroDock` back to the default CAD workspace layout.
    pub fn reset_dock_layout(&self) {
        {
            let mut c = self.controller.borrow_mut();
            c.palette_open = true;
            c.clean_screen = false;
            c.palette_dock = netdxf_shadow_studio_ui::PaletteDockSide::Right;
            c.log_info("Reset FerroDock workspace layout to defaults.");
        }
        self.sync_dock_layout();
        self.refresh();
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

    pub fn update_window_title(&self) {
        if let Some(win) = self.window.borrow().as_ref() {
            let ctrl = self.controller.borrow();
            let doc = ctrl.active_doc();
            let dirty = if doc.dirty { " *" } else { "" };
            win.set_title(Some(format!("{}{} — netDxf Shadow Studio", doc.title, dirty)));
        }
    }

    pub fn execute_command(&self, raw: &str) {
        let upper = raw.trim().to_ascii_uppercase();
        if upper == "AGENTS" {
            self.toggle_agent_dock();
            return;
        }
        if upper == "DOCKRESET" || upper == "RESETDOCK" {
            self.reset_dock_layout();
            return;
        }
        let prev_pal = self.controller.borrow().active_palette;
        self.controller.borrow_mut().execute_command_line(raw);
        let next_pal = self.controller.borrow().active_palette;
        if next_pal != prev_pal {
            self.sync_dock_active_palette();
        }
        self.refresh();
    }

    pub fn toggle_lock_bit(&self, bit: u8) {
        self.lock_ui_mask.update(|m| *m ^= bit);
        let mask = self.lock_ui_mask.get_untracked();
        self.controller.borrow_mut().aids.lock_ui = mask != 0;
        self.refresh();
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

/// Exact Shadow Studio dark graphite palette helpers (`cad/cad.css` + `cad/workspace-shell.css`).
pub fn solid_brush(a: u8, r: u8, g: u8, b: u8) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(Color::new(a, r, g, b)))
}

pub fn brush_bg_root() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_BG_ROOT)
}

pub fn brush_bg_menubar() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_MENUBAR)
}

pub fn brush_bg_chrome() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_CHROME)
}

pub fn brush_bg_doc_bar() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_DOC_BAR)
}

pub fn brush_bg_panel() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_PANEL)
}

pub fn brush_bg_card() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_CARD)
}

pub fn brush_bg_cmd() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_CMD_BG)
}

pub fn brush_bg_cmd_input() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_CMD_INPUT_BG)
}

pub fn brush_bg_layout_bar() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_LAYOUT_BAR)
}

pub fn brush_bg_status_bar() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_STATUS_BAR)
}

pub fn brush_bg_agent() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_AGENT_BG)
}

pub fn brush_bg_agent_panel() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_AGENT_PANEL)
}

pub fn brush_border() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_EDGE)
}

pub fn brush_border_subtle() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_BORDER_SUBTLE)
}

pub fn brush_splitter() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_SPLITTER)
}

pub fn brush_accent() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_PRIMARY_BTN)
}

pub fn brush_accent_line() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_ACCENT)
}

pub fn brush_status_on() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_STATUS_BTN_ON)
}

pub fn brush_status_off() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_STATUS_BTN_OFF)
}

pub fn brush_lock_on() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_STATUS_LOCK_ON)
}

pub fn brush_text_primary() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_TEXT_PRIMARY)
}

pub fn brush_text_bright() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_TEXT_BRIGHT)
}

pub fn brush_text_muted() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_TEXT_MUTED)
}

pub fn brush_text_accent() -> Rc<dyn IBrush> {
    theme::brush_rgb(theme::COLOR_ACCENT)
}

pub fn brush_warn_bg() -> Rc<dyn IBrush> {
    theme::brush_argb(0xEE, theme::COLOR_VIEW_NOTICE_BG)
}

pub fn brush_info_bg() -> Rc<dyn IBrush> {
    theme::brush_argb(0xEE, theme::COLOR_INFO_BG)
}

pub fn brush_ok_bg() -> Rc<dyn IBrush> {
    theme::brush_argb(0xEE, theme::COLOR_OK_BG)
}
