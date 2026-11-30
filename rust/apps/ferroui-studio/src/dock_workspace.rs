//! Native `FerroDock` CAD workspace integration for `netdxf-ferroui-studio`.
//!
//! Replaces the static sidebars with a real `FerroDock` `DockControl` supporting:
//! - Drag-and-drop docking, splitting (Left / Right / Top / Bottom), tab reordering, and floating
//!   (using `ManagedHostWindow` in-window floating for smooth macOS compatibility)
//! - Native Auto-Hide pinning (`ToolDock` pin buttons + pinned edge strips)
//! - `ControlRecycling` preserving live `CadViewportControl` state across drags/splits/tabs
//! - Shadow Studio graphite theme overrides layered cleanly over `DockFluentTheme` (`Compact`)
//! - JSON dock layout serialization/restoration via `ferrodock-serializer-system-text-json-reactiveui`

use crate::palettes::build_palette_body_for_dock;
use crate::palettes_extra::build_independent_agent_dock;
use crate::state::StudioAppState;
use ferrodock_controls_deferred_content_control::DeferredContentPresentationSettings;
use ferrodock_controls_recycling::{ControlRecycling, ControlRecyclingDataTemplate};
use ferrodock_ferro::controls::{DockControl, DocumentTabStrip};
use ferrodock_ferro::themes::{DockDensityStyle, IDockThemeManager};
use ferrodock_ferro_themes_fluent::{DockFluentTheme, DockFluentThemeManager};
use ferrodock_model::controls::IRootDock;
use ferrodock_model::core::{
    Alignment, DockCapabilityPolicy, DockCapabilityPolicyImpl, DockFloatingWindowHostMode,
    GripMode, IDock, IDockSerializer, IDockable, IFactory, IFactoryEvents,
    Orientation as DockOrientation,
};
use ferrodock_model_reactiveui::controls::{
    Document, DocumentDock, ProportionalDock, ProportionalDockSplitter, RootDock, Tool, ToolDock,
};
use ferrodock_model_reactiveui::Factory;
use ferroui_base::data::core::{ValueType, ValueTypes};
use ferroui_base::media::Color;
use ferroui_base::styling::{Selectors, Setter, Style, ThemeVariant};
use ferroui_base::{BoxedValue, Ref, Visual};
use ferroui_cad_controls::theme;
use ferroui_controls::templates::FuncDataTemplate;
use ferroui_controls::Application;
use ferroui_view::{ComponentHost, Element};
use netdxf_shadow_studio_ui::{PaletteDockSide, PaletteId};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub const CANVAS_DOC_ID: &str = "cad.viewport";
pub const AGENT_TOOL_ID: &str = "tool.agents";

pub fn palette_tool_id(pid: PaletteId) -> &'static str {
    match pid {
        PaletteId::Properties => "tool.properties",
        PaletteId::Layers => "tool.layers",
        PaletteId::Blocks => "tool.blocks",
        PaletteId::Symbols => "tool.symbols",
        PaletteId::Explorer => "tool.explorer",
        PaletteId::Graph => "tool.graph",
        PaletteId::References => "tool.references",
        PaletteId::Health => "tool.health",
        PaletteId::Modules => "tool.modules",
        PaletteId::Workspaces => "tool.workspaces",
        PaletteId::EditPreviews => "tool.edit_previews",
        PaletteId::Workflows => "tool.workflows",
        PaletteId::Diagnostics => "tool.diagnostics",
        PaletteId::Agents => AGENT_TOOL_ID,
    }
}

pub fn tool_id_to_palette(id: &str) -> Option<PaletteId> {
    match id {
        "tool.properties" => Some(PaletteId::Properties),
        "tool.layers" => Some(PaletteId::Layers),
        "tool.blocks" => Some(PaletteId::Blocks),
        "tool.symbols" => Some(PaletteId::Symbols),
        "tool.explorer" => Some(PaletteId::Explorer),
        "tool.graph" => Some(PaletteId::Graph),
        "tool.references" => Some(PaletteId::References),
        "tool.health" => Some(PaletteId::Health),
        "tool.modules" => Some(PaletteId::Modules),
        "tool.workspaces" => Some(PaletteId::Workspaces),
        "tool.edit_previews" => Some(PaletteId::EditPreviews),
        "tool.workflows" => Some(PaletteId::Workflows),
        "tool.diagnostics" => Some(PaletteId::Diagnostics),
        AGENT_TOOL_ID => Some(PaletteId::Agents),
        _ => None,
    }
}

/// Registers FerroDock types, installs `DockFluentTheme` (`Compact`) + Shadow Studio graphite
/// theme resources on `Application`.
pub fn install_dock_theme(app: &Ref<Application>) {
    ferrodock_ferro::register_types();
    ferrodock_model_reactiveui_ferro::register_types();
    ferrodock_ferro_themes_fluent::register_types();

    app.set_requested_theme_variant(Some(ThemeVariant::dark()));

    // Ensure docked CAD palettes materialize immediately even when a heavy DXF viewport paints first
    DeferredContentPresentationSettings::set_initial_delay(Duration::ZERO);
    DeferredContentPresentationSettings::set_follow_up_delay(Duration::ZERO);
    DeferredContentPresentationSettings::set_reveal_duration(Duration::ZERO);
    DeferredContentPresentationSettings::set_max_presentations_per_pass(32);
    DeferredContentPresentationSettings::set_max_realization_time_per_pass(Duration::from_millis(
        500,
    ));

    let dock_theme = DockFluentTheme::new();
    dock_theme.set_density_style(DockDensityStyle::Compact);
    dock_theme.set_cache_document_tab_content(true);
    app.styles().add(dock_theme.as_style());

    // Hide the redundant single-tab DocumentTabStrip since Shadow Studio renders its own
    // multi-drawing Document Bar right above the FerroDock workspace.
    let hide_doc_tabs = Style::with_selector(Selectors::of_type::<DocumentTabStrip>());
    hide_doc_tabs
        .setters()
        .add(Setter::new(Visual::is_visible_property(), false));
    app.styles().add(hide_doc_tabs);

    // Start from VsCodeDark preset (index 2), then apply Shadow Studio graphite color tokens
    let mgr = DockFluentThemeManager::new();
    mgr.switch_preset(2);

    let res = app.resources();
    let set_color = |key: &str, rgb: u32| {
        let c = Color::new(
            0xFF,
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        );
        res.set(key.to_string(), Some(Rc::new(c) as BoxedValue));
    };
    let set_brush = |key: &str, rgb: u32| {
        let b = theme::brush_rgb(rgb);
        res.set(key.to_string(), Some(Rc::new(b) as BoxedValue));
    };

    set_color("RegionColor", theme::COLOR_BG_ROOT);
    set_brush("DockThemeBackgroundBrush", theme::COLOR_PANEL);
    set_brush("DockSurfaceWorkbenchBrush", theme::COLOR_BG_ROOT);
    set_brush("DockSurfaceSidebarBrush", theme::COLOR_PANEL);
    set_brush("DockSurfacePanelBrush", theme::COLOR_PANEL);
    set_brush("DockSurfaceEditorBrush", theme::COLOR_VIEWPORT_BG);
    set_brush("DockSurfaceHeaderBrush", theme::COLOR_DOCK_TITLE);
    set_brush("DockSurfaceHeaderActiveBrush", theme::COLOR_DOCK_TITLE_ACTIVE);
    set_brush("DockBorderSubtleBrush", theme::COLOR_BORDER_SUBTLE);
    set_brush("DockBorderStrongBrush", theme::COLOR_BORDER_DOCK);
    set_brush("DockSplitterIdleBrush", theme::COLOR_SPLITTER);
    set_brush("DockSplitterHoverBrush", theme::COLOR_ACCENT);
    set_brush("DockSplitterDragBrush", theme::COLOR_ACCENT_STRONG);
    set_brush("DockTabActiveIndicatorBrush", theme::COLOR_DOCK_TAB_ACCENT);
    set_brush("DockTabForegroundBrush", theme::COLOR_TEXT_MUTED);
    set_brush("DockTabSelectedForegroundBrush", theme::COLOR_TEXT_BRIGHT);
    set_brush("DockTabActiveForegroundBrush", theme::COLOR_TEXT_BRIGHT);
    set_brush("DockDocumentTabStripBackgroundBrush", theme::COLOR_DOCK_TAB_STRIP);

    // Add Fluent WinUI hover/pressed highlight on GridSplitter dividers
    let gs_hover = Style::with_selector(
        Selectors::of_type::<ferroui_controls::GridSplitter>().class(":pointerover"),
    );
    gs_hover.setters().add(Setter::new(
        ferroui_controls::primitives::TemplatedControl::background_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(gs_hover);
    let gs_press = Style::with_selector(
        Selectors::of_type::<ferroui_controls::GridSplitter>().class(":pressed"),
    );
    gs_press.setters().add(Setter::new(
        ferroui_controls::primitives::TemplatedControl::background_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT_STRONG)),
    ));
    app.styles().add(gs_press);
}

/// Registers the application-wide `FuncDataTemplate` resolving FerroDock `Document` and `Tool`
/// dockables into live FerroUI controls (`CadViewportControl` center + reactive CAD palettes).
///
/// Each invocation constructs a fresh `ComponentHost` so FerroDock layout rebuilds, side switches,
/// floating/redocking, and fallback builds never attempt to attach a control that already has a
/// visual parent `ContentPresenter`.
pub fn register_dock_templates(
    app: &Ref<Application>,
    state: Rc<StudioAppState>,
    make_center: Rc<dyn Fn() -> Element>,
) {
    let template = FuncDataTemplate::new(
        |data| {
            data.and_then(|v| ValueTypes::try_cast(v, ValueType::of::<Rc<dyn IDockable>>()))
                .and_then(|v| v.downcast_ref::<Rc<dyn IDockable>>().cloned())
                .is_some_and(|d| d.clone().as_tool().is_some() || d.as_document().is_some())
        },
        move |data, _| {
            let dockable = data
                .as_ref()
                .and_then(|v| ValueTypes::try_cast(v, ValueType::of::<Rc<dyn IDockable>>()))
                .and_then(|v| v.downcast_ref::<Rc<dyn IDockable>>().cloned())?;
            let id = dockable.id();
            if id == CANVAS_DOC_ID {
                let mc = Rc::clone(&make_center);
                let host = ComponentHost::with_view(move || mc());
                return Some(host.upcast());
            }
            if id == AGENT_TOOL_ID {
                let s = Rc::clone(&state);
                let host = ComponentHost::with_view(move || {
                    build_independent_agent_dock(Rc::clone(&s))
                });
                return Some(host.upcast());
            }
            if let Some(pid) = tool_id_to_palette(&id) {
                let s = Rc::clone(&state);
                let host = ComponentHost::with_view(move || {
                    build_palette_body_for_dock(Rc::clone(&s), pid)
                });
                return Some(host.upcast());
            }
            None
        },
        false,
    );
    app.data_templates().add(template);
}

/// Live `FerroDock` workspace controller owned by `StudioAppState`.
pub struct StudioDockHost {
    pub dock_control: Ref<DockControl>,
    pub factory: Rc<Factory>,
    pub root: RefCell<Rc<dyn IRootDock>>,
    recycling: Ref<ControlRecycling>,
    _active_sub: Rc<dyn ferroui_system::IDisposable>,
}

impl StudioDockHost {
    pub fn new(
        state: Rc<StudioAppState>,
        initial_palette: PaletteId,
        initial_agent_open: bool,
    ) -> Rc<Self> {
        let factory = Factory::new();
        factory.set_hide_tools_on_close(true);

        let dock_control = DockControl::new();
        dock_control.set_factory(Some(factory.clone()));
        dock_control.set_initialize_factory(true);
        dock_control.set_initialize_layout(true);

        let recycling = ControlRecycling::new();
        recycling.set_try_to_use_id_as_key(true);
        ControlRecyclingDataTemplate::set_control_recycling(
            &dock_control,
            Some(ControlRecycling::as_recycling(recycling.clone())),
        );

        let root: Rc<dyn IRootDock> = Self::build_default_root(
            &factory,
            initial_palette,
            PaletteDockSide::Right,
            initial_agent_open,
        );
        dock_control.set_layout(Some(root.clone()));

        // Sync active palette selection back into StudioController when user clicks a FerroDock tab
        let s_sync = Rc::clone(&state);
        let active_sub = factory.active_dockable_changed(Rc::new(move |args| {
            if let Some(d) = args.dockable()
                && let Some(pid) = tool_id_to_palette(&d.id())
                && pid != PaletteId::Agents
                && let Ok(mut ctrl) = s_sync.controller.try_borrow_mut()
                && ctrl.active_palette != pid
            {
                ctrl.active_palette = pid;
            }
        }));

        Rc::new(Self {
            dock_control,
            factory,
            root: RefCell::new(root),
            recycling,
            _active_sub: active_sub,
        })
    }

    fn make_tool(id: &str, title: &str) -> Rc<Tool> {
        let t = Tool::new();
        t.set_id(id.to_string());
        t.set_title(title.to_string());
        t.set_can_close(true);
        t.set_can_pin(true);
        t.set_can_float(true);
        t.set_can_drag(true);
        t.set_can_drop(true);
        t.set_can_dock_as_document(false);
        t
    }

    fn build_default_root(
        factory: &Rc<Factory>,
        active_palette: PaletteId,
        dock_side: PaletteDockSide,
        agent_open: bool,
    ) -> Rc<RootDock> {
        // Center CAD Viewport DocumentDock
        let canvas_doc = Document::new();
        canvas_doc.set_id(CANVAS_DOC_ID.to_string());
        canvas_doc.set_title("CAD Viewport".to_string());
        canvas_doc.set_can_close(false);
        canvas_doc.set_can_float(false);
        canvas_doc.set_can_drag(false);

        let document_dock = DocumentDock::new();
        document_dock.set_id("Documents".to_string());
        document_dock.set_is_collapsable(false);
        document_dock.set_can_create_document(false);
        document_dock.set_can_close(false);
        document_dock.set_visible_dockables(Some(
            factory.create_list::<Option<Rc<dyn IDockable>>>(vec![Some(canvas_doc.clone())]),
        ));
        document_dock.set_active_dockable(Some(canvas_doc));

        // All 13 CAD Palettes as real draggable/pinnable/floatable FerroDock Tools
        let palette_ids = [
            PaletteId::Properties,
            PaletteId::Layers,
            PaletteId::Blocks,
            PaletteId::Symbols,
            PaletteId::Explorer,
            PaletteId::Graph,
            PaletteId::References,
            PaletteId::Health,
            PaletteId::Modules,
            PaletteId::Workspaces,
            PaletteId::EditPreviews,
            PaletteId::Workflows,
            PaletteId::Diagnostics,
        ];
        let mut tool_list: Vec<Option<Rc<dyn IDockable>>> = Vec::with_capacity(palette_ids.len());
        let mut active_tool: Option<Rc<dyn IDockable>> = None;
        for pid in palette_ids {
            // In Dual mode, Layers & Explorer live exclusively in LeftPalettesDock so every tool ID stays unique.
            if dock_side == PaletteDockSide::Dual
                && matches!(pid, PaletteId::Layers | PaletteId::Explorer)
            {
                continue;
            }
            let t = Self::make_tool(palette_tool_id(pid), pid.short_label());
            if pid == active_palette {
                active_tool = Some(t.clone());
            }
            tool_list.push(Some(t));
        }
        if active_tool.is_none() {
            active_tool = tool_list.first().and_then(|t| t.clone());
        }

        let palette_dock = ToolDock::new();
        palette_dock.set_id("CadPalettesDock".to_string());
        palette_dock.set_proportion(if agent_open { 0.22 } else { 0.25 });
        palette_dock.set_alignment(match dock_side {
            PaletteDockSide::Left => Alignment::Left,
            _ => Alignment::Right,
        });
        palette_dock.set_grip_mode(GripMode::Visible);
        palette_dock.set_auto_hide(true);
        palette_dock.set_is_collapsable(true);
        palette_dock.set_visible_dockables(Some(factory.create_list(tool_list)));
        if let Some(at) = active_tool {
            palette_dock.set_active_dockable(Some(at));
        }

        // Optional independent Shadow Agent ToolDock (far right)
        let agent_tool = Self::make_tool(AGENT_TOOL_ID, "Shadow Agent");
        let agent_dock = ToolDock::new();
        agent_dock.set_id("ShadowAgentDock".to_string());
        agent_dock.set_proportion(0.26);
        agent_dock.set_alignment(Alignment::Right);
        agent_dock.set_grip_mode(GripMode::Visible);
        agent_dock.set_auto_hide(true);
        agent_dock.set_is_collapsable(true);
        agent_dock.set_visible_dockables(Some(
            factory.create_list::<Option<Rc<dyn IDockable>>>(vec![Some(agent_tool.clone())]),
        ));
        agent_dock.set_active_dockable(Some(agent_tool.clone()));

        let mut split_items: Vec<Option<Rc<dyn IDockable>>> = Vec::new();
        match dock_side {
            PaletteDockSide::Left => {
                split_items.push(Some(palette_dock));
                split_items.push(Some(ProportionalDockSplitter::new()));
                split_items.push(Some(document_dock.clone()));
            }
            PaletteDockSide::Dual => {
                // Split primary tools right & Layers/Explorer left (unique IDs, no duplication)
                let layers_tool = Self::make_tool(palette_tool_id(PaletteId::Layers), PaletteId::Layers.short_label());
                let explorer_tool = Self::make_tool(palette_tool_id(PaletteId::Explorer), PaletteId::Explorer.short_label());
                let left_active: Rc<dyn IDockable> = if active_palette == PaletteId::Explorer {
                    explorer_tool.clone()
                } else {
                    layers_tool.clone()
                };
                let left_dock = ToolDock::new();
                left_dock.set_id("LeftPalettesDock".to_string());
                left_dock.set_proportion(0.20);
                left_dock.set_alignment(Alignment::Left);
                left_dock.set_grip_mode(GripMode::Visible);
                left_dock.set_auto_hide(true);
                left_dock.set_is_collapsable(true);
                left_dock.set_visible_dockables(Some(
                    factory.create_list::<Option<Rc<dyn IDockable>>>(vec![
                        Some(layers_tool),
                        Some(explorer_tool),
                    ]),
                ));
                left_dock.set_active_dockable(Some(left_active));
                split_items.push(Some(left_dock));
                split_items.push(Some(ProportionalDockSplitter::new()));
                split_items.push(Some(document_dock.clone()));
                split_items.push(Some(ProportionalDockSplitter::new()));
                split_items.push(Some(palette_dock));
            }
            PaletteDockSide::Right => {
                split_items.push(Some(document_dock.clone()));
                split_items.push(Some(ProportionalDockSplitter::new()));
                split_items.push(Some(palette_dock));
            }
        }
        if agent_open {
            split_items.push(Some(ProportionalDockSplitter::new()));
            split_items.push(Some(agent_dock));
        }

        let main_split = ProportionalDock::new();
        main_split.set_id("MainSplit".to_string());
        main_split.set_orientation(DockOrientation::Horizontal);
        main_split.set_visible_dockables(Some(factory.create_list(split_items)));
        main_split.set_active_dockable(Some(document_dock));

        let root = RootDock::new();
        root.set_id("Root".to_string());
        root.set_is_collapsable(false);
        root.set_floating_window_host_mode(DockFloatingWindowHostMode::Managed);
        root.set_visible_dockables(Some(
            factory.create_list::<Option<Rc<dyn IDockable>>>(vec![Some(main_split.clone())]),
        ));
        root.set_active_dockable(Some(main_split.clone()));
        root.set_default_dockable(Some(main_split));
        root.set_left_pinned_dockables(Some(factory.create_list(Vec::new())));
        root.set_right_pinned_dockables(Some(factory.create_list(Vec::new())));
        root.set_top_pinned_dockables(Some(factory.create_list(Vec::new())));
        root.set_bottom_pinned_dockables(Some(factory.create_list(Vec::new())));
        root
    }

    /// Activates (or restores if closed/hidden) the FerroDock `Tool` for `pid`.
    pub fn activate_palette(&self, pid: PaletteId) {
        let target_id = palette_tool_id(pid).to_string();
        let root_dyn: Rc<dyn IDock> = self.root.borrow().clone();
        let found = self.factory.find_dockable(
            Some(root_dyn),
            Some(Rc::new({
                let tid = target_id.clone();
                move |d: Option<Rc<dyn IDockable>>| d.is_some_and(|x| x.id() == tid)
            })),
        );
        if let Some(dockable) = found {
            self.factory.set_active_dockable(Some(dockable));
        } else {
            let _ = self.factory.restore_dockable_by_id(target_id);
        }
    }

    /// Applies `LOCKUI` bitmask (`2` = lock docked palettes, `8` = lock floating palettes)
    /// directly onto the active FerroDock `IRootDock` capability policy.
    pub fn set_lock_policy(&self, mask: u8) {
        let root = self.root.borrow().clone();
        if mask == 0 {
            root.set_root_dock_capability_policy(None);
            return;
        }
        let policy = DockCapabilityPolicy::new();
        if (mask & 2) != 0 {
            policy.set_can_drag(Some(false));
            policy.set_can_drop(Some(false));
            policy.set_can_close(Some(false));
            policy.set_can_pin(Some(false));
        }
        if (mask & 8) != 0 {
            policy.set_can_float(Some(false));
        }
        let policy_dyn: Rc<dyn DockCapabilityPolicyImpl> = policy;
        root.set_root_dock_capability_policy(Some(policy_dyn));
    }

    /// Rebuilds the FerroDock layout with the chosen side / agent open state after clearing
    /// stale recycled controls so no control is ever attached to two ContentPresenters.
    pub fn rebuild_layout(
        &self,
        active_palette: PaletteId,
        dock_side: PaletteDockSide,
        agent_open: bool,
    ) {
        self.dock_control.set_layout(None);
        self.recycling.clear();
        let next: Rc<dyn IRootDock> =
            Self::build_default_root(&self.factory, active_palette, dock_side, agent_open);
        *self.root.borrow_mut() = next.clone();
        self.dock_control.set_layout(Some(next));
    }

    /// Serializes the active FerroDock layout to JSON.
    pub fn export_layout_json(&self) -> Option<String> {
        let ser = ferrodock_serializer_system_text_json_reactiveui::create_serializer().ok()?;
        let root_dyn: Rc<dyn IRootDock> = self.root.borrow().clone();
        ser.serialize(root_dyn).ok()
    }

    /// Restores a previously serialized FerroDock JSON layout.
    pub fn load_layout_json(&self, json: &str) -> bool {
        let Ok(ser) = ferrodock_serializer_system_text_json_reactiveui::create_serializer() else {
            return false;
        };
        let Ok(Some(restored)) = ser.deserialize::<Rc<dyn IRootDock>>(Some(json)) else {
            return false;
        };
        self.dock_control.set_layout(None);
        self.recycling.clear();
        *self.root.borrow_mut() = restored.clone();
        self.dock_control.set_layout(Some(restored));
        true
    }
}
