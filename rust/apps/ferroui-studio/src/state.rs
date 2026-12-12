use crate::viewport_control::CadViewportControl;
use ferrodock_model::core::IFactory;
use ferroribbon::controls::{Ribbon, RibbonTitleBar, RibbonZoomControl};
use ferroui_base::input::Key;
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::platform::storage::{
    FilePickerFileType, FilePickerOpenOptions, FilePickerSaveOptions, IStorageItem,
    IStorageProvider,
};
use ferroui_base::threading::{Dispatcher, DispatcherPriority, DispatcherTimer};
use ferroui_base::{Ref, WeakRef};
use ferroui_cad_controls::theme;
use ferroui_controls::{TopLevel, Window};
use ferroui_view::prelude::*;
use netdxf::header::DxfVersion;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
use netdxf_shadow_studio_ui::StudioController;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

ferroui_base::ferro_thread_local! {
    static UI_THREAD_STATE: RefCell<Option<Weak<StudioAppState>>> = const { RefCell::new(None) };
}

pub fn register_ui_thread_state(state: &Rc<StudioAppState>) {
    UI_THREAD_STATE.with(|slot| {
        *slot.borrow_mut() = Some(Rc::downgrade(state));
    });
}

pub fn with_ui_thread_state(f: impl FnOnce(&Rc<StudioAppState>)) {
    let strong = UI_THREAD_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade));
    if let Some(state) = strong {
        f(&state);
    }
}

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
    QuickSelect,
    DrawingUnits,
    DimensionStyleManager,
    PageSetup,
    RenameLayout,
    ScriptRunner,
    SystemVariables,
    DrawingProperties,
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
    pub cmd_line_visible: Signal<bool>,
    pub cmd_ac_index: Signal<usize>,
    pub cmd_ac_navigated: Signal<bool>,
    pub cmd_history_browsing: Signal<bool>,
    pub cmd_search_index: Signal<usize>,
    pub cmd_log_filter: Signal<String>,
    pub script_text: Signal<String>,
    pub script_status_summary: Signal<String>,
    pub sysvar_filter: Signal<String>,
    pub sysvar_selected: Signal<String>,
    pub sysvar_edit_value: Signal<String>,
    pub dwg_props_title: Signal<String>,
    pub dwg_props_subject: Signal<String>,
    pub dwg_props_author: Signal<String>,
    pub dwg_props_keywords: Signal<String>,
    pub dwg_props_comments: Signal<String>,
    pub layer_rename_input: Signal<String>,
    pub block_filter: Signal<String>,
    pub osnap_override_menu_pos: Signal<Option<(f64, f64)>>,
    pub show_menu_bar: Signal<bool>,
    pub status_show_labels: Signal<bool>,
    pub status_show_coords: Signal<bool>,
    pub coords_mode: Signal<u8>,
    pub units_format: Signal<String>,
    pub units_precision: Signal<usize>,
    pub quick_props_enabled: Signal<bool>,
    pub prop_type_filter: Signal<String>,
    pub selected_prop_name: Signal<String>,
    pub collapsed_prop_categories: Signal<BTreeSet<String>>,
    pub layer_filter_preset: Signal<String>,
    pub layer_invert_filter: Signal<bool>,
    pub rename_layout_target: Signal<String>,
    pub rename_layout_input: Signal<String>,
    pub qselect_entity_type: Signal<String>,
    pub qselect_property: Signal<String>,
    pub qselect_operator: Signal<String>,
    pub qselect_value: Signal<String>,
    pub qselect_include: Signal<bool>,
    pub dim_text_height: Signal<String>,
    pub dim_arrow_size: Signal<String>,
    pub plot_paper_size: Signal<String>,
    pub plot_orientation: Signal<String>,
    pub plot_scale: Signal<String>,
    pub plot_style: Signal<String>,
    pub hatch_scale_input: Signal<String>,
    pub hatch_angle_input: Signal<String>,
    pub custom_anno_paper: Signal<String>,
    pub custom_anno_drawing: Signal<String>,
    pub ltscale_input: Signal<String>,
    pub viewport_show_viewcube: Signal<bool>,
    pub viewport_show_navbar: Signal<bool>,
    pub viewport_show_ucs: Signal<bool>,
    pub recent_files: Signal<Vec<String>>,
    pub agent_file_path: Signal<String>,
    pub agent_file_content: Signal<String>,
    pub lock_ui_mask: Signal<u8>,
    pub agent_dock_open: Signal<bool>,
    pub linetype_scale: Signal<f64>,
    pub annotation_scale: Signal<f64>,
    pub zoom_syncing: Cell<bool>,
    pub shutting_down: Cell<bool>,
    last_hud_sync: Cell<Option<Instant>>,
    last_wheel_chrome_sync: Cell<Option<Instant>>,
    hud_trailing_pending: Cell<bool>,
    wheel_chrome_trailing_pending: Cell<bool>,
    pub top_level: RefCell<Option<Ref<TopLevel>>>,
    pub window: RefCell<Option<Ref<Window>>>,
    pub viewport_control: RefCell<Option<Ref<CadViewportControl>>>,
    pub viewport_controls: RefCell<Vec<WeakRef<CadViewportControl>>>,
    pub ribbon_control: RefCell<Option<Ref<Ribbon>>>,
    pub title_bar_control: RefCell<Option<Ref<RibbonTitleBar>>>,
    pub zoom_control: RefCell<Option<Ref<RibbonZoomControl>>>,
    pub dock_host: RefCell<Option<Rc<crate::dock_workspace::StudioDockHost>>>,
}

impl StudioAppState {
    pub fn new(initial_sample: &str, initial_file: Option<&str>) -> Rc<Self> {
        let mut ctrl = StudioController::new(initial_sample);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = ctrl.load_preferences_from_disk();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = initial_file
            && let Err(e) = ctrl.open_file_path(std::path::Path::new(path))
        {
            ctrl.log_error(e);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = initial_file;
        let initial_menu_bar = ctrl.aids.show_menu_bar;
        let initial_cmd_vis = ctrl.command_line_visible;
        let mut initial_recents = ctrl.recent_files.clone();
        if let Some(path) = initial_file {
            initial_recents.retain(|existing| existing != path);
            initial_recents.insert(0, path.to_string());
            initial_recents.truncate(10);
            ctrl.recent_files = initial_recents.clone();
        }
        let state = Rc::new(Self {
            controller: RefCell::new(ctrl),
            rev: signal(0u64),
            cursor_text: signal("0.0000, 0.0000, 0.0000".to_string()),
            modal: signal(StudioModal::None),
            cmd_input: signal(String::new()),
            cmd_search_query: signal(String::new()),
            file_path_input: signal(initial_file.unwrap_or("drawing.dxf").to_string()),
            layer_filter: signal(String::new()),
            new_layer_name: signal(String::new()),
            new_block_name: signal(String::new()),
            rename_block_new: signal(String::new()),
            explorer_filter: signal(String::new()),
            explorer_tree_mode: signal(true),
            symbol_filter: signal(String::new()),
            symbol_discipline_filter: signal("all".to_string()),
            new_snapshot_name: signal(String::new()),
            new_workspace_name: signal(String::new()),
            transfer_json_input: signal(String::new()),
            las_state_name: signal(String::new()),
            las_payload_input: signal(String::new()),
            agent_prompt_input: signal(String::new()),
            mcp_tool_name: signal("shadow.drawing.stats".to_string()),
            mcp_args_input: signal("{}".to_string()),
            external_host_path: signal("shadow-agent-host".to_string()),
            text_draft_input: signal("NOTE".to_string()),
            attr_edit_id: signal(String::new()),
            attr_edit_value: signal(String::new()),
            workflow_name_input: signal(String::new()),
            ref_root_input: signal(String::new()),
            cmd_history_open: signal(true),
            cmd_line_visible: signal(initial_cmd_vis),
            cmd_ac_index: signal(0usize),
            cmd_ac_navigated: signal(false),
            cmd_history_browsing: signal(false),
            cmd_search_index: signal(0usize),
            cmd_log_filter: signal(String::new()),
            script_text: signal(
                netdxf_shadow_studio_ui::built_in_sample_scripts()
                    .first()
                    .map(|s| s.source.to_string())
                    .unwrap_or_default(),
            ),
            script_status_summary: signal("Ready — load a sample or enter .scr commands below.".to_string()),
            sysvar_filter: signal(String::new()),
            sysvar_selected: signal("FILLETRAD".to_string()),
            sysvar_edit_value: signal("2.0".to_string()),
            dwg_props_title: signal(String::new()),
            dwg_props_subject: signal(String::new()),
            dwg_props_author: signal(String::new()),
            dwg_props_keywords: signal(String::new()),
            dwg_props_comments: signal(String::new()),
            layer_rename_input: signal(String::new()),
            block_filter: signal(String::new()),
            osnap_override_menu_pos: signal(None),
            show_menu_bar: signal(initial_menu_bar),
            status_show_labels: signal(false),
            status_show_coords: signal(true),
            coords_mode: signal(0u8),
            units_format: signal("Decimal".to_string()),
            units_precision: signal(4usize),
            quick_props_enabled: signal(false),
            prop_type_filter: signal("All".to_string()),
            selected_prop_name: signal("Drawing".to_string()),
            collapsed_prop_categories: signal(BTreeSet::new()),
            layer_filter_preset: signal("All".to_string()),
            layer_invert_filter: signal(false),
            rename_layout_target: signal(String::new()),
            rename_layout_input: signal(String::new()),
            qselect_entity_type: signal("All".to_string()),
            qselect_property: signal("Layer".to_string()),
            qselect_operator: signal("= Equals".to_string()),
            qselect_value: signal("0".to_string()),
            qselect_include: signal(true),
            dim_text_height: signal("2.5".to_string()),
            dim_arrow_size: signal("2.0".to_string()),
            plot_paper_size: signal("ISO A3 (420 × 297 mm)".to_string()),
            plot_orientation: signal("Landscape".to_string()),
            plot_scale: signal("Fit to Paper".to_string()),
            plot_style: signal("monochrome.ctb".to_string()),
            hatch_scale_input: signal("1.0".to_string()),
            hatch_angle_input: signal("0".to_string()),
            custom_anno_paper: signal("1".to_string()),
            custom_anno_drawing: signal("1".to_string()),
            ltscale_input: signal("1.0".to_string()),
            viewport_show_viewcube: signal(true),
            viewport_show_navbar: signal(true),
            viewport_show_ucs: signal(true),
            recent_files: signal(initial_recents),
            agent_file_path: signal("notes/drawing-checklist.md".to_string()),
            agent_file_content: signal(
                "# CAD Review Checklist\n- Verify layer standards and linetypes\n- Check orphan/health diagnostics\n- Validate block attributes (ATTSYNC)\n"
                    .to_string(),
            ),
            lock_ui_mask: signal(0u8),
            agent_dock_open: signal(false),
            linetype_scale: signal(1.0),
            annotation_scale: signal(1.0),
            zoom_syncing: Cell::new(false),
            shutting_down: Cell::new(false),
            last_hud_sync: Cell::new(None),
            last_wheel_chrome_sync: Cell::new(None),
            hud_trailing_pending: Cell::new(false),
            wheel_chrome_trailing_pending: Cell::new(false),
            top_level: RefCell::new(None),
            window: RefCell::new(None),
            viewport_control: RefCell::new(None),
            viewport_controls: RefCell::new(Vec::new()),
            ribbon_control: RefCell::new(None),
            title_bar_control: RefCell::new(None),
            zoom_control: RefCell::new(None),
            dock_host: RefCell::new(None),
        });
        register_ui_thread_state(&state);
        state
    }

    /// Triggers a reactive UI refresh AND invalidates the custom CAD viewport canvas,
    /// syncing controller system variables back into reactive UI signals.
    pub fn refresh(&self) {
        if self.shutting_down.get() {
            return;
        }
        let (
            menu_bar_vis,
            cmd_vis,
            lt_scale,
            anno_scale,
            units_fmt,
            units_prec,
            coords_m,
            lock_mask,
            qp_on,
            dim_txt,
            dim_asz,
        ) = {
            let c = self.controller.borrow();
            (
                c.aids.show_menu_bar,
                c.command_line_visible,
                c.linetype_scale,
                c.annotation_scale,
                c.units_format.clone(),
                c.units_precision as usize,
                c.coords_mode,
                c.lock_ui_mask,
                c.quick_props_enabled,
                c.dim_text_height,
                c.dim_arrow_size,
            )
        };
        if self.show_menu_bar.get_untracked() != menu_bar_vis {
            self.show_menu_bar.set(menu_bar_vis);
        }
        if self.cmd_line_visible.get_untracked() != cmd_vis {
            self.cmd_line_visible.set(cmd_vis);
        }
        if (self.linetype_scale.get_untracked() - lt_scale).abs() > 1e-6 {
            self.linetype_scale.set(lt_scale);
            self.ltscale_input.set(format!("{lt_scale:.2}"));
        }
        if (self.annotation_scale.get_untracked() - anno_scale).abs() > 1e-6 {
            self.annotation_scale.set(anno_scale);
        }
        if self.units_format.get_untracked() != units_fmt {
            self.units_format.set(units_fmt);
        }
        if self.units_precision.get_untracked() != units_prec {
            self.units_precision.set(units_prec);
        }
        if self.coords_mode.get_untracked() != coords_m {
            self.coords_mode.set(coords_m);
        }
        if self.lock_ui_mask.get_untracked() != lock_mask {
            self.lock_ui_mask.set(lock_mask);
            let host = self.dock_host.borrow().clone();
            if let Some(host) = host {
                host.set_lock_policy(lock_mask);
            }
        }
        if self.quick_props_enabled.get_untracked() != qp_on {
            self.quick_props_enabled.set(qp_on);
        }
        let dim_txt_s = format!("{dim_txt:.2}");
        if self.dim_text_height.get_untracked() != dim_txt_s {
            self.dim_text_height.set(dim_txt_s);
        }
        let dim_asz_s = format!("{dim_asz:.2}");
        if self.dim_arrow_size.get_untracked() != dim_asz_s {
            self.dim_arrow_size.set(dim_asz_s);
        }
        self.rev.update(|r| *r += 1);
        self.sync_dock_documents();
        self.invalidate_viewport();
        self.sync_zoom_control();
        self.update_window_title();
    }

    /// Synchronizes open CAD drawings (`StudioController::documents`) with live FerroDock
    /// `Document` tabs without disturbing floating or split document windows.
    pub fn sync_dock_documents(&self) {
        if self.shutting_down.get() {
            return;
        }
        let host = self.dock_host.borrow().clone();
        if let Some(host) = host {
            host.sync_documents(self);
        }
    }

    /// Registers a live `CadViewportControl` so multi-document split/floating viewports all repaint.
    pub fn register_viewport(&self, vp: &Ref<CadViewportControl>) {
        let mut list = self.viewport_controls.borrow_mut();
        list.retain(|w| w.upgrade().is_some());
        if !list.iter().any(|w| w.upgrade().is_some_and(|existing| existing == *vp)) {
            list.push(vp.downgrade());
        }
    }

    /// Safely mutates the `StudioController` without panicking on re-entrant UI callbacks.
    pub fn with_ctrl_mut<R>(&self, f: impl FnOnce(&mut StudioController) -> R) -> Option<R> {
        self.controller.try_borrow_mut().ok().map(|mut c| f(&mut c))
    }

    /// Two-way sync from viewport zoom to the status bar `RibbonZoomControl` without feedback loops.
    pub fn sync_zoom_control(&self) {
        self.last_wheel_chrome_sync.set(Some(Instant::now()));
        let zc = self.zoom_control.borrow().clone();
        if let Some(zc) = zc
            && let Ok(ctrl) = self.controller.try_borrow()
        {
            let zoom = ctrl.active_doc().viewport.zoom;
            drop(ctrl);
            if zoom.is_finite() && zoom > 0.0 {
                let pct = (100.0 * zoom.powf(0.45)).clamp(10.0, 500.0);
                if (zc.value() - pct).abs() > 0.5 {
                    self.zoom_syncing.set(true);
                    zc.set_numeric_value(pct);
                    self.zoom_syncing.set(false);
                }
            }
        }
    }

    /// Coalesced/throttled status-bar HUD & zoom slider sync during rapid wheel/trackpad bursts
    /// so pointer-wheel ticks only invalidate `CadViewportControl` instead of repainting chrome
    /// synchronously every tick.
    pub fn sync_wheel_chrome_throttled(self: &Rc<Self>) {
        if self.shutting_down.get() {
            return;
        }
        const WHEEL_CHROME_THROTTLE: Duration = Duration::from_millis(45);
        let now = Instant::now();
        if self
            .last_wheel_chrome_sync
            .get()
            .is_none_or(|t| now.saturating_duration_since(t) >= WHEEL_CHROME_THROTTLE)
        {
            self.update_cursor_hud();
            self.sync_zoom_control();
            return;
        }
        if !self.wheel_chrome_trailing_pending.get() {
            self.wheel_chrome_trailing_pending.set(true);
            let weak = Rc::downgrade(self);
            DispatcherTimer::run_once(
                move || {
                    if let Some(s) = weak.upgrade() {
                        s.wheel_chrome_trailing_pending.set(false);
                        if !s.shutting_down.get() {
                            s.update_cursor_hud();
                            s.sync_zoom_control();
                        }
                    }
                },
                WHEEL_CHROME_THROTTLE,
                DispatcherPriority::NORMAL,
            )
            .detach();
        }
    }

    /// Activates the current controller `active_palette` tab inside `FerroDock`, ensuring
    /// palettes are visible if previously hidden or in Clean Screen mode.
    pub fn sync_dock_active_palette(&self) {
        let (pid, need_unhide) = {
            let mut c = self.controller.borrow_mut();
            let hidden = !c.palette_open || c.clean_screen;
            if hidden {
                c.palette_open = true;
                c.clean_screen = false;
            }
            (c.active_palette, hidden)
        };
        if need_unhide {
            self.sync_dock_layout();
            return;
        }
        let host = self.dock_host.borrow().clone();
        if let Some(host) = host {
            host.activate_palette(pid);
        }
    }

    /// Rebuilds the `FerroDock` workspace to reflect active workspace profile, dock side
    /// (`Left`/`Right`/`Dual`), and independent Shadow Agent open state.
    pub fn sync_dock_layout(&self) {
        let (ws_name, pid, side, pal_open, clean) = {
            let c = self.controller.borrow();
            (
                c.active_workspace_name.clone(),
                c.active_palette,
                c.palette_dock,
                c.palette_open,
                c.clean_screen,
            )
        };
        if ws_name.eq_ignore_ascii_case("Agents & Automation") && !clean {
            self.agent_dock_open.set(true);
        }
        let agent_open = self.agent_dock_open.get_untracked() && !clean;
        let lock_mask = self.lock_ui_mask.get_untracked();
        let host = self.dock_host.borrow().clone();
        if let Some(host) = host {
            if !pal_open || clean {
                host.rebuild_layout(&ws_name, pid, side, agent_open);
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
            } else {
                host.rebuild_layout(&ws_name, pid, side, agent_open);
            }
            host.set_lock_policy(lock_mask);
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
            c.palette_dock = netdxf_shadow_studio_ui::PaletteDockSide::Left;
            c.log_info("Reset FerroDock workspace layout to defaults.");
        }
        self.sync_dock_layout();
        self.refresh();
    }

    /// Repaints all live CAD viewport canvases (docked, split, and floating) without rebuilding chrome.
    pub fn invalidate_viewport(&self) {
        let vp = self.viewport_control.borrow().clone();
        if let Some(vp) = vp {
            vp.invalidate_visual();
        }
        let mut list = self.viewport_controls.borrow_mut();
        list.retain(|w| {
            if let Some(ctrl) = w.upgrade() {
                ctrl.invalidate_visual();
                true
            } else {
                false
            }
        });
    }

    pub fn update_cursor_hud(&self) {
        self.last_hud_sync.set(Some(Instant::now()));
        if !self.status_show_coords.get_untracked() {
            return;
        }
        let mode = self.coords_mode.get_untracked();
        let next = if mode == 2 {
            "Coords: OFF".to_string()
        } else {
            let units_fmt = self.units_format.get_untracked();
            let prec = self.units_precision.get_untracked();
            let (w, last_pt) = {
                let Ok(c) = self.controller.try_borrow() else {
                    return;
                };
                (c.cursor_world, c.tool_points.last().copied())
            };
            if mode == 1
                && let Some(anchor) = last_pt
            {
                let d = w - anchor;
                let dist = (d.x * d.x + d.y * d.y).sqrt();
                let ang = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                let dist_str = format_linear_units(dist, &units_fmt, prec.min(3));
                format!("@{dist_str} < {ang:.1}°")
            } else {
                let xs = format_linear_units(w.x, &units_fmt, prec);
                let ys = format_linear_units(w.y, &units_fmt, prec);
                let zs = format_linear_units(w.z, &units_fmt, prec);
                format!("{xs}, {ys}, {zs}")
            }
        };
        if self.cursor_text.get_untracked() != next {
            self.cursor_text.set(next);
        }
    }

    /// Throttled (~30Hz) cursor coordinate HUD sync with guaranteed trailing update so 120Hz
    /// mouse moves don't re-layout the status bar every frame.
    pub fn update_cursor_hud_throttled(self: &Rc<Self>) {
        if self.shutting_down.get() || !self.status_show_coords.get_untracked() {
            return;
        }
        const HUD_THROTTLE: Duration = Duration::from_millis(33);
        let now = Instant::now();
        if self
            .last_hud_sync
            .get()
            .is_none_or(|t| now.saturating_duration_since(t) >= HUD_THROTTLE)
        {
            self.update_cursor_hud();
            return;
        }
        if !self.hud_trailing_pending.get() {
            self.hud_trailing_pending.set(true);
            let weak = Rc::downgrade(self);
            DispatcherTimer::run_once(
                move || {
                    if let Some(s) = weak.upgrade() {
                        s.hud_trailing_pending.set(false);
                        if !s.shutting_down.get() {
                            s.update_cursor_hud();
                        }
                    }
                },
                HUD_THROTTLE,
                DispatcherPriority::NORMAL,
            )
            .detach();
        }
    }

    pub fn update_window_title(&self) {
        let win = self.window.borrow().clone();
        if let Some(win) = win {
            let title = {
                let ctrl = self.controller.borrow();
                let doc = ctrl.active_doc();
                let dirty = if doc.dirty { " *" } else { "" };
                format!("{}{} — netDxf Shadow Studio", doc.title, dirty)
            };
            win.set_title(Some(title));
        }
    }

    /// Computes export PNG pixel dimensions from the active Page Setup paper size & orientation.
    pub fn plot_png_dimensions(&self) -> (u32, u32) {
        let paper = self.plot_paper_size.get_untracked();
        let orient = self.plot_orientation.get_untracked();
        let (w, h) = if paper.contains("A4") {
            (1754u32, 1240u32)
        } else if paper.contains("A3") {
            (2480, 1754)
        } else if paper.contains("A2") {
            (2800, 1980)
        } else if paper.contains("ANSI B") {
            (2200, 1424)
        } else if paper.contains("ARCH D") {
            (2700, 1800)
        } else {
            (1600, 1000)
        };
        if orient.eq_ignore_ascii_case("Portrait") {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Drains `PendingUiAction` items queued by headless `StudioController::execute_command_line`
    /// so every command typed in the Command Bar, Ribbon, Search, or Script shares one unified pipeline.
    pub fn drain_pending_ui_actions(&self) {
        let actions = self.controller.borrow_mut().take_pending_ui_actions();
        for action in actions {
            use netdxf_shadow_studio_ui::PendingUiAction;
            match action {
                PendingUiAction::OpenDialog(name) => match name {
                    "CommandSearch" => self.modal.set(StudioModal::CommandSearch),
                    "Units" => self.modal.set(StudioModal::DrawingUnits),
                    "DimStyle" => self.modal.set(StudioModal::DimensionStyleManager),
                    "Linetype" => self.modal.set(StudioModal::LinetypeManager),
                    "TextStyle" => self.modal.set(StudioModal::TextStyleManager),
                    "PageSetup" | "Plot" => self.modal.set(StudioModal::PageSetup),
                    "DraftingSettings" => self.modal.set(StudioModal::DraftingSettings),
                    "ScriptRunner" => self.modal.set(StudioModal::ScriptRunner),
                    "SystemVariables" => self.modal.set(StudioModal::SystemVariables),
                    "DrawingProperties" => {
                        let dp = self.controller.borrow().drawing_props.clone();
                        self.dwg_props_title.set(dp.title);
                        self.dwg_props_subject.set(dp.subject);
                        self.dwg_props_author.set(dp.author);
                        self.dwg_props_keywords.set(dp.keywords);
                        self.dwg_props_comments.set(dp.comments);
                        self.modal.set(StudioModal::DrawingProperties);
                    }
                    "CommandTextWindow" => self.modal.set(StudioModal::CommandTextWindow),
                    "LayerStates" => self.modal.set(StudioModal::LayerStateTransfer),
                    "BlockManager" | "Attributes" => {
                        self.modal.set(StudioModal::BlockManagerDialog)
                    }
                    "Help" => self.modal.set(StudioModal::Help),
                    "LayerManager" => {
                        self.sync_dock_active_palette();
                    }
                    _ => {}
                },
                PendingUiAction::FileOpen(_) => {
                    with_ui_thread_state(|s| s.open_file_native());
                }
                PendingUiAction::FileSave {
                    encoding,
                    version,
                    save_as,
                    ..
                } => {
                    if !save_as && matches!(encoding, DrawingEncoding::DxfAscii) && version.is_none() {
                        with_ui_thread_state(|s| s.save_active_direct());
                    } else if matches!(encoding, DrawingEncoding::DxfBinary) {
                        with_ui_thread_state(|s| s.save_file_as_native(Some("dxf-bin")));
                    } else if matches!(version, Some(DxfVersion::AutoCad12)) {
                        with_ui_thread_state(|s| s.save_file_as_native(Some("dxf-r12")));
                    } else {
                        with_ui_thread_state(|s| s.save_file_as_native(None));
                    }
                }
                PendingUiAction::ExportDwg(_) => {
                    with_ui_thread_state(|s| s.save_file_as_native(Some("dwg")));
                }
                PendingUiAction::ExportSvg(_) => {
                    with_ui_thread_state(|s| s.save_file_as_native(Some("svg")));
                }
                PendingUiAction::ExportPng(_) => {
                    with_ui_thread_state(|s| s.save_file_as_native(Some("png")));
                }
                PendingUiAction::ExportJson(_) => {
                    with_ui_thread_state(|s| s.save_file_as_native(Some("json")));
                }
                PendingUiAction::LoadFont(_) => {
                    with_ui_thread_state(|s| s.open_shx_font_native());
                }
                PendingUiAction::ResetDockLayout => {
                    self.reset_dock_layout();
                }
                PendingUiAction::ToggleViewCube => {
                    self.viewport_show_viewcube.update(|v| *v = !*v);
                }
                PendingUiAction::ToggleNavBar => {
                    self.viewport_show_navbar.update(|v| *v = !*v);
                }
                PendingUiAction::ToggleUcsIcon => {
                    self.viewport_show_ucs.update(|v| *v = !*v);
                }
                PendingUiAction::ToggleQuickProperties => {
                    let qp = self.controller.borrow().quick_props_enabled;
                    self.quick_props_enabled.set(qp);
                }
            }
        }
    }

    pub fn execute_command(&self, raw: &str) {
        let trimmed = raw.trim();
        let upper = trimmed.to_ascii_uppercase();
        let tool_idle = matches!(
            self.controller.borrow().active_tool,
            netdxf_shadow_studio_ui::ActiveTool::Select
        ) && self.controller.borrow().pending_sysvar_prompt.is_none()
            && self.controller.borrow().pending_tool_option_prompt.is_none();

        // Shell-only UI toggles that still log into controller history
        if tool_idle {
            match upper.as_str() {
                "AGENTS" => {
                    self.controller.borrow_mut().log_command("> AGENTS");
                    self.toggle_agent_dock();
                    return;
                }
                "RIBBON" | "RIBBONCLOSE" => {
                    if let Some(rib) = self.ribbon_control.borrow().clone() {
                        let next_min = if upper == "RIBBONCLOSE" {
                            true
                        } else {
                            !rib.is_minimized()
                        };
                        rib.set_is_minimized(next_min);
                        let mut c = self.controller.borrow_mut();
                        c.log_command(format!("> {upper}"));
                        c.log_info(if next_min {
                            "Ribbon collapsed to tab strip."
                        } else {
                            "Ribbon expanded."
                        });
                        drop(c);
                        self.refresh();
                        return;
                    }
                }
                "QSELECT" | "QUICKSELECT" => {
                    self.controller.borrow_mut().log_command(format!("> {upper}"));
                    self.modal.set(StudioModal::QuickSelect);
                    self.refresh();
                    return;
                }
                "BHATCH" => {
                    self.controller.borrow_mut().log_command("> BHATCH");
                    self.modal.set(StudioModal::HatchSettings);
                    self.refresh();
                    return;
                }
                "CANNOSCALE" => {
                    self.controller.borrow_mut().log_command("> CANNOSCALE");
                    self.modal.set(StudioModal::AnnotationScale);
                    self.refresh();
                    return;
                }
                _ => {}
            }
        }

        let (prev_pal, prev_open, prev_clean, prev_side) = {
            let c = self.controller.borrow();
            (c.active_palette, c.palette_open, c.clean_screen, c.palette_dock)
        };
        self.controller.borrow_mut().execute_command_line(raw);
        let (next_pal, next_open, next_clean, next_side) = {
            let c = self.controller.borrow();
            (c.active_palette, c.palette_open, c.clean_screen, c.palette_dock)
        };
        if next_open != prev_open || next_clean != prev_clean || next_side != prev_side {
            self.sync_dock_layout();
        } else if next_pal != prev_pal {
            self.sync_dock_active_palette();
        }
        self.drain_pending_ui_actions();
        self.refresh();
    }

    /// Records a file path at the front of the deduplicated recent-files list (max 10)
    /// and persists preferences so recent drawings survive app restart.
    pub fn record_recent_file(&self, path: &str) {
        let p = path.trim().to_string();
        if p.is_empty() {
            return;
        }
        self.recent_files.update(|list| {
            list.retain(|existing| existing != &p);
            list.insert(0, p);
            list.truncate(10);
        });
        let latest = self.recent_files.get_untracked();
        if let Ok(mut ctrl) = self.controller.try_borrow_mut() {
            ctrl.recent_files = latest;
        }
        self.persist_preferences();
    }

    fn active_storage_provider(&self) -> Option<Rc<dyn IStorageProvider>> {
        if let Some(win) = self.window.borrow().clone() {
            return Some(win.storage_provider());
        }
        self.top_level
            .borrow()
            .clone()
            .map(|tl| tl.storage_provider())
    }

    /// Opens the native OS or browser Open File picker (`.dxf`, `.dwg`, `.shx`) and loads
    /// all selected drawings/fonts directly without any intermediate path-input modal.
    pub fn open_file_native(self: &Rc<Self>) {
        let Some(sp) = self.active_storage_provider() else {
            self.modal.set(StudioModal::OpenFile);
            return;
        };
        if !sp.can_open() {
            self.modal.set(StudioModal::OpenFile);
            return;
        }
        let s = Rc::clone(self);
        drop(Dispatcher::ui_thread().start_local(async move {
            let cad_drawings = FilePickerFileType::new(Some("CAD Drawings (*.dxf, *.dwg)"))
                .with_patterns(&["*.dxf", "*.DXF", "*.dwg", "*.DWG"])
                .with_apple_uniform_type_identifiers(&["public.data", "public.item"]);
            let shx_fonts = FilePickerFileType::new(Some("SHX Vector Fonts (*.shx, *.shp)"))
                .with_patterns(&["*.shx", "*.SHX", "*.shp", "*.SHP"])
                .with_apple_uniform_type_identifiers(&["public.data", "public.item"]);
            let all_files = FilePickerFileType::new(Some("All Files (*.*)"))
                .with_patterns(&["*.*"])
                .with_apple_uniform_type_identifiers(&["public.item"]);
            let mut opts = FilePickerOpenOptions::new()
                .with_allow_multiple(true)
                .with_file_type_filter(vec![cad_drawings, shx_fonts, all_files]);
            opts.set_title(Some("Open Drawing or SHX Font".to_string()));
            match sp.open_file_picker_async(opts).await {
                Ok(files) if !files.is_empty() => {
                    for file in files {
                        let item: &dyn IStorageItem = file.as_ref();
                        if let Some(local_path) = item.try_get_local_path() {
                            let path = Path::new(&local_path);
                            let ext = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            let res = if ext == "shx" || ext == "shp" {
                                s.controller.borrow_mut().load_shx_font_file(path)
                            } else {
                                s.controller.borrow_mut().open_file_path(path)
                            };
                            match res {
                                Ok(()) => {
                                    s.file_path_input.set(local_path.clone());
                                    if ext != "shx" && ext != "shp" {
                                        s.record_recent_file(&local_path);
                                    }
                                    let fname = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or(&local_path);
                                    s.controller.borrow_mut().toast_message =
                                        Some(format!("Opened {fname}"));
                                }
                                Err(err) => {
                                    s.controller.borrow_mut().log_error(err);
                                }
                            }
                        } else {
                            let name = item.name();
                            let ext = Path::new(&name)
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            match file.open_read_async().await {
                                Ok(mut reader) => {
                                    let mut bytes = Vec::new();
                                    if let Err(err) = reader.read_to_end(&mut bytes) {
                                        s.controller
                                            .borrow_mut()
                                            .log_error(format!("Failed to read '{name}': {err}"));
                                        continue;
                                    }
                                    let res = if ext == "shx" || ext == "shp" {
                                        s.controller
                                            .borrow_mut()
                                            .load_shx_font_bytes(&name, &bytes);
                                        Ok(())
                                    } else {
                                        s.controller
                                            .borrow_mut()
                                            .open_file_bytes(&name, &bytes)
                                    };
                                    match res {
                                        Ok(()) => {
                                            s.controller.borrow_mut().toast_message =
                                                Some(format!("Opened {name}"));
                                        }
                                        Err(err) => {
                                            s.controller.borrow_mut().log_error(err);
                                        }
                                    }
                                }
                                Err(err) => {
                                    s.controller
                                        .borrow_mut()
                                        .log_error(format!("Failed to open '{name}': {err}"));
                                }
                            }
                        }
                    }
                    s.modal.set(StudioModal::None);
                    s.refresh();
                }
                Ok(_) => {} // user cancelled
                Err(err) => {
                    s.controller
                        .borrow_mut()
                        .log_error(format!("Open dialog failed: {err}"));
                    s.refresh();
                }
            }
        }));
    }

    /// Opens the native OS or browser Open File picker specifically for `.shx` / `.shp` vector fonts.
    pub fn open_shx_font_native(self: &Rc<Self>) {
        let Some(sp) = self.active_storage_provider() else {
            self.modal.set(StudioModal::OpenFile);
            return;
        };
        if !sp.can_open() {
            self.modal.set(StudioModal::OpenFile);
            return;
        }
        let s = Rc::clone(self);
        drop(Dispatcher::ui_thread().start_local(async move {
            let shx_fonts = FilePickerFileType::new(Some("SHX Vector Fonts (*.shx, *.shp)"))
                .with_patterns(&["*.shx", "*.SHX", "*.shp", "*.SHP"])
                .with_apple_uniform_type_identifiers(&["public.data", "public.item"]);
            let mut opts = FilePickerOpenOptions::new()
                .with_allow_multiple(true)
                .with_file_type_filter(vec![shx_fonts]);
            opts.set_title(Some("Load SHX Vector Font".to_string()));
            if let Ok(files) = sp.open_file_picker_async(opts).await {
                for file in files {
                    let item: &dyn IStorageItem = file.as_ref();
                    if let Some(local_path) = item.try_get_local_path() {
                        let path = Path::new(&local_path);
                        let res = s.controller.borrow_mut().load_shx_font_file(path);
                        if let Err(err) = res {
                            s.controller.borrow_mut().log_error(err);
                        } else {
                            let fname = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&local_path);
                            s.controller.borrow_mut().toast_message =
                                Some(format!("Loaded SHX font {fname}"));
                        }
                    } else {
                        let name = item.name();
                        if let Ok(mut reader) = file.open_read_async().await {
                            let mut bytes = Vec::new();
                            if reader.read_to_end(&mut bytes).is_ok() {
                                s.controller.borrow_mut().load_shx_font_bytes(&name, &bytes);
                                s.controller.borrow_mut().toast_message =
                                    Some(format!("Loaded SHX font {name}"));
                            }
                        }
                    }
                }
                s.refresh();
            }
        }));
    }

    /// Saves the active drawing immediately in-place if it already has a path, or opens
    /// the native OS Save File sheet if it is an unsaved drawing.
    pub fn save_active_direct(self: &Rc<Self>) {
        let existing_path = self.controller.borrow().active_doc().file_path.clone();
        if let Some(path) = existing_path {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("dxf")
                .to_ascii_lowercase();
            let encoding = if ext == "dwg" {
                DrawingEncoding::Dwg
            } else {
                DrawingEncoding::DxfAscii
            };
            let res = self.controller.borrow_mut().save_active_file(
                &path,
                encoding,
                Some(DxfVersion::AutoCad2018),
            );
            match res {
                Ok(_) => {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("drawing.dxf");
                    self.controller.borrow_mut().toast_message = Some(format!("Saved {fname}"));
                }
                Err(err) => {
                    self.controller.borrow_mut().log_error(err);
                }
            }
            self.refresh();
        } else {
            self.save_file_as_native(None);
        }
    }

    /// Opens the native OS Save File sheet (`NSSavePanel` / platform dialog) and immediately
    /// saves or exports the active drawing upon confirmation.
    ///
    /// `preset`: `None` (DXF 2018 ASCII / auto by extension), `Some("dxf-bin")`, `Some("dxf-r12")`,
    /// `Some("dwg")`, `Some("svg")`, `Some("png")`, `Some("json")`, `Some("csv")`.
    pub fn save_file_as_native(self: &Rc<Self>, preset: Option<&'static str>) {
        let Some(sp) = self.active_storage_provider() else {
            self.modal.set(StudioModal::SaveFile);
            return;
        };
        if !sp.can_save() {
            self.modal.set(StudioModal::SaveFile);
            return;
        }
        let stem = {
            let ctrl = self.controller.borrow();
            let doc = ctrl.active_doc();
            let raw_name = doc
                .file_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .unwrap_or(&doc.title);
            let cleaned: String = raw_name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                "drawing".to_string()
            } else {
                trimmed.to_string()
            }
        };

        let (dialog_title, default_ext, choices) = match preset {
            Some("svg") => (
                "Export SVG Vector",
                "svg",
                vec![
                    FilePickerFileType::new(Some("SVG Vector (*.svg)"))
                        .with_patterns(&["*.svg"])
                        .with_apple_uniform_type_identifiers(&["public.svg-image"]),
                ],
            ),
            Some("png") => {
                let (pw, ph) = self.plot_png_dimensions();
                (
                    if pw == 1600 && ph == 1000 {
                        "Export PNG Image (1600×1000)"
                    } else {
                        "Export Plot PNG Image"
                    },
                    "png",
                    vec![
                        FilePickerFileType::new(Some("PNG Image (*.png)"))
                            .with_patterns(&["*.png"])
                            .with_apple_uniform_type_identifiers(&["public.png"]),
                    ],
                )
            }
            Some("scr") => (
                "Export CAD Script (.scr)",
                "scr",
                vec![
                    FilePickerFileType::new(Some("CAD Script (*.scr)"))
                        .with_patterns(&["*.scr"])
                        .with_apple_uniform_type_identifiers(&["public.plain-text"]),
                ],
            ),
            Some("workflow-json") => (
                "Export Workflow JSON",
                "json",
                vec![
                    FilePickerFileType::new(Some("Workflow JSON (*.json)"))
                        .with_patterns(&["*.json"])
                        .with_apple_uniform_type_identifiers(&["public.json"]),
                ],
            ),
            Some("json") => (
                "Export Shadow Snapshot JSON",
                "json",
                vec![
                    FilePickerFileType::new(Some("JSON Snapshot (*.json)"))
                        .with_patterns(&["*.json"])
                        .with_apple_uniform_type_identifiers(&["public.json"]),
                ],
            ),
            Some("csv") => (
                "Export Discipline Schedule CSV",
                "csv",
                vec![
                    FilePickerFileType::new(Some("CSV Table (*.csv)"))
                        .with_patterns(&["*.csv"])
                        .with_apple_uniform_type_identifiers(&["public.comma-separated-values-text"]),
                ],
            ),
            Some("dwg") => (
                "Save Drawing as DWG",
                "dwg",
                vec![
                    FilePickerFileType::new(Some("DWG Drawing (*.dwg)"))
                        .with_patterns(&["*.dwg"])
                        .with_apple_uniform_type_identifiers(&["public.data"]),
                ],
            ),
            Some("dxf-r12") => (
                "Save Drawing as DXF R12 (ASCII)",
                "dxf",
                vec![
                    FilePickerFileType::new(Some("DXF R12 ASCII (*.dxf)"))
                        .with_patterns(&["*.dxf"])
                        .with_apple_uniform_type_identifiers(&["public.data"]),
                ],
            ),
            Some("dxf-bin") => (
                "Save Drawing as DXF Binary (2018)",
                "dxf",
                vec![
                    FilePickerFileType::new(Some("DXF Binary (*.dxf)"))
                        .with_patterns(&["*.dxf"])
                        .with_apple_uniform_type_identifiers(&["public.data"]),
                ],
            ),
            _ => (
                "Save Drawing As",
                "dxf",
                vec![
                    FilePickerFileType::new(Some("DXF Drawing (*.dxf)"))
                        .with_patterns(&["*.dxf"])
                        .with_apple_uniform_type_identifiers(&["public.data"]),
                    FilePickerFileType::new(Some("DWG Drawing (*.dwg)"))
                        .with_patterns(&["*.dwg"])
                        .with_apple_uniform_type_identifiers(&["public.data"]),
                    FilePickerFileType::new(Some("SVG Vector (*.svg)"))
                        .with_patterns(&["*.svg"])
                        .with_apple_uniform_type_identifiers(&["public.svg-image"]),
                    FilePickerFileType::new(Some("PNG Image (*.png)"))
                        .with_patterns(&["*.png"])
                        .with_apple_uniform_type_identifiers(&["public.png"]),
                ],
            ),
        };

        let suggested_name = format!("{stem}.{default_ext}");
        let s = Rc::clone(self);
        drop(Dispatcher::ui_thread().start_local(async move {
            let mut opts = FilePickerSaveOptions::new()
                .with_default_extension(default_ext)
                .with_file_type_choices(choices)
                .with_show_overwrite_prompt(true);
            opts.set_title(Some(dialog_title.to_string()));
            opts.set_suggested_file_name(Some(suggested_name));
            match sp.save_file_picker_async(opts).await {
                Ok(Some(file)) => {
                    let item: &dyn IStorageItem = file.as_ref();
                    if let Some(local_path) = item.try_get_local_path() {
                        let path = Path::new(&local_path);
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or(default_ext)
                            .to_ascii_lowercase();
                        let res: Result<(), String> = match preset {
                            Some("svg") => s.controller.borrow_mut().export_active_svg(path).map(|_| ()),
                            Some("png") => {
                                let (pw, ph) = s.plot_png_dimensions();
                                s.controller
                                    .borrow_mut()
                                    .export_active_png(path, pw, ph)
                                    .map(|_| ())
                            }
                            Some("scr") => {
                                let content = s.script_text.get_untracked();
                                std::fs::write(path, content.as_bytes())
                                    .map_err(|e| format!("Failed to save script: {e}"))
                            }
                            Some("workflow-json") => {
                                let payload = {
                                    let c = s.controller.borrow();
                                    serde_json::to_string_pretty(&serde_json::json!({
                                        "name": c.workflow_name,
                                        "steps": c.recorded_workflow_steps,
                                    }))
                                    .unwrap_or_else(|_| "{}".to_string())
                                };
                                std::fs::write(path, payload.as_bytes())
                                    .map_err(|e| format!("Failed to save workflow JSON: {e}"))
                            }
                            Some("json") => s
                                .controller
                                .borrow()
                                .export_active_snapshot_json(path)
                                .map(|_| ()),
                            Some("csv") => {
                                let mod_id = s.controller.borrow().active_module_id.clone();
                                s.controller
                                    .borrow_mut()
                                    .export_schedule_csv(&mod_id, path)
                                    .map(|_| ())
                            }
                            Some("dwg") => s
                                .controller
                                .borrow_mut()
                                .save_active_file(
                                    path,
                                    DrawingEncoding::Dwg,
                                    Some(DxfVersion::AutoCad2018),
                                )
                                .map(|_| ()),
                            Some("dxf-r12") => s
                                .controller
                                .borrow_mut()
                                .save_active_file(
                                    path,
                                    DrawingEncoding::DxfAscii,
                                    Some(DxfVersion::AutoCad12),
                                )
                                .map(|_| ()),
                            Some("dxf-bin") => s
                                .controller
                                .borrow_mut()
                                .save_active_file(
                                    path,
                                    DrawingEncoding::DxfBinary,
                                    Some(DxfVersion::AutoCad2018),
                                )
                                .map(|_| ()),
                            _ => match ext.as_str() {
                                "svg" => s.controller.borrow_mut().export_active_svg(path).map(|_| ()),
                                "png" => s
                                    .controller
                                    .borrow_mut()
                                    .export_active_png(path, 1600, 1000)
                                    .map(|_| ()),
                                "json" => s
                                    .controller
                                    .borrow()
                                    .export_active_snapshot_json(path)
                                    .map(|_| ()),
                                "dwg" => s
                                    .controller
                                    .borrow_mut()
                                    .save_active_file(
                                        path,
                                        DrawingEncoding::Dwg,
                                        Some(DxfVersion::AutoCad2018),
                                    )
                                    .map(|_| ()),
                                _ => s
                                    .controller
                                    .borrow_mut()
                                    .save_active_file(
                                        path,
                                        DrawingEncoding::DxfAscii,
                                        Some(DxfVersion::AutoCad2018),
                                    )
                                    .map(|_| ()),
                            },
                        };
                        match res {
                            Ok(()) => {
                                s.file_path_input.set(local_path.clone());
                                if matches!(ext.as_str(), "dxf" | "dwg") {
                                    s.record_recent_file(&local_path);
                                }
                                let fname = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(&local_path);
                                s.controller.borrow_mut().toast_message =
                                    Some(format!("Saved {fname}"));
                                s.modal.set(StudioModal::None);
                            }
                            Err(err) => {
                                s.controller.borrow_mut().log_error(err);
                            }
                        }
                        s.refresh();
                    } else {
                        let name = item.name();
                        let ext = Path::new(&name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or(default_ext)
                            .to_ascii_lowercase();
                        let payload: Result<Vec<u8>, String> = match preset {
                            Some("svg") => Ok(s.controller.borrow_mut().render_active_svg().into_bytes()),
                            Some("png") => {
                                let (pw, ph) = s.plot_png_dimensions();
                                Ok(s.controller.borrow_mut().render_active_png_bytes(pw, ph))
                            }
                            Some("scr") => Ok(s.script_text.get_untracked().into_bytes()),
                            Some("workflow-json") => {
                                let c = s.controller.borrow();
                                Ok(serde_json::to_string_pretty(&serde_json::json!({
                                    "name": c.workflow_name,
                                    "steps": c.recorded_workflow_steps,
                                }))
                                .unwrap_or_else(|_| "{}".to_string())
                                .into_bytes())
                            }
                            Some("json") => s
                                .controller
                                .borrow()
                                .active_snapshot_json_string()
                                .map(String::into_bytes),
                            Some("csv") => {
                                let mod_id = s.controller.borrow().active_module_id.clone();
                                Ok(s.controller.borrow_mut().schedule_csv_string(&mod_id).into_bytes())
                            }
                            Some("dwg") => s.controller.borrow().encode_active_file_bytes(
                                DrawingEncoding::Dwg,
                                Some(DxfVersion::AutoCad2018),
                            ),
                            Some("dxf-r12") => s.controller.borrow().encode_active_file_bytes(
                                DrawingEncoding::DxfAscii,
                                Some(DxfVersion::AutoCad12),
                            ),
                            Some("dxf-bin") => s.controller.borrow().encode_active_file_bytes(
                                DrawingEncoding::DxfBinary,
                                Some(DxfVersion::AutoCad2018),
                            ),
                            _ => match ext.as_str() {
                                "svg" => Ok(s.controller.borrow_mut().render_active_svg().into_bytes()),
                                "png" => Ok(s.controller.borrow_mut().render_active_png_bytes(1600, 1000)),
                                "json" => s
                                    .controller
                                    .borrow()
                                    .active_snapshot_json_string()
                                    .map(String::into_bytes),
                                "dwg" => s.controller.borrow().encode_active_file_bytes(
                                    DrawingEncoding::Dwg,
                                    Some(DxfVersion::AutoCad2018),
                                ),
                                _ => s.controller.borrow().encode_active_file_bytes(
                                    DrawingEncoding::DxfAscii,
                                    Some(DxfVersion::AutoCad2018),
                                ),
                            },
                        };
                        match payload {
                            Ok(bytes) => match file.open_write_async().await {
                                Ok(mut writer) => {
                                    if let Err(err) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                                        s.controller
                                            .borrow_mut()
                                            .log_error(format!("Failed to write '{name}': {err}"));
                                    } else {
                                        {
                                            let mut c = s.controller.borrow_mut();
                                            c.active_doc_mut().dirty = false;
                                            c.toast_message = Some(format!("Saved {name}"));
                                        }
                                        s.modal.set(StudioModal::None);
                                    }
                                }
                                Err(err) => {
                                    s.controller
                                        .borrow_mut()
                                        .log_error(format!("Failed to open '{name}' for save: {err}"));
                                }
                            },
                            Err(err) => {
                                s.controller.borrow_mut().log_error(err);
                            }
                        }
                        s.refresh();
                    }
                }
                Ok(None) => {} // user cancelled
                Err(err) => {
                    s.controller
                        .borrow_mut()
                        .log_error(format!("Save dialog failed: {err}"));
                    s.refresh();
                }
            }
        }));
    }

    pub fn toggle_lock_bit(&self, bit: u8) {
        self.lock_ui_mask.update(|m| *m ^= bit);
        let mask = self.lock_ui_mask.get_untracked();
        self.apply_lock_ui_mask(mask);
    }

    pub fn apply_lock_ui_mask(&self, mask: u8) {
        self.lock_ui_mask.set(mask);
        {
            let mut c = self.controller.borrow_mut();
            c.lock_ui_mask = mask;
            c.aids.lock_ui = mask != 0;
        }
        let host = self.dock_host.borrow().clone();
        if let Some(host) = host {
            host.set_lock_policy(mask);
        }
        self.refresh();
    }

    /// Opens a `.scr` CAD script file via the native OS or browser file picker and loads it into the Script Runner.
    pub fn open_script_file_native(self: &Rc<Self>) {
        let Some(sp) = self.active_storage_provider() else {
            return;
        };
        if !sp.can_open() {
            return;
        }
        let s = Rc::clone(self);
        drop(Dispatcher::ui_thread().start_local(async move {
            let scr_type = FilePickerFileType::new(Some("CAD Script (*.scr)"))
                .with_patterns(&["*.scr", "*.SCR"])
                .with_apple_uniform_type_identifiers(&["public.plain-text", "public.data"]);
            let mut opts = FilePickerOpenOptions::new()
                .with_allow_multiple(false)
                .with_file_type_filter(vec![scr_type]);
            opts.set_title(Some("Load CAD Script (.scr)".to_string()));
            if let Ok(files) = sp.open_file_picker_async(opts).await
                && let Some(file) = files.into_iter().next()
            {
                let item: &dyn IStorageItem = file.as_ref();
                if let Some(local_path) = item.try_get_local_path() {
                    match std::fs::read_to_string(&local_path) {
                        Ok(text) => {
                            s.script_text.set(text);
                            s.script_status_summary.set(format!("Loaded script: {local_path}"));
                            s.modal.set(StudioModal::ScriptRunner);
                            s.refresh();
                        }
                        Err(e) => {
                            s.controller
                                .borrow_mut()
                                .log_error(format!("Failed to read script: {e}"));
                            s.refresh();
                        }
                    }
                } else {
                    let name = item.name();
                    if let Ok(mut reader) = file.open_read_async().await {
                        let mut text = String::new();
                        match reader.read_to_string(&mut text) {
                            Ok(_) => {
                                s.script_text.set(text);
                                s.script_status_summary.set(format!("Loaded script: {name}"));
                                s.modal.set(StudioModal::ScriptRunner);
                                s.refresh();
                            }
                            Err(e) => {
                                s.controller
                                    .borrow_mut()
                                    .log_error(format!("Failed to read script: {e}"));
                                s.refresh();
                            }
                        }
                    }
                }
            }
        }));
    }

    /// Breaks Rc/Ref reference cycles cleanly on window shutdown.
    pub fn clear_ui_handles(&self) {
        self.shutting_down.set(true);
        if let Some(tb) = self.title_bar_control.borrow_mut().take() {
            tb.detach_from_window();
        }
        *self.top_level.borrow_mut() = None;
        *self.window.borrow_mut() = None;
        *self.viewport_control.borrow_mut() = None;
        self.viewport_controls.borrow_mut().clear();
        *self.ribbon_control.borrow_mut() = None;
        *self.zoom_control.borrow_mut() = None;
        *self.dock_host.borrow_mut() = None;
        UI_THREAD_STATE.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }

    /// Saves current UI & Ribbon preferences to `~/.config/netdxf-shadow-studio/preferences.json`.
    pub fn persist_preferences(&self) {
        let ribbon = self.ribbon_control.borrow().clone();
        let ribbon_json = ribbon
            .as_ref()
            .and_then(|r| r.save_state_to_json().ok())
            .and_then(|s| s.to_utf8().ok());
        if let Ok(mut ctrl) = self.controller.try_borrow_mut() {
            if ribbon_json.is_some() {
                ctrl.ribbon_state_json = ribbon_json;
            }
            #[cfg(not(target_arch = "wasm32"))]
            let _ = ctrl.save_preferences_to_disk();
        }
    }
}

/// Shared Type-Anywhere CAD Command & Coordinate capture used by both `main.rs` and `viewport_control.rs`.
/// Handles natural casing, full CAD punctuation (`=`, `'`, `;`, `:`, `_`, `?`, `^`, `@`, `#`, `<`, `,`, `.`, `+`, `-`, `*`, `/`, `(`, `)`),
/// `Up`/`Down` autocomplete & history navigation, `Tab` completion, `Space`/`Return` confirm or repeat-last,
/// and repaints the viewport HUD immediately.
pub fn handle_type_anywhere_key(state: &Rc<StudioAppState>, key: Key, shift: bool) -> bool {
    let buffered = state.cmd_input.get_untracked();
    match key {
        Key::Back if !buffered.is_empty() => {
            let mut cur = buffered;
            cur.pop();
            state.cmd_input.set(cur);
            state.cmd_ac_index.set(0);
            state.cmd_ac_navigated.set(false);
            state.invalidate_viewport();
            return true;
        }
        Key::Return | Key::Space if !shift => {
            let trimmed = buffered.trim();
            if trimmed.is_empty() {
                // Space/Enter when buffer is empty finishes active tool or repeats last command!
                let dragging_grip = state.controller.borrow().dragging_grip_active();
                if key == Key::Space && dragging_grip {
                    state.controller.borrow_mut().cycle_grip_edit_mode();
                    state.refresh();
                    return true;
                }
                state.execute_command("");
                return true;
            }
            // If user explicitly navigated autocomplete with Up/Down, execute highlighted item
            let navigated = state.cmd_ac_navigated.get_untracked();
            let chosen = if navigated {
                let items = netdxf_shadow_studio_ui::StudioCommandCatalog::autocomplete(trimmed, 8);
                if !items.is_empty() {
                    let idx = state.cmd_ac_index.get_untracked() % items.len();
                    items[idx].token.clone()
                } else {
                    buffered.clone()
                }
            } else {
                buffered.clone()
            };
            state.cmd_input.set(String::new());
            state.cmd_ac_index.set(0);
            state.cmd_ac_navigated.set(false);
            state.cmd_history_browsing.set(false);
            state.execute_command(&chosen);
            return true;
        }
        Key::Tab if !buffered.trim().is_empty() => {
            let items =
                netdxf_shadow_studio_ui::StudioCommandCatalog::autocomplete(buffered.trim(), 8);
            if !items.is_empty() {
                let idx = state.cmd_ac_index.get_untracked() % items.len();
                state.cmd_input.set(items[idx].token.clone());
                state.cmd_ac_index.set(0);
                state.cmd_ac_navigated.set(false);
                state.cmd_history_browsing.set(false);
                state.invalidate_viewport();
                return true;
            }
        }
        Key::Up => {
            let trimmed = buffered.trim();
            let browsing = state.cmd_history_browsing.get_untracked();
            if !trimmed.is_empty() && !browsing {
                let items = netdxf_shadow_studio_ui::StudioCommandCatalog::autocomplete(trimmed, 8);
                if !items.is_empty() {
                    let cur = state.cmd_ac_index.get_untracked();
                    let next = if cur == 0 { items.len() - 1 } else { cur - 1 };
                    state.cmd_ac_index.set(next);
                    state.cmd_ac_navigated.set(true);
                    return true;
                }
            }
            if let Some(prev) = state.controller.borrow_mut().recall_command_history(true) {
                state.cmd_history_browsing.set(true);
                state.cmd_input.set(prev);
                state.cmd_ac_index.set(0);
                state.cmd_ac_navigated.set(false);
                state.invalidate_viewport();
                return true;
            }
        }
        Key::Down => {
            let trimmed = buffered.trim();
            let browsing = state.cmd_history_browsing.get_untracked();
            if !trimmed.is_empty() && !browsing {
                let items = netdxf_shadow_studio_ui::StudioCommandCatalog::autocomplete(trimmed, 8);
                if !items.is_empty() {
                    let cur = state.cmd_ac_index.get_untracked();
                    state.cmd_ac_index.set((cur + 1) % items.len());
                    state.cmd_ac_navigated.set(true);
                    return true;
                }
            }
            if let Some(next) = state.controller.borrow_mut().recall_command_history(false) {
                state.cmd_history_browsing.set(!next.is_empty());
                state.cmd_input.set(next);
                state.cmd_ac_index.set(0);
                state.cmd_ac_navigated.set(false);
                state.invalidate_viewport();
                return true;
            }
        }
        _ => {}
    }

    let letter = |lo: char, hi: char| if shift { hi } else { lo };
    let ch = match key {
        Key::A => Some(letter('a', 'A')),
        Key::B => Some(letter('b', 'B')),
        Key::C => Some(letter('c', 'C')),
        Key::D => Some(letter('d', 'D')),
        Key::E => Some(letter('e', 'E')),
        Key::F => Some(letter('f', 'F')),
        Key::G => Some(letter('g', 'G')),
        Key::H => Some(letter('h', 'H')),
        Key::I => Some(letter('i', 'I')),
        Key::J => Some(letter('j', 'J')),
        Key::K => Some(letter('k', 'K')),
        Key::L => Some(letter('l', 'L')),
        Key::M => Some(letter('m', 'M')),
        Key::N => Some(letter('n', 'N')),
        Key::O => Some(letter('o', 'O')),
        Key::P => Some(letter('p', 'P')),
        Key::Q => Some(letter('q', 'Q')),
        Key::R => Some(letter('r', 'R')),
        Key::S => Some(letter('s', 'S')),
        Key::T => Some(letter('t', 'T')),
        Key::U => Some(letter('u', 'U')),
        Key::V => Some(letter('v', 'V')),
        Key::W => Some(letter('w', 'W')),
        Key::X => Some(letter('x', 'X')),
        Key::Y => Some(letter('y', 'Y')),
        Key::Z => Some(letter('z', 'Z')),
        Key::D0 if shift => Some(')'),
        Key::D0 | Key::NumPad0 => Some('0'),
        Key::D1 if shift => Some('!'),
        Key::D1 | Key::NumPad1 => Some('1'),
        Key::D2 if shift => Some('@'),
        Key::D2 | Key::NumPad2 => Some('2'),
        Key::D3 if shift => Some('#'),
        Key::D3 | Key::NumPad3 => Some('3'),
        Key::D4 if shift => Some('$'),
        Key::D4 | Key::NumPad4 => Some('4'),
        Key::D5 if shift => Some('%'),
        Key::D5 | Key::NumPad5 => Some('5'),
        Key::D6 if shift => Some('^'),
        Key::D6 | Key::NumPad6 => Some('6'),
        Key::D7 if shift => Some('&'),
        Key::D7 | Key::NumPad7 => Some('7'),
        Key::D8 if shift => Some('*'),
        Key::D8 | Key::NumPad8 => Some('8'),
        Key::D9 if shift => Some('('),
        Key::D9 | Key::NumPad9 => Some('9'),
        Key::OemComma if shift => Some('<'),
        Key::OemComma => Some(','),
        Key::OemPeriod if shift => Some('>'),
        Key::OemPeriod | Key::Decimal => Some('.'),
        Key::OemMinus if shift => Some('_'),
        Key::OemMinus | Key::Subtract => Some('-'),
        Key::OemPlus if shift => Some('+'),
        Key::OemPlus => Some('='),
        Key::Add => Some('+'),
        Key::Oem2 if shift => Some('?'),
        Key::Oem2 | Key::Divide => Some('/'),
        Key::OemQuotes if shift => Some('"'),
        Key::OemQuotes => Some('\''),
        Key::Oem1 if shift => Some(':'),
        Key::Oem1 => Some(';'),
        Key::Multiply => Some('*'),
        _ => None,
    };
    if let Some(c) = ch {
        let mut cur = buffered;
        cur.push(c);
        state.cmd_input.set(cur);
        state.cmd_ac_index.set(0);
        state.cmd_ac_navigated.set(false);
        state.cmd_history_browsing.set(false);
        state.invalidate_viewport();
        return true;
    }
    false
}

/// Formats a linear drawing value according to the active CAD display units format
/// (`Decimal`, `Architectural` feet-inches-fractions, or `Fractional` inches).
pub fn format_linear_units(val: f64, units_fmt: &str, precision: usize) -> String {
    if !val.is_finite() {
        return "0".to_string();
    }
    let sign = if val < -1e-9 { "-" } else { "" };
    let abs = val.abs();
    match units_fmt {
        "Architectural" => {
            let denom: u32 = 16;
            let total_sixteenths = (abs * denom as f64).round() as u64;
            let feet = total_sixteenths / (12 * denom as u64);
            let rem = total_sixteenths % (12 * denom as u64);
            let inches = rem / denom as u64;
            let mut num = (rem % denom as u64) as u32;
            let mut den = denom;
            while num > 0 && num.is_multiple_of(2) && den.is_multiple_of(2) {
                num /= 2;
                den /= 2;
            }
            if num == 0 {
                format!("{sign}{feet}'-{inches}\"")
            } else {
                format!("{sign}{feet}'-{inches} {num}/{den}\"")
            }
        }
        "Fractional" => {
            let denom: u32 = 16;
            let total_sixteenths = (abs * denom as f64).round() as u64;
            let whole = total_sixteenths / denom as u64;
            let mut num = (total_sixteenths % denom as u64) as u32;
            let mut den = denom;
            while num > 0 && num.is_multiple_of(2) && den.is_multiple_of(2) {
                num /= 2;
                den /= 2;
            }
            if num == 0 {
                format!("{sign}{whole}")
            } else if whole == 0 {
                format!("{sign}{num}/{den}")
            } else {
                format!("{sign}{whole} {num}/{den}")
            }
        }
        _ => {
            let p = precision.min(6);
            format!("{val:.p$}")
        }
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

#[allow(dead_code)]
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
