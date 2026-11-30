use crate::viewport_control::CadViewportControl;
use ferrodock_model::core::IFactory;
use ferroribbon::controls::{Ribbon, RibbonTitleBar, RibbonZoomControl};
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::platform::storage::{
    FilePickerFileType, FilePickerOpenOptions, FilePickerSaveOptions, IStorageItem,
};
use ferroui_base::threading::Dispatcher;
use ferroui_base::{Ref, WeakRef};
use ferroui_cad_controls::theme;
use ferroui_controls::Window;
use ferroui_view::prelude::*;
use netdxf::header::DxfVersion;
use netdxf_shadow_exchange_dwg::DrawingEncoding;
use netdxf_shadow_studio_ui::StudioController;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::{Rc, Weak};

thread_local! {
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
    pub cmd_history_browsing: Signal<bool>,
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
        let _ = ctrl.load_preferences_from_disk();
        if let Some(path) = initial_file
            && let Err(e) = ctrl.open_file_path(std::path::Path::new(path))
        {
            ctrl.log_error(e);
        }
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
            cmd_history_browsing: signal(false),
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

    /// Triggers a reactive UI refresh AND invalidates the custom CAD viewport canvas.
    pub fn refresh(&self) {
        if self.shutting_down.get() {
            return;
        }
        let (menu_bar_vis, cmd_vis) = {
            let c = self.controller.borrow();
            (c.aids.show_menu_bar, c.command_line_visible)
        };
        if self.show_menu_bar.get_untracked() != menu_bar_vis {
            self.show_menu_bar.set(menu_bar_vis);
        }
        if self.cmd_line_visible.get_untracked() != cmd_vis {
            self.cmd_line_visible.set(cmd_vis);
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
        let zc = self.zoom_control.borrow().clone();
        if let Some(zc) = zc {
            let zoom = self.controller.borrow().active_doc().viewport.zoom;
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
        let mode = self.coords_mode.get_untracked();
        if mode == 2 {
            self.cursor_text.set("Coords: OFF".to_string());
            return;
        }
        let units_fmt = self.units_format.get_untracked();
        let prec = self.units_precision.get_untracked();
        let (w, last_pt) = {
            let c = self.controller.borrow();
            (c.cursor_world, c.tool_points.last().copied())
        };
        if mode == 1
            && let Some(anchor) = last_pt
        {
            let d = w - anchor;
            let dist = (d.x * d.x + d.y * d.y).sqrt();
            let ang = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
            let dist_str = format_linear_units(dist, &units_fmt, prec.min(3));
            self.cursor_text.set(format!("@{dist_str} < {ang:.1}°"));
        } else {
            let xs = format_linear_units(w.x, &units_fmt, prec);
            let ys = format_linear_units(w.y, &units_fmt, prec);
            let zs = format_linear_units(w.z, &units_fmt, prec);
            self.cursor_text.set(format!("{xs}, {ys}, {zs}"));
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

    /// Unified UI-aware catalog/command dispatcher used by Command Bar, Ribbon,
    /// Title Bar Search, and Application Menu so every shell command syncs modals,
    /// FerroDock layout, Ribbon minimization, and native file pickers consistently.
    pub fn dispatch_catalog_target_ui(&self, target: &str) -> bool {
        let upper = target.trim().to_ascii_uppercase();
        match upper.as_str() {
            "AGENTS" => {
                self.toggle_agent_dock();
                return true;
            }
            "DOCKRESET" | "RESETDOCK" | "RESETUI" => {
                self.reset_dock_layout();
                return true;
            }
            "OPEN" => {
                with_ui_thread_state(|s| s.open_file_native());
                return true;
            }
            "LOADFONT" => {
                with_ui_thread_state(|s| s.open_shx_font_native());
                return true;
            }
            "SAVE" | "QSAVE" => {
                with_ui_thread_state(|s| s.save_active_direct());
                return true;
            }
            "SAVEAS" => {
                with_ui_thread_state(|s| s.save_file_as_native(None));
                return true;
            }
            "EXPORTSVG" => {
                with_ui_thread_state(|s| s.save_file_as_native(Some("svg")));
                return true;
            }
            "EXPORTPNG" => {
                with_ui_thread_state(|s| s.save_file_as_native(Some("png")));
                return true;
            }
            "EXPORTJSON" => {
                with_ui_thread_state(|s| s.save_file_as_native(Some("json")));
                return true;
            }
            "RIBBON" | "RIBBONCLOSE" => {
                if let Some(rib) = self.ribbon_control.borrow().clone() {
                    let next_min = if upper == "RIBBONCLOSE" {
                        true
                    } else {
                        !rib.is_minimized()
                    };
                    rib.set_is_minimized(next_min);
                    self.controller.borrow_mut().log_info(if next_min {
                        "Ribbon collapsed to tab strip."
                    } else {
                        "Ribbon expanded."
                    });
                    self.refresh();
                }
                return true;
            }
            "TEXTSCR" => {
                self.modal.set(StudioModal::CommandTextWindow);
                return true;
            }
            "LOCKUI" => {
                let next = if self.lock_ui_mask.get_untracked() != 0 {
                    0
                } else {
                    15
                };
                self.apply_lock_ui_mask(next);
                self.controller
                    .borrow_mut()
                    .log_info(format!("LOCKUI set to {next}."));
                self.refresh();
                return true;
            }
            "QSELECT" => {
                self.modal.set(StudioModal::QuickSelect);
                return true;
            }
            "UNITS" | "UN" => {
                self.modal.set(StudioModal::DrawingUnits);
                return true;
            }
            "PLOT" | "PAGESETUP" | "PRINT" => {
                self.modal.set(StudioModal::PageSetup);
                return true;
            }
            "DIMSTYLE" | "D" => {
                self.modal.set(StudioModal::DimensionStyleManager);
                return true;
            }
            "DSETTINGS" | "OSNAP" | "DS" => {
                self.modal.set(StudioModal::DraftingSettings);
                return true;
            }
            "HATCHEDIT" | "BHATCH" => {
                self.modal.set(StudioModal::HatchSettings);
                return true;
            }
            "LINETYPE" | "LT" => {
                self.modal.set(StudioModal::LinetypeManager);
                return true;
            }
            "STYLE" | "ST" => {
                self.modal.set(StudioModal::TextStyleManager);
                return true;
            }
            "CANNOSCALE" => {
                self.modal.set(StudioModal::AnnotationScale);
                return true;
            }
            "MATCHPROP" | "MA" => {
                self.controller.borrow_mut().apply_match_properties();
                self.refresh();
                return true;
            }
            "HELP" | "?" => {
                self.modal.set(StudioModal::Help);
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn execute_command(&self, raw: &str) {
        let trimmed = raw.trim();
        if self.dispatch_catalog_target_ui(trimmed) {
            return;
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

    /// Opens the native OS Open File sheet immediately (`.dxf`, `.dwg`, `.shx`) and loads
    /// all selected drawings/fonts directly without any intermediate path-input modal.
    pub fn open_file_native(self: &Rc<Self>) {
        let Some(win) = self.window.borrow().clone() else {
            self.modal.set(StudioModal::OpenFile);
            return;
        };
        let sp = win.storage_provider();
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

    /// Opens the native OS Open File sheet specifically for loading `.shx` / `.shp` vector fonts.
    pub fn open_shx_font_native(self: &Rc<Self>) {
        let Some(win) = self.window.borrow().clone() else {
            self.modal.set(StudioModal::OpenFile);
            return;
        };
        let sp = win.storage_provider();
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
        let Some(win) = self.window.borrow().clone() else {
            self.modal.set(StudioModal::SaveFile);
            return;
        };
        let sp = win.storage_provider();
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
            Some("png") => (
                "Export PNG Image (1600×1000)",
                "png",
                vec![
                    FilePickerFileType::new(Some("PNG Image (*.png)"))
                        .with_patterns(&["*.png"])
                        .with_apple_uniform_type_identifiers(&["public.png"]),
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
                            Some("png") => s
                                .controller
                                .borrow_mut()
                                .export_active_png(path, 1600, 1000)
                                .map(|_| ()),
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
        self.controller.borrow_mut().aids.lock_ui = mask != 0;
        let host = self.dock_host.borrow().clone();
        if let Some(host) = host {
            host.set_lock_policy(mask);
        }
        self.refresh();
    }

    /// Breaks Rc/Ref reference cycles cleanly on window shutdown.
    pub fn clear_ui_handles(&self) {
        self.shutting_down.set(true);
        if let Some(tb) = self.title_bar_control.borrow_mut().take() {
            tb.detach_from_window();
        }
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
            let _ = ctrl.save_preferences_to_disk();
        }
    }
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
