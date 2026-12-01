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
use ferrodock_controls_proportional_stack_panel::ProportionalStackPanel;
use ferrodock_controls_recycling::{ControlRecycling, ControlRecyclingDataTemplate};
use ferrodock_ferro::controls::{
    DockControl, DockTarget, DockTargetBase, DocumentControl, DocumentTabStrip,
    DocumentTabStripItem, DragPreviewControl, GlobalDockTarget, ManagedWindowLayer,
    MdiDocumentWindow, PinnedDockControl, ToolChromeControl, ToolControl, ToolPinItemControl,
    ToolPinnedControl, ToolTabStrip, ToolTabStripItem,
};
use ferrodock_ferro::themes::{DockDensityStyle, IDockThemeManager};
use ferrodock_ferro_themes_fluent::{DockFluentTheme, DockFluentThemeManager};
use ferrodock_model::controls::{IDocumentDock, IRootDock};
use ferrodock_model::core::{
    Alignment, DockCapabilityPolicy, DockCapabilityPolicyImpl, DockFloatingWindowHostMode,
    DockOperation, GripMode, IDock, IDockable, IFactory, IFactoryEvents,
    Orientation as DockOrientation,
};
use ferrodock_model_reactiveui::controls::{
    Document, DocumentDock, ProportionalDock, ProportionalDockSplitter, RootDock, Tool, ToolDock,
};
use ferrodock_model_reactiveui::Factory;
use ferrodock_settings::{DockProperties, DockSettings};
use ferroui_base::controls::ResourceKey;
use ferroui_base::data::core::{ValueType, ValueTypes};
use ferroui_base::data::TemplateBinding;
use ferroui_base::input::{Cursor, InputElement, StandardCursorType};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Layoutable, Orientation, VerticalAlignment};
use ferroui_base::media::{Color, FontWeight, Geometry, PenLineCap, PenLineJoin, Stretch};
use ferroui_base::styling::{ControlTheme, Selectors, Setter, Style, ThemeVariant};
use ferroui_base::{BoxedValue, CornerRadius, Ref, Thickness, Visual};
use ferroui_cad_controls::icons::{cad_icon_path, icon_tone_color};
use ferroui_cad_controls::theme;
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::shapes::Path as ShapePath;
use ferroui_controls::templates::{
    FuncControlTemplate, FuncDataTemplate, IControlTemplate, IDataTemplate,
};
use ferroui_controls::{
    Application, Border, Canvas, Control, Grid, Panel, StackPanel, TextBlock, Viewbox,
};
use ferroui_view::{ComponentHost, Element};
use netdxf_shadow_studio_ui::{PaletteDockSide, PaletteId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

pub const CANVAS_DOC_ID: &str = "cad.viewport";
pub const DOC_ID_PREFIX: &str = "doc.";
pub const AGENT_TOOL_ID: &str = "tool.agents";

pub fn doc_dock_id(doc_id: &str) -> String {
    format!("{DOC_ID_PREFIX}{doc_id}")
}

pub fn dock_id_to_doc_id(id: &str) -> Option<&str> {
    id.strip_prefix(DOC_ID_PREFIX)
}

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

pub fn palette_tab_title(pid: PaletteId) -> &'static str {
    match pid {
        PaletteId::Properties => "Properties",
        PaletteId::Layers => "Layers",
        PaletteId::Blocks => "Blocks",
        PaletteId::Symbols => "Symbols",
        PaletteId::Explorer => "Explorer",
        PaletteId::Graph => "Graph",
        PaletteId::References => "Xrefs",
        PaletteId::Health => "Health",
        PaletteId::Modules => "Modules",
        PaletteId::Workspaces => "Workspaces",
        PaletteId::EditPreviews => "Diffs",
        PaletteId::Workflows => "Workflows",
        PaletteId::Diagnostics => "Diag",
        PaletteId::Agents => "Shadow Agent",
    }
}

fn palette_icon_key(id: &str) -> &'static str {
    match id {
        "tool.properties" => "properties",
        "tool.layers" => "layers",
        "tool.blocks" => "BLOCK",
        "tool.symbols" => "blocks",
        "tool.explorer" => "ui-palettes",
        "tool.graph" => "graph",
        "tool.references" => "attach-ref",
        "tool.health" => "diagnostics",
        "tool.modules" => "mod-pid",
        "tool.workspaces" => "workspaces",
        "tool.edit_previews" => "diff-apply",
        "tool.workflows" => "mcp-catalog",
        "tool.diagnostics" => "diagnostics",
        AGENT_TOOL_ID => "agent",
        _ => "properties",
    }
}

/// Per-workspace pro CAD palette organization: curated primary docked tabs (3–4 clean tabs)
/// plus edge auto-hide pinned tool strips so every workspace stays focused and uncluttered.
struct WorkspaceDockPlan {
    primary: &'static [PaletteId],
    pinned_edge: &'static [PaletteId],
}

fn workspace_dock_plan(workspace_name: &str) -> WorkspaceDockPlan {
    if workspace_name.eq_ignore_ascii_case("Graph Analysis") {
        WorkspaceDockPlan {
            primary: &[
                PaletteId::Graph,
                PaletteId::Explorer,
                PaletteId::Properties,
                PaletteId::Diagnostics,
            ],
            pinned_edge: &[PaletteId::Layers, PaletteId::Health],
        }
    } else if workspace_name.eq_ignore_ascii_case("Discipline Analysis") {
        WorkspaceDockPlan {
            primary: &[
                PaletteId::Modules,
                PaletteId::Health,
                PaletteId::Diagnostics,
                PaletteId::Properties,
            ],
            pinned_edge: &[PaletteId::Layers, PaletteId::Symbols, PaletteId::References],
        }
    } else if workspace_name.eq_ignore_ascii_case("Agents & Automation") {
        WorkspaceDockPlan {
            primary: &[
                PaletteId::Properties,
                PaletteId::EditPreviews,
                PaletteId::Workflows,
                PaletteId::Layers,
            ],
            pinned_edge: &[PaletteId::Explorer, PaletteId::Diagnostics],
        }
    } else {
        // Default: Drafting & Annotation
        WorkspaceDockPlan {
            primary: &[
                PaletteId::Properties,
                PaletteId::Layers,
                PaletteId::Blocks,
                PaletteId::Symbols,
            ],
            pinned_edge: &[PaletteId::Explorer, PaletteId::References],
        }
    }
}

/// Registers FerroDock types, installs `DockFluentTheme` (`Compact`) + Shadow Studio graphite
/// theme resources on `Application`.
pub fn install_dock_theme(app: &Ref<Application>) {
    ferrodock_ferro::register_types();
    ferrodock_model_reactiveui_ferro::register_types();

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

    // Style FerroDock's live DocumentTabStrip & DocumentTabStripItem in Shadow Studio graphite so
    // every open CAD drawing tab can be reordered, split side-by-side, torn off, and floated.
    let doc_strip_style = Style::with_selector(Selectors::of_type::<DocumentTabStrip>());
    doc_strip_style.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x181D24)),
    ));
    doc_strip_style.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x36404F)),
    ));
    doc_strip_style.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(0.0, 0.0, 0.0, 1.0),
    ));
    doc_strip_style.setters().add(Setter::new(
        Layoutable::min_height_property(),
        29.0_f64,
    ));
    app.styles().add(doc_strip_style);

    let doc_tab_base = Style::with_selector(Selectors::of_type::<DocumentTabStripItem>());
    doc_tab_base.setters().add(Setter::new(
        Layoutable::min_height_property(),
        28.0_f64,
    ));
    doc_tab_base.setters().add(Setter::new(
        Layoutable::margin_property(),
        Thickness::new(0.0, 2.0, 2.0, 0.0),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::padding_property(),
        Thickness::new(10.0, 3.0, 6.0, 3.0),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::corner_radius_property(),
        CornerRadius::new(4.0, 4.0, 0.0, 0.0),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x1E242D)),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(0x9AA8BA)),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x303947)),
    ));
    doc_tab_base.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(1.0, 1.0, 1.0, 0.0),
    ));
    app.styles().add(doc_tab_base);

    let doc_tab_hover = Style::with_selector(
        Selectors::of_type::<DocumentTabStripItem>().class(":pointerover"),
    );
    doc_tab_hover.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x28313F)),
    ));
    doc_tab_hover.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(0xE8EFF7)),
    ));
    app.styles().add(doc_tab_hover);

    let doc_tab_sel =
        Style::with_selector(Selectors::of_type::<DocumentTabStripItem>().class(":selected"));
    doc_tab_sel.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x252E3A)),
    ));
    doc_tab_sel.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(theme::COLOR_TEXT_BRIGHT)),
    ));
    doc_tab_sel.setters().add(Setter::new(
        TemplatedControl::font_weight_property(),
        FontWeight::SemiBold,
    ));
    doc_tab_sel.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    doc_tab_sel.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(1.0, 2.0, 1.0, 0.0),
    ));
    app.styles().add(doc_tab_sel);

    let doc_ctrl_header = Style::with_selector(Selectors::of_type::<DocumentControl>());
    let doc_header_tpl: Rc<dyn IDataTemplate> = FuncDataTemplate::new(
        |_| true,
        |data, _| {
            let dockable = data
                .as_ref()
                .and_then(|v| ValueTypes::try_cast(v, ValueType::of::<Rc<dyn IDockable>>()))
                .and_then(|v| v.downcast_ref::<Rc<dyn IDockable>>().cloned());
            let title = dockable
                .map(|d| d.title())
                .unwrap_or_else(|| "Drawing".to_string());
            let row = StackPanel::new();
            row.set_orientation(Orientation::Horizontal);
            row.set_spacing(5.0);
            row.set_vertical_alignment(VerticalAlignment::Center);

            let icon_canvas = Canvas::new();
            icon_canvas.set_width(24.0);
            icon_canvas.set_height(24.0);
            let icon_path = ShapePath::new();
            icon_path.set_data(Geometry::parse(cad_icon_path("NEW")).ok());
            icon_path.set_stroke(Some(theme::brush_rgb(theme::COLOR_ACCENT)));
            icon_path.set_stroke_thickness(1.6);
            icon_path.set_stroke_line_cap(PenLineCap::Round);
            icon_path.set_stroke_join(PenLineJoin::Round);
            icon_path.set_stretch(Stretch::None);
            icon_canvas.children().add(&icon_path);
            let icon_vb = Viewbox::new();
            icon_vb.set_width(12.0);
            icon_vb.set_height(12.0);
            icon_vb.set_stretch(Stretch::Uniform);
            icon_vb.set_vertical_alignment(VerticalAlignment::Center);
            icon_vb.set_child(Some(icon_canvas.upcast()));
            row.children().add(&icon_vb);

            let lbl = TextBlock::new();
            lbl.set_text(Some(&title));
            lbl.set_vertical_alignment(VerticalAlignment::Center);
            row.children().add(&lbl);
            Some(row.upcast())
        },
        false,
    );
    doc_ctrl_header.setters().add(Setter::new(
        DocumentControl::header_template_property(),
        Some(doc_header_tpl),
    ));
    app.styles().add(doc_ctrl_header);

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
    set_brush("DockSurfaceSidebarBrush", 0x191E25);
    set_brush("DockSurfacePanelBrush", 0x242A33);
    set_brush("DockSurfaceEditorBrush", theme::COLOR_VIEWPORT_BG);
    set_brush("DockSurfaceHeaderBrush", 0x2B323E);
    set_brush("DockSurfaceHeaderActiveBrush", 0x263B50);

    // Borders, separators & splitters
    set_brush("DockBorderSubtleBrush", 0x3E4857);
    set_brush("DockBorderStrongBrush", 0x526074);
    set_brush("DockSeparatorBrush", 0x3D4757);
    set_brush("DockSplitterIdleBrush", theme::COLOR_SPLITTER);
    set_brush("DockSplitterHoverBrush", theme::COLOR_ACCENT);
    set_brush("DockSplitterDragBrush", theme::COLOR_ACCENT_STRONG);

    // FerroDock tab strip & tab item design tokens (recessed graphite trough + luminous active tab)
    set_brush("DockTabBackgroundBrush", 0x181D24);
    set_brush("DockTabHoverBackgroundBrush", 0x28313E);
    set_brush("DockTabActiveBackgroundBrush", 0x2A323F);
    set_brush("DockTabActiveIndicatorBrush", theme::COLOR_DOCK_TAB_ACCENT);
    set_brush("DockTabForegroundBrush", 0x97A4B6);
    set_brush("DockTabSelectedForegroundBrush", theme::COLOR_TEXT_BRIGHT);
    set_brush("DockTabActiveForegroundBrush", theme::COLOR_TEXT_BRIGHT);
    set_brush("DockDocumentTabStripBackgroundBrush", theme::COLOR_DOCK_TAB_STRIP);

    // Tool Chrome header & action button design tokens
    set_brush("DockToolChromeIconBrush", 0xB8C4D4);
    set_brush("DockChromeButtonForegroundBrush", 0xB8C4D4);
    set_brush("DockChromeButtonHoverBackgroundBrush", 0x3A4557);
    set_brush("DockChromeButtonPressedBackgroundBrush", 0x212730);
    set_brush("DockChromeButtonDangerHoverBrush", 0xC42B1C);

    // FerroDock metric & spacing design tokens
    let set_f64 = |key: &str, v: f64| {
        res.set(key.to_string(), Some(Rc::new(v) as BoxedValue));
    };
    let set_thick = |key: &str, v: Thickness| {
        res.set(key.to_string(), Some(Rc::new(v) as BoxedValue));
    };
    set_f64("DockFontSizeNormal", 11.0);
    set_f64("DockHeaderHeight", 26.0);
    set_f64("DockTabHeight", 28.0);
    set_f64("DockTabHorizontalPadding", 7.0);
    set_f64("DockToolTabItemMinHeight", 27.0);
    set_f64("DockTabItemMinHeight", 27.0);
    set_f64("DockIconSizeSmall", 11.0);
    set_f64("DockIconSizeNormal", 12.0);
    set_f64("DockCornerRadiusSmall", 3.0);
    set_f64("DockTabContentSpacing", 4.0);
    set_thick("DockTabContentMargin", Thickness::new(0.0, 0.0, 0.0, 0.0));
    set_thick("DockHeaderContentPadding", Thickness::new(0.0, 0.0, 0.0, 0.0));
    set_thick("DockToolTabItemPadding", Thickness::new(6.5, 4.0, 6.5, 4.0));
    set_thick("DockToolTabItemSelectedPadding", Thickness::new(6.5, 4.0, 6.5, 2.0));
    set_thick("DockToolChromeHeaderMargin", Thickness::new(8.0, 2.0, 5.0, 2.0));
    set_thick("DockToolChromeTitleMargin", Thickness::new(0.0, 4.0, 8.0, 4.0));
    set_thick("DockToolChromeMenuIconMargin", Thickness::uniform(2.0));
    set_f64("DockToolChromeDividerThickness", 1.0);
    set_f64("DockChromeButtonWidth", 20.0);
    set_f64("DockChromeButtonHeight", 18.0);
    set_thick("DockChromeButtonPadding", Thickness::uniform(3.0));
    set_thick("DockChromeButtonMargin", Thickness::new(2.0, 0.0, 0.0, 0.0));
    set_f64("DockChromeGripHeight", 4.0);
    set_thick("DockChromeGripMargin", Thickness::new(0.0, 0.0, 4.0, 0.0));

    // Drag Preview & Floating Panel Fluent dark graphite tokens
    res.set(
        "DockTargetIndicatorBrush".to_string(),
        Some(Rc::new(theme::brush_argb(0x7A, 0x38BDF8)) as BoxedValue),
    );
    set_f64("DockTargetSelectorSize", 38.0);
    set_f64("DockTargetSelectorGridMaxSize", 128.0);
    res.set(
        "DockDragPreviewCornerRadius".to_string(),
        Some(Rc::new(CornerRadius::uniform(6.0)) as BoxedValue),
    );
    set_thick(
        "DockDragPreviewHeaderPadding",
        Thickness::new(10.0, 6.0, 10.0, 6.0),
    );
    set_f64("DockDragPreviewHeaderSpacing", 12.0);
    set_f64("DockDragPreviewStatusSpacing", 5.0);
    set_f64("DockDragPreviewFontSize", 11.0);
    set_f64("DockDragPreviewStatusIconSize", 12.0);

    // Ensure managed floating & drag preview settings are active before DockControl layout init
    DockSettings::set_use_managed_windows(true);
    DockSettings::set_floating_window_host_mode(DockFloatingWindowHostMode::Managed);
    DockSettings::set_use_floating_dock_adorner(true);
    DockSettings::set_show_dockable_preview_on_drag(true);
    DockSettings::set_drag_preview_opacity(0.82);
    DockSettings::set_global_docking_proportion(0.28);
    if std::env::var("DOCK_DIAG").is_ok() {
        DockSettings::set_enable_diagnostics_logging(true);
        DockSettings::set_diagnostics_log_handler(Some(std::sync::Arc::new(|msg| {
            eprintln!("[DOCK_DIAG] {msg}");
        })));
    }

    // Install crisp vector CAD DockTarget & GlobalDockTarget ControlThemes (shadows raster PNG defaults)
    res.set(
        ResourceKey::Type(DockTarget::TYPE),
        Some(Rc::new(build_vector_dock_target_theme()) as BoxedValue),
    );
    res.set(
        ResourceKey::Type(GlobalDockTarget::TYPE),
        Some(Rc::new(build_vector_global_dock_target_theme()) as BoxedValue),
    );

    // Vector icon + crisp label header template for every FerroDock ToolControl tab
    let tab_header_template: Rc<dyn IDataTemplate> = FuncDataTemplate::new(
        |_| true,
        |data, _| {
            let dockable = data
                .as_ref()
                .and_then(|v| ValueTypes::try_cast(v, ValueType::of::<Rc<dyn IDockable>>()))
                .and_then(|v| v.downcast_ref::<Rc<dyn IDockable>>().cloned());
            let (id, title) = match dockable {
                Some(d) => (d.id(), d.title()),
                None => (String::new(), "Tool".to_string()),
            };
            let row = StackPanel::new();
            row.set_orientation(Orientation::Horizontal);
            row.set_spacing(4.0);
            row.set_vertical_alignment(VerticalAlignment::Center);

            let icon_key = palette_icon_key(&id);
            let icon_canvas = Canvas::new();
            icon_canvas.set_width(24.0);
            icon_canvas.set_height(24.0);
            let icon_path = ShapePath::new();
            icon_path.set_data(Geometry::parse(cad_icon_path(icon_key)).ok());
            icon_path.set_stroke(Some(theme::brush_rgb(icon_tone_color(icon_key))));
            icon_path.set_stroke_thickness(1.6);
            icon_path.set_stroke_line_cap(PenLineCap::Round);
            icon_path.set_stroke_join(PenLineJoin::Round);
            icon_path.set_stretch(Stretch::None);
            icon_canvas.children().add(&icon_path);
            let icon_vb = Viewbox::new();
            icon_vb.set_width(12.0);
            icon_vb.set_height(12.0);
            icon_vb.set_stretch(Stretch::Uniform);
            icon_vb.set_vertical_alignment(VerticalAlignment::Center);
            icon_vb.set_child(Some(icon_canvas.upcast()));
            row.children().add(&icon_vb);

            let lbl = TextBlock::new();
            lbl.set_text(Some(&title));
            lbl.set_vertical_alignment(VerticalAlignment::Center);
            row.children().add(&lbl);
            Some(row.upcast())
        },
        false,
    );
    let tool_ctrl_style = Style::with_selector(Selectors::of_type::<ToolControl>());
    tool_ctrl_style.setters().add(Setter::new(
        ToolControl::header_template_property(),
        Some(tab_header_template),
    ));
    app.styles().add(tool_ctrl_style);

    // Recessed CAD ToolTabStrip trough with subtle top hairline separator
    let tab_strip_style = Style::with_selector(Selectors::of_type::<ToolTabStrip>());
    tab_strip_style.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x181D24)),
    ));
    tab_strip_style.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x36404F)),
    ));
    tab_strip_style.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(0.0, 1.0, 0.0, 0.0),
    ));
    tab_strip_style.setters().add(Setter::new(
        TemplatedControl::padding_property(),
        Thickness::new(3.0, 0.0, 3.0, 0.0),
    ));
    app.styles().add(tab_strip_style);

    // Pro CAD ToolTabStripItem states: clean spacing, subtle hover, luminous 2px cyan active bar
    let tab_item_base = Style::with_selector(Selectors::of_type::<ToolTabStripItem>());
    tab_item_base.setters().add(Setter::new(
        Layoutable::margin_property(),
        Thickness::new(0.0, 0.0, 2.0, 0.0),
    ));
    tab_item_base.setters().add(Setter::new(
        Layoutable::min_height_property(),
        28.0,
    ));
    app.styles().add(tab_item_base);

    let tab_item_hover =
        Style::with_selector(Selectors::of_type::<ToolTabStripItem>().class(":pointerover"));
    tab_item_hover.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x28313E)),
    ));
    tab_item_hover.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(0xE6EDF6)),
    ));
    app.styles().add(tab_item_hover);

    let tab_item_sel =
        Style::with_selector(Selectors::of_type::<ToolTabStripItem>().class(":selected"));
    tab_item_sel.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x252D38)),
    ));
    tab_item_sel.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(theme::COLOR_TEXT_BRIGHT)),
    ));
    tab_item_sel.setters().add(Setter::new(
        TemplatedControl::font_weight_property(),
        FontWeight::SemiBold,
    ));
    tab_item_sel.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    tab_item_sel.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(0.0, 0.0, 0.0, 2.0),
    ));
    app.styles().add(tab_item_sel);

    let tab_item_sel_hover = Style::with_selector(
        Selectors::of_type::<ToolTabStripItem>()
            .class(":selected")
            .class(":pointerover"),
    );
    tab_item_sel_hover.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x2C3645)),
    ));
    tab_item_sel_hover.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(tab_item_sel_hover);

    // Inactive ToolChromeControl header grip contrast (DockSurfaceHeaderBrush vs panel body)
    let chrome_grip = Style::with_selector(
        Selectors::of_type::<ToolChromeControl>()
            .template()
            .of_type::<Grid>()
            .name("PART_Grip"),
    );
    chrome_grip.setters().add(Setter::new(
        ferroui_controls::Panel::background_property(),
        Some(theme::brush_rgb(0x2B323E)),
    ));
    app.styles().add(chrome_grip);

    // Generous auto-hide expanded flyout minimum dimensions (PinnedDockControl)
    let pinned_dock_style = Style::with_selector(Selectors::of_type::<PinnedDockControl>());
    pinned_dock_style.setters().add(Setter::new(
        PinnedDockControl::minimum_pinned_width_property(),
        340.0_f64,
    ));
    pinned_dock_style.setters().add(Setter::new(
        PinnedDockControl::minimum_pinned_height_property(),
        260.0_f64,
    ));
    app.styles().add(pinned_dock_style);

    let pinned_dock_content = Style::with_selector(
        Selectors::of_type::<PinnedDockControl>()
            .template()
            .of_type::<ferroui_controls::ContentControl>()
            .name("PART_PinnedDock"),
    );
    pinned_dock_content.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x242A33)),
    ));
    pinned_dock_content.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x4B5B70)),
    ));
    pinned_dock_content.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::uniform(1.0),
    ));
    app.styles().add(pinned_dock_content);

    // Sleek vertical auto-hide edge pinned rail (ToolPinnedControl + ToolPinItemControl template borders)
    let pinned_rail_panel = Style::with_selector(
        Selectors::of_type::<ToolPinnedControl>()
            .template()
            .descendant()
            .of_type::<StackPanel>(),
    );
    pinned_rail_panel.setters().add(Setter::new(
        ferroui_controls::Panel::background_property(),
        Some(theme::brush_rgb(0x181D24)),
    ));
    app.styles().add(pinned_rail_panel);

    let pin_item_border = Style::with_selector(
        Selectors::of_type::<ToolPinItemControl>()
            .template()
            .of_type::<Border>(),
    );
    pin_item_border.setters().add(Setter::new(
        Border::background_property(),
        Some(theme::brush_rgb(0x222933)),
    ));
    pin_item_border.setters().add(Setter::new(
        Border::border_brush_property(),
        Some(theme::brush_rgb(0x3A4556)),
    ));
    pin_item_border.setters().add(Setter::new(
        Border::border_thickness_property(),
        Thickness::uniform(1.0),
    ));
    pin_item_border.setters().add(Setter::new(
        Border::corner_radius_property(),
        CornerRadius::uniform(3.0),
    ));
    pin_item_border.setters().add(Setter::new(
        ferroui_controls::Decorator::padding_property(),
        Thickness::new(10.0, 5.0, 10.0, 5.0),
    ));
    pin_item_border.setters().add(Setter::new(
        Layoutable::min_width_property(),
        76.0_f64,
    ));
    pin_item_border.setters().add(Setter::new(
        Layoutable::min_height_property(),
        28.0_f64,
    ));
    app.styles().add(pin_item_border);

    let pin_item_border_hover = Style::with_selector(
        Selectors::of_type::<ToolPinItemControl>()
            .class(":pointerover")
            .template()
            .of_type::<Border>(),
    );
    pin_item_border_hover.setters().add(Setter::new(
        Border::background_property(),
        Some(theme::brush_rgb(0x2B384A)),
    ));
    pin_item_border_hover.setters().add(Setter::new(
        Border::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(pin_item_border_hover);

    let pin_item = Style::with_selector(Selectors::of_type::<ToolPinItemControl>());
    pin_item.setters().add(Setter::new(
        Layoutable::margin_property(),
        Thickness::new(3.0, 4.0, 3.0, 4.0),
    ));
    pin_item.setters().add(Setter::new(
        TemplatedControl::font_size_property(),
        12.0,
    ));
    pin_item.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(0xB4C0D1)),
    ));
    app.styles().add(pin_item);

    let pin_item_hover =
        Style::with_selector(Selectors::of_type::<ToolPinItemControl>().class(":pointerover"));
    pin_item_hover.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(theme::COLOR_TEXT_BRIGHT)),
    ));
    app.styles().add(pin_item_hover);

    // Hover highlight for our vector dock selector tiles
    let sel_hover = Style::with_selector(
        Selectors::of_type::<Border>()
            .class("cad-dock-selector")
            .class(":pointerover"),
    );
    sel_hover.setters().add(Setter::new(
        Border::background_property(),
        Some(theme::brush_argb(0xF5, 0x244766)),
    ));
    sel_hover.setters().add(Setter::new(
        Border::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(sel_hover);

    // Crisp luminous cyan outline + compact floating ghost sizing on DragPreviewControl
    let drag_preview_host = Style::with_selector(Selectors::of_type::<DragPreviewControl>());
    drag_preview_host.setters().add(Setter::new(
        Layoutable::max_width_property(),
        310.0_f64,
    ));
    drag_preview_host.setters().add(Setter::new(
        Layoutable::max_height_property(),
        235.0_f64,
    ));
    app.styles().add(drag_preview_host);

    let drag_preview_border = Style::with_selector(
        Selectors::of_type::<DragPreviewControl>()
            .template()
            .of_type::<Border>(),
    );
    drag_preview_border.setters().add(Setter::new(
        Border::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    drag_preview_border.setters().add(Setter::new(
        Border::border_thickness_property(),
        Thickness::uniform(1.5),
    ));
    app.styles().add(drag_preview_border);

    // Crisp border highlight + comfortable minimum sizes for floating & minimized CAD windows
    let mdi_style = Style::with_selector(Selectors::of_type::<MdiDocumentWindow>());
    mdi_style.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x4F6278)),
    ));
    mdi_style.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::uniform(1.5),
    ));
    mdi_style
        .setters()
        .add(Setter::new(Layoutable::min_width_property(), 340.0_f64));
    mdi_style
        .setters()
        .add(Setter::new(Layoutable::min_height_property(), 260.0_f64));
    app.styles().add(mdi_style);

    // Make the entire MdiDocumentWindow title bar (including the title text inside PART_DragHandle)
    // move the floating window smoothly AND trigger live dock targets for re-docking.
    let mdi_drag_handle = Style::with_selector(
        Selectors::of_type::<MdiDocumentWindow>()
            .template()
            .of_type::<Border>()
            .name("PART_DragHandle"),
    );
    mdi_drag_handle.setters().add(Setter::new(
        InputElement::is_hit_test_visible_property(),
        false,
    ));
    app.styles().add(mdi_drag_handle);

    let mdi_header_style = Style::with_selector(
        Selectors::of_type::<MdiDocumentWindow>()
            .template()
            .of_type::<Border>()
            .name("PART_Header"),
    );
    mdi_header_style.setters().add(Setter::new(
        InputElement::cursor_property(),
        Some(Cursor::new(StandardCursorType::SizeAll)),
    ));
    app.styles().add(mdi_header_style);

    let mdi_grip_grid = Style::with_selector(
        Selectors::of_type::<MdiDocumentWindow>()
            .template()
            .of_type::<Grid>()
            .name("PART_Grid"),
    );
    mdi_grip_grid.setters().add(Setter::new(
        ferroui_controls::Panel::background_property(),
        Some(theme::brush_argb(0, 0)),
    ));
    app.styles().add(mdi_grip_grid);

    let mdi_min_style =
        Style::with_selector(Selectors::of_type::<MdiDocumentWindow>().class(":minimized"));
    mdi_min_style
        .setters()
        .add(Setter::new(Layoutable::min_width_property(), 260.0_f64));
    mdi_min_style
        .setters()
        .add(Setter::new(Layoutable::min_height_property(), 34.0_f64));
    app.styles().add(mdi_min_style);

    let mdi_active_style =
        Style::with_selector(Selectors::of_type::<MdiDocumentWindow>().class(":active"));
    mdi_active_style.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(mdi_active_style);

    // Add Fluent WinUI hover/pressed highlight on GridSplitter dividers
    let gs_hover = Style::with_selector(
        Selectors::of_type::<ferroui_controls::GridSplitter>().class(":pointerover"),
    );
    gs_hover.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT)),
    ));
    app.styles().add(gs_hover);
    let gs_press = Style::with_selector(
        Selectors::of_type::<ferroui_controls::GridSplitter>().class(":pressed"),
    );
    gs_press.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(theme::COLOR_ACCENT_STRONG)),
    ));
    app.styles().add(gs_press);
}

/// Builds a crisp 24×24 two-layer vector SVG diagram illustrating a dock split or tab operation.
fn make_vector_dock_glyph(op: DockOperation) -> Ref<Control> {
    let canvas = Canvas::new();
    canvas.set_width(24.0);
    canvas.set_height(24.0);

    // Outer window chrome outline (`#C8D6E5`)
    let frame = ShapePath::new();
    frame.set_data(Geometry::parse("M2.5 4.5h19v15h-19zM2.5 7.5h19").ok());
    frame.set_stroke(Some(theme::brush_rgb(0xC8D6E5)));
    frame.set_stroke_thickness(1.25);
    frame.set_stroke_line_cap(PenLineCap::Round);
    frame.set_stroke_join(PenLineJoin::Round);
    frame.set_stretch(Stretch::None);
    canvas.children().add(&frame);

    // Highlighted docked target zone fill + bright `#60CDFF` accent border & directional chevron
    let (zone_fill_path, accent_stroke_path) = match op {
        DockOperation::Left => (
            "M3.5 8.5h6.5v10H3.5z",
            "M3.5 8.5h6.5v10H3.5zM16.5 11.2L13.5 13.5L16.5 15.8",
        ),
        DockOperation::Right => (
            "M14 8.5h6.5v10H14z",
            "M14 8.5h6.5v10H14zM7.5 11.2L10.5 13.5L7.5 15.8",
        ),
        DockOperation::Top => (
            "M3.5 8.5h17v4.8H3.5z",
            "M3.5 8.5h17v4.8H3.5zM9.7 17.5L12 15L14.3 17.5",
        ),
        DockOperation::Bottom => (
            "M3.5 13.7h17v4.8H3.5z",
            "M3.5 13.7h17v4.8H3.5zM9.7 9.8L12 12.2L14.3 9.8",
        ),
        _ => (
            "M4 9.5h16v8.5H4z",
            "M4 9.5h16v8.5H4zM4 6.5h6v3H4zM12 11.5v4.5M9.75 13.75h4.5",
        ),
    };

    let fill_layer = ShapePath::new();
    fill_layer.set_data(Geometry::parse(zone_fill_path).ok());
    fill_layer.set_fill(Some(theme::brush_argb(0x66, theme::COLOR_ACCENT)));
    fill_layer.set_stretch(Stretch::None);
    canvas.children().add(&fill_layer);

    let accent_layer = ShapePath::new();
    accent_layer.set_data(Geometry::parse(accent_stroke_path).ok());
    accent_layer.set_stroke(Some(theme::brush_rgb(theme::COLOR_ACCENT)));
    accent_layer.set_stroke_thickness(1.4);
    accent_layer.set_stroke_line_cap(PenLineCap::Round);
    accent_layer.set_stroke_join(PenLineJoin::Round);
    accent_layer.set_stretch(Stretch::None);
    canvas.children().add(&accent_layer);

    let vb = Viewbox::new();
    vb.set_width(22.0);
    vb.set_height(22.0);
    vb.set_stretch(Stretch::Uniform);
    vb.set_horizontal_alignment(HorizontalAlignment::Center);
    vb.set_vertical_alignment(VerticalAlignment::Center);
    vb.set_child(Some(canvas.upcast()));
    vb.upcast()
}

/// Builds a translucent glowing cyan snap-zone indicator border registered with `DockOperation`.
fn make_vector_indicator(name: &str, op: DockOperation) -> Ref<Border> {
    let b = Border::new();
    b.set_name(Some(name.to_string()));
    b.set_background(Some(theme::brush_argb(0x70, 0x38BDF8)));
    b.set_border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)));
    b.set_border_thickness(Thickness::uniform(2.0));
    b.set_corner_radius(CornerRadius::uniform(4.0));
    b.set_margin(Thickness::uniform(4.0));
    b.set_opacity(0.0);
    b.set_is_hit_test_visible(false);
    DockProperties::set_indicator_dock_operation(&b, op);
    b
}

/// Builds a crisp dark-glass rounded vector compass tile registered with `DockOperation`.
fn make_vector_selector(name: &str, op: DockOperation) -> Ref<Border> {
    let tile = Border::new();
    tile.set_name(Some(name.to_string()));
    tile.classes().add("cad-dock-selector");
    tile.set_width(38.0);
    tile.set_height(38.0);
    tile.set_background(Some(theme::brush_argb(0xEA, 0x222933)));
    tile.set_border_brush(Some(theme::brush_rgb(0x586A80)));
    tile.set_border_thickness(Thickness::uniform(1.25));
    tile.set_corner_radius(CornerRadius::uniform(6.0));
    tile.set_horizontal_alignment(HorizontalAlignment::Center);
    tile.set_vertical_alignment(VerticalAlignment::Center);
    tile.set_child(Some(make_vector_dock_glyph(op)));
    DockProperties::set_indicator_dock_operation(&tile, op);
    tile
}

/// Custom vector `ControlTheme` for `FerroDock`'s local `DockTarget` compass.
fn build_vector_dock_target_theme() -> Ref<ControlTheme> {
    let ct = ControlTheme::for_type::<DockTarget>();
    let template = FuncControlTemplate::new(|_, scope| {
        let root = Grid::new();
        root.set_name(Some("PART_IndicatorGrid".to_string()));
        root.set_row_definitions("*,*".parse().unwrap_or_default());
        root.set_column_definitions("*,*".parse().unwrap_or_default());
        scope.register("PART_IndicatorGrid", root.clone().upcast());

        let top_ind = make_vector_indicator("PART_TopIndicator", DockOperation::Top);
        Grid::set_row(&top_ind, 0);
        Grid::set_column(&top_ind, 0);
        Grid::set_column_span(&top_ind, 2);
        top_ind.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_TopIndicator", top_ind.clone().upcast());
        root.children().add(&top_ind);

        let bot_ind = make_vector_indicator("PART_BottomIndicator", DockOperation::Bottom);
        Grid::set_row(&bot_ind, 1);
        Grid::set_column(&bot_ind, 0);
        Grid::set_column_span(&bot_ind, 2);
        bot_ind.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_BottomIndicator", bot_ind.clone().upcast());
        root.children().add(&bot_ind);

        let left_ind = make_vector_indicator("PART_LeftIndicator", DockOperation::Left);
        Grid::set_row(&left_ind, 0);
        Grid::set_row_span(&left_ind, 2);
        Grid::set_column(&left_ind, 0);
        left_ind.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_LeftIndicator", left_ind.clone().upcast());
        root.children().add(&left_ind);

        let right_ind = make_vector_indicator("PART_RightIndicator", DockOperation::Right);
        Grid::set_row(&right_ind, 0);
        Grid::set_row_span(&right_ind, 2);
        Grid::set_column(&right_ind, 1);
        right_ind.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_RightIndicator", right_ind.clone().upcast());
        root.children().add(&right_ind);

        let center_ind = make_vector_indicator("PART_CenterIndicator", DockOperation::Fill);
        Grid::set_row(&center_ind, 0);
        Grid::set_row_span(&center_ind, 2);
        Grid::set_column(&center_ind, 0);
        Grid::set_column_span(&center_ind, 2);
        scope.register("PART_CenterIndicator", center_ind.clone().upcast());
        root.children().add(&center_ind);

        // Selector compass overlay (hidden when ShowIndicatorsOnly == true via style below)
        let sel_panel = Panel::new();
        sel_panel.set_name(Some("PART_SelectorPanel".to_string()));
        Grid::set_row(&sel_panel, 0);
        Grid::set_row_span(&sel_panel, 2);
        Grid::set_column(&sel_panel, 0);
        Grid::set_column_span(&sel_panel, 2);
        scope.register("PART_SelectorPanel", sel_panel.clone().upcast());

        // Sleek dark-glass rounded compass housing
        let compass_plate = Border::new();
        compass_plate.set_width(132.0);
        compass_plate.set_height(132.0);
        compass_plate.set_horizontal_alignment(HorizontalAlignment::Center);
        compass_plate.set_vertical_alignment(VerticalAlignment::Center);
        compass_plate.set_background(Some(theme::brush_argb(0xB8, 0x151A22)));
        compass_plate.set_border_brush(Some(theme::brush_argb(0xCC, 0x45566B)));
        compass_plate.set_border_thickness(Thickness::uniform(1.0));
        compass_plate.set_corner_radius(CornerRadius::uniform(12.0));
        compass_plate.set_padding(Thickness::uniform(4.0));

        let sel_grid = Grid::new();
        sel_grid.set_name(Some("PART_SelectorGrid".to_string()));
        sel_grid.set_row_definitions("*,*,*".parse().unwrap_or_default());
        sel_grid.set_column_definitions("*,*,*".parse().unwrap_or_default());
        scope.register("PART_SelectorGrid", sel_grid.clone().upcast());

        let top_sel = make_vector_selector("PART_TopSelector", DockOperation::Top);
        Grid::set_row(&top_sel, 0);
        Grid::set_column(&top_sel, 1);
        top_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_TopSelector", top_sel.clone().upcast());
        sel_grid.children().add(&top_sel);

        let bot_sel = make_vector_selector("PART_BottomSelector", DockOperation::Bottom);
        Grid::set_row(&bot_sel, 2);
        Grid::set_column(&bot_sel, 1);
        bot_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_BottomSelector", bot_sel.clone().upcast());
        sel_grid.children().add(&bot_sel);

        let left_sel = make_vector_selector("PART_LeftSelector", DockOperation::Left);
        Grid::set_row(&left_sel, 1);
        Grid::set_column(&left_sel, 0);
        left_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_LeftSelector", left_sel.clone().upcast());
        sel_grid.children().add(&left_sel);

        let right_sel = make_vector_selector("PART_RightSelector", DockOperation::Right);
        Grid::set_row(&right_sel, 1);
        Grid::set_column(&right_sel, 2);
        right_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_RightSelector", right_sel.clone().upcast());
        sel_grid.children().add(&right_sel);

        let center_sel = make_vector_selector("PART_CenterSelector", DockOperation::Fill);
        Grid::set_row(&center_sel, 1);
        Grid::set_column(&center_sel, 1);
        scope.register("PART_CenterSelector", center_sel.clone().upcast());
        sel_grid.children().add(&center_sel);

        compass_plate.set_child(Some(sel_grid.upcast()));
        sel_panel.children().add(&compass_plate);
        root.children().add(&sel_panel);
        root.upcast()
    });
    ct.setters().add(Setter::new(
        TemplatedControl::template_property(),
        Some(template as Rc<dyn IControlTemplate>),
    ));

    // Hide selector compass when ShowIndicatorsOnly is true
    let hide_sel = Style::with_selector(
        Selectors::nesting(None)
            .property_equals(DockTargetBase::show_indicators_only_property(), true)
            .template()
            .of_type::<Panel>()
            .name("PART_SelectorPanel"),
    );
    hide_sel
        .setters()
        .add(Setter::new(Visual::is_visible_property(), false));
    ct.children().add(hide_sel);
    ct
}

/// Custom vector `ControlTheme` for `FerroDock`'s outer-edge `GlobalDockTarget`.
fn build_vector_global_dock_target_theme() -> Ref<ControlTheme> {
    let ct = ControlTheme::for_type::<GlobalDockTarget>();
    let template = FuncControlTemplate::new(|_, scope| {
        let root = Panel::new();
        let prop = DockSettings::global_docking_proportion();

        let h_stack = ProportionalStackPanel::new();
        h_stack.set_orientation(Orientation::Horizontal);
        let left_ind = make_vector_indicator("PART_LeftIndicator", DockOperation::Left);
        ProportionalStackPanel::set_proportion(&left_ind, prop);
        scope.register("PART_LeftIndicator", left_ind.clone().upcast());
        let h_mid = Border::new();
        h_mid.set_is_hit_test_visible(false);
        let right_ind = make_vector_indicator("PART_RightIndicator", DockOperation::Right);
        ProportionalStackPanel::set_proportion(&right_ind, prop);
        scope.register("PART_RightIndicator", right_ind.clone().upcast());
        h_stack.children().add(&left_ind);
        h_stack.children().add(&h_mid);
        h_stack.children().add(&right_ind);
        root.children().add(&h_stack);

        let v_stack = ProportionalStackPanel::new();
        v_stack.set_orientation(Orientation::Vertical);
        let top_ind = make_vector_indicator("PART_TopIndicator", DockOperation::Top);
        ProportionalStackPanel::set_proportion(&top_ind, prop);
        scope.register("PART_TopIndicator", top_ind.clone().upcast());
        let v_mid = Border::new();
        v_mid.set_is_hit_test_visible(false);
        let bot_ind = make_vector_indicator("PART_BottomIndicator", DockOperation::Bottom);
        ProportionalStackPanel::set_proportion(&bot_ind, prop);
        scope.register("PART_BottomIndicator", bot_ind.clone().upcast());
        v_stack.children().add(&top_ind);
        v_stack.children().add(&v_mid);
        v_stack.children().add(&bot_ind);
        root.children().add(&v_stack);

        let sel_panel = Panel::new();
        sel_panel.set_name(Some("PART_SelectorPanel".to_string()));
        scope.register("PART_SelectorPanel", sel_panel.clone().upcast());

        let top_sel = make_vector_selector("PART_TopSelector", DockOperation::Top);
        top_sel.set_horizontal_alignment(HorizontalAlignment::Center);
        top_sel.set_vertical_alignment(VerticalAlignment::Top);
        top_sel.set_margin(Thickness::new(0.0, 10.0, 0.0, 0.0));
        top_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_TopSelector", top_sel.clone().upcast());
        sel_panel.children().add(&top_sel);

        let bot_sel = make_vector_selector("PART_BottomSelector", DockOperation::Bottom);
        bot_sel.set_horizontal_alignment(HorizontalAlignment::Center);
        bot_sel.set_vertical_alignment(VerticalAlignment::Bottom);
        bot_sel.set_margin(Thickness::new(0.0, 0.0, 0.0, 10.0));
        bot_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_vertical_targets_property().as_property()),
        );
        scope.register("PART_BottomSelector", bot_sel.clone().upcast());
        sel_panel.children().add(&bot_sel);

        let left_sel = make_vector_selector("PART_LeftSelector", DockOperation::Left);
        left_sel.set_horizontal_alignment(HorizontalAlignment::Left);
        left_sel.set_vertical_alignment(VerticalAlignment::Center);
        left_sel.set_margin(Thickness::new(10.0, 0.0, 0.0, 0.0));
        left_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_LeftSelector", left_sel.clone().upcast());
        sel_panel.children().add(&left_sel);

        let right_sel = make_vector_selector("PART_RightSelector", DockOperation::Right);
        right_sel.set_horizontal_alignment(HorizontalAlignment::Right);
        right_sel.set_vertical_alignment(VerticalAlignment::Center);
        right_sel.set_margin(Thickness::new(0.0, 0.0, 10.0, 0.0));
        right_sel.bind_binding(
            Visual::is_visible_property().as_property(),
            &*TemplateBinding::new(DockTargetBase::show_horizontal_targets_property().as_property()),
        );
        scope.register("PART_RightSelector", right_sel.clone().upcast());
        sel_panel.children().add(&right_sel);

        root.children().add(&sel_panel);
        root.upcast()
    });
    ct.setters().add(Setter::new(
        TemplatedControl::template_property(),
        Some(template as Rc<dyn IControlTemplate>),
    ));

    let hide_sel = Style::with_selector(
        Selectors::nesting(None)
            .property_equals(DockTargetBase::show_indicators_only_property(), true)
            .template()
            .of_type::<Panel>()
            .name("PART_SelectorPanel"),
    );
    hide_sel
        .setters()
        .add(Setter::new(Visual::is_visible_property(), false));
    ct.children().add(hide_sel);
    ct
}

/// Registers the application-wide `FuncDataTemplate` resolving FerroDock `Document` and `Tool`
/// dockables into live FerroUI controls (`CadViewportControl` per drawing + reactive CAD palettes).
///
/// Each invocation constructs a fresh `ComponentHost` so FerroDock layout rebuilds, side switches,
/// document splits, floating/redocking, and drag previews never attempt to attach a control that
/// already has a visual parent `ContentPresenter`.
pub fn register_dock_templates(
    app: &Ref<Application>,
    state: Rc<StudioAppState>,
    make_doc_center: Rc<dyn Fn(Option<String>) -> Element>,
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
                let mc = Rc::clone(&make_doc_center);
                let host = ComponentHost::with_view(move || mc(None));
                return Some(host.upcast());
            }
            if let Some(doc_id) = dock_id_to_doc_id(&id) {
                let mc = Rc::clone(&make_doc_center);
                let did = doc_id.to_string();
                let host = ComponentHost::with_view(move || mc(Some(did.clone())));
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

fn find_visual_descendant<T: ferroui_base::ObjectType>(root: &Ref<Visual>) -> Option<Ref<T>> {
    if let Some(found) = root.clone().cast::<T>() {
        return Some(found);
    }
    for child in root.visual_children().snapshot().iter() {
        if let Some(found) = find_visual_descendant::<T>(child) {
            return Some(found);
        }
    }
    None
}

/// Live `FerroDock` workspace controller owned by `StudioAppState`.
pub struct StudioDockHost {
    pub dock_control: Ref<DockControl>,
    pub factory: Rc<Factory>,
    pub root: RefCell<Rc<dyn IRootDock>>,
    state_weak: std::rc::Weak<StudioAppState>,
    recycling: Ref<ControlRecycling>,
    syncing_docs: Rc<Cell<bool>>,
    _active_sub: Rc<dyn ferroui_system::IDisposable>,
    _closed_sub: Rc<dyn ferroui_system::IDisposable>,
    _window_opened_sub: Rc<dyn ferroui_system::IDisposable>,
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

        let syncing_docs = Rc::new(Cell::new(false));
        let last_drag_layer_pos: Rc<Cell<Option<ferroui_base::Point>>> = Rc::new(Cell::new(None));

        // Live cursor tracking for DragPreviewControl on ManagedWindowLayer:
        // Ensures the translucent floating preview card glides smoothly right under the cursor
        // at compact ghost dimensions across all tool & document drags.
        let dc_drag = dock_control.downgrade();
        let drag_pos_move = Rc::clone(&last_drag_layer_pos);
        let _ = dock_control.add_handler_with(
            InputElement::pointer_moved_event(),
            move |_, e| {
                let Some(dc) = dc_drag.upgrade() else {
                    return;
                };
                if !dc.is_dragging_dock() {
                    return;
                }
                let dc_vis: Ref<Visual> = dc.upcast();
                let Some(layer) = find_visual_descendant::<ManagedWindowLayer>(&dc_vis) else {
                    return;
                };
                let pos = e.get_position(Some(&layer));
                drag_pos_move.set(Some(pos));
                let layer_vis: Ref<Visual> = layer.clone().upcast();
                if let Some(dp) = find_visual_descendant::<DragPreviewControl>(&layer_vis) {
                    let preview_w = 276.0_f64;
                    let preview_h = 176.0_f64;
                    let card_w = 284.0_f64;
                    let card_h = 214.0_f64;
                    if (dp.preview_content_width() - preview_w).abs() > 1.0
                        || !dp.preview_content_width().is_finite()
                    {
                        dp.set_preview_content_width(preview_w);
                    }
                    if (dp.preview_content_height() - preview_h).abs() > 1.0
                        || !dp.preview_content_height().is_finite()
                    {
                        dp.set_preview_content_height(preview_h);
                    }
                    if !dp.width().is_finite() || (dp.width() - card_w).abs() > 1.0 {
                        dp.set_width(card_w);
                    }
                    if !dp.height().is_finite() || (dp.height() - card_h).abs() > 1.0 {
                        dp.set_height(card_h);
                    }
                    let lb = layer.bounds();
                    let max_x = (lb.width - card_w - 6.0).max(4.0);
                    let max_y = (lb.height - card_h - 6.0).max(4.0);
                    let px = (pos.x - 32.0).clamp(4.0, max_x);
                    let py = (pos.y - 14.0).clamp(4.0, max_y);
                    Canvas::set_left(&dp, px);
                    Canvas::set_top(&dp, py);
                }
            },
            RoutingStrategies::BUBBLE,
            true,
        );

        let (initial_dock_side, initial_workspace) = {
            let c = state.controller.borrow();
            (c.palette_dock, c.active_workspace_name.clone())
        };
        let state_weak = Rc::downgrade(&state);
        let (root_dock, to_pin) = Self::build_workspace_root(
            &factory,
            &state_weak,
            &syncing_docs,
            &initial_workspace,
            initial_palette,
            initial_dock_side,
            initial_agent_open,
        );
        let root: Rc<dyn IRootDock> = root_dock;
        dock_control.set_layout(Some(root.clone()));
        for tool in to_pin {
            factory.pin_dockable(Some(tool.clone()));
            let (_, _, pw, ph) = tool.get_pinned_bounds();
            if !pw.is_finite() || pw < 340.0 || !ph.is_finite() || ph < 260.0 {
                let default_w = if tool.id() == AGENT_TOOL_ID { 420.0 } else { 390.0 };
                tool.set_pinned_bounds(0.0, 0.0, default_w, 320.0);
            }
        }

        // Sync active palette & active drawing back into StudioController when user clicks a FerroDock tab
        let s_sync = Rc::clone(&state);
        let syncing_active = Rc::clone(&syncing_docs);
        let active_sub = factory.active_dockable_changed(Rc::new(move |args| {
            if syncing_active.get() || s_sync.shutting_down.get() {
                return;
            }
            let Some(d) = args.dockable() else {
                return;
            };
            let id = d.id();
            if let Some(pid) = tool_id_to_palette(&id)
                && pid != PaletteId::Agents
                && let Ok(mut ctrl) = s_sync.controller.try_borrow_mut()
                && ctrl.active_palette != pid
            {
                ctrl.active_palette = pid;
                return;
            }
            if let Some(doc_id) = dock_id_to_doc_id(&id) {
                let mut switched = false;
                if let Ok(mut ctrl) = s_sync.controller.try_borrow_mut()
                    && ctrl.active_doc().id != doc_id
                    && let Some(idx) = ctrl.documents.iter().position(|doc| doc.id == doc_id)
                {
                    ctrl.switch_document(idx);
                    switched = true;
                }
                if switched {
                    syncing_active.set(true);
                    s_sync.refresh();
                    syncing_active.set(false);
                }
            }
        }));

        // Sync user closing a FerroDock Document tab back into StudioController
        let s_closed = Rc::clone(&state);
        let syncing_close = Rc::clone(&syncing_docs);
        let closed_sub = factory.dockable_closed(Rc::new(move |args| {
            if syncing_close.get() || s_closed.shutting_down.get() {
                return;
            }
            let Some(d) = args.dockable() else {
                return;
            };
            let id = d.id();
            if id == "tool.agents" {
                s_closed.agent_dock_open.set(false);
                s_closed.refresh();
                return;
            }
            if let Some(doc_id) = dock_id_to_doc_id(&id) {
                let mut closed = false;
                if let Ok(mut ctrl) = s_closed.controller.try_borrow_mut()
                    && let Some(idx) = ctrl.documents.iter().position(|doc| doc.id == doc_id)
                {
                    ctrl.close_document(idx);
                    closed = true;
                }
                if closed {
                    s_closed.refresh();
                }
            }
        }));

        // Size & position newly floated Tool and Document windows cleanly right where dropped,
        // preventing full-height sidebar inheritance or offscreen placement.
        let dc_win = dock_control.downgrade();
        let drag_pos_drop = Rc::clone(&last_drag_layer_pos);
        let window_opened_sub = factory.window_opened(Rc::new(move |args| {
            let Some(win) = args.window() else {
                return;
            };
            let is_doc_win = win
                .layout()
                .and_then(|l| l.active_dockable())
                .is_some_and(|d| d.as_document_dock().is_some());
            let (min_w, max_w, def_w, min_h, max_h, def_h) = if is_doc_win {
                (480.0, 820.0, 660.0, 340.0, 560.0, 460.0)
            } else {
                (340.0, 520.0, 400.0, 320.0, 540.0, 500.0)
            };
            let mut w = win.width();
            let mut h = win.height();
            let mut x = win.x();
            let mut y = win.y();
            let mut adjusted = false;
            if w.is_nan() || !(min_w..=max_w).contains(&w) {
                w = def_w;
                adjusted = true;
            }
            if h.is_nan() || !(min_h..=max_h).contains(&h) {
                h = def_h;
                adjusted = true;
            }
            if let Some(drop_pt) = drag_pos_drop.take() {
                x = drop_pt.x - 32.0;
                y = drop_pt.y - 14.0;
                adjusted = true;
            }
            let (layer_w, layer_h) = dc_win
                .upgrade()
                .map(|dc| (dc.bounds().width.max(800.0), dc.bounds().height.max(520.0)))
                .unwrap_or((1280.0, 680.0));
            let max_x = (layer_w - w - 12.0).max(12.0);
            let max_y = (layer_h - h - 8.0).max(8.0);
            if x.is_nan() || x < 12.0 || x > max_x {
                x = if x.is_nan() {
                    320.0_f64.min(max_x)
                } else {
                    x.clamp(12.0, max_x)
                };
                adjusted = true;
            }
            if y.is_nan() || y < 8.0 || y > max_y {
                y = if y.is_nan() {
                    36.0_f64.min(max_y)
                } else {
                    y.clamp(8.0, max_y)
                };
                adjusted = true;
            }
            if adjusted {
                win.set_x(x);
                win.set_y(y);
                win.set_width(w);
                win.set_height(h);
                if let Some(host) = win.host() {
                    host.set_position(x, y);
                    host.set_size(w, h);
                }
            }
        }));

        Rc::new(Self {
            dock_control,
            factory,
            root: RefCell::new(root),
            state_weak,
            recycling,
            syncing_docs,
            _active_sub: active_sub,
            _closed_sub: closed_sub,
            _window_opened_sub: window_opened_sub,
        })
    }

    fn make_document(doc_id: &str, title: &str, dirty: bool) -> Rc<Document> {
        let d = Document::new();
        d.set_id(doc_dock_id(doc_id));
        d.set_title(title.to_string());
        d.set_is_modified(dirty);
        d.set_can_close(true);
        d.set_can_float(true);
        d.set_can_drag(true);
        d.set_can_drop(true);
        d.set_can_pin(false);
        d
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
        let is_agent = id == AGENT_TOOL_ID;
        t.set_min_width(if is_agent { 360.0 } else { 320.0 });
        t.set_min_height(240.0);
        t.set_pinned_bounds(0.0, 0.0, if is_agent { 420.0 } else { 390.0 }, 320.0);
        t
    }

    fn build_workspace_root(
        factory: &Rc<Factory>,
        state_weak: &std::rc::Weak<StudioAppState>,
        syncing_docs: &Rc<Cell<bool>>,
        workspace_name: &str,
        active_palette: PaletteId,
        dock_side: PaletteDockSide,
        agent_open: bool,
    ) -> (Rc<RootDock>, Vec<Rc<dyn IDockable>>) {
        // Center CAD DocumentDock hosting all open CAD drawings as real draggable/floatable Documents
        let mut doc_items: Vec<Option<Rc<dyn IDockable>>> = Vec::new();
        let mut active_doc_item: Option<Rc<dyn IDockable>> = None;
        if let Some(state) = state_weak.upgrade()
            && let Ok(ctrl) = state.controller.try_borrow()
        {
            for (idx, doc) in ctrl.documents.iter().enumerate() {
                let d = Self::make_document(&doc.id, &doc.title, doc.dirty);
                if idx == ctrl.active_doc_index {
                    active_doc_item = Some(d.clone());
                }
                doc_items.push(Some(d));
            }
        }
        if doc_items.is_empty() {
            let fallback = Document::new();
            fallback.set_id(CANVAS_DOC_ID.to_string());
            fallback.set_title("Drawing1".to_string());
            fallback.set_can_close(false);
            fallback.set_can_float(true);
            fallback.set_can_drag(true);
            fallback.set_can_drop(true);
            active_doc_item = Some(fallback.clone());
            doc_items.push(Some(fallback));
        }
        if active_doc_item.is_none() {
            active_doc_item = doc_items.first().and_then(|d| d.clone());
        }

        let document_dock = DocumentDock::new();
        document_dock.set_id("Documents".to_string());
        document_dock.set_title("Drawings".to_string());
        document_dock.set_is_collapsable(false);
        document_dock.set_can_create_document(true);
        document_dock.set_can_close(false);
        document_dock.set_can_drag(true);
        document_dock.set_can_drop(true);
        document_dock.set_can_float(false);
        document_dock.set_enable_window_drag(false);
        let sw_create = state_weak.clone();
        let sync_create = Rc::clone(syncing_docs);
        document_dock.set_document_factory(Some(Rc::new(move || {
            let state = sw_create.upgrade()?;
            sync_create.set(true);
            let created = state.controller.try_borrow_mut().ok().map(|mut ctrl| {
                ctrl.new_blank_document();
                let doc = ctrl.active_doc();
                Self::make_document(&doc.id, &doc.title, doc.dirty) as Rc<dyn IDockable>
            });
            sync_create.set(false);
            if created.is_some() {
                state.refresh();
            }
            created
        })));
        document_dock.set_visible_dockables(Some(factory.create_list(doc_items)));
        if let Some(ad) = active_doc_item {
            document_dock.set_active_dockable(Some(ad));
        }

        // Curated per-workspace CAD palettes: 3–4 focused primary tabs + auto-hide pinned edge strip
        let plan = workspace_dock_plan(workspace_name);
        let mut primary_ids: Vec<PaletteId> = plan.primary.to_vec();
        if active_palette != PaletteId::Agents && !primary_ids.contains(&active_palette) {
            primary_ids.push(active_palette);
        }

        let mut tool_list: Vec<Option<Rc<dyn IDockable>>> = Vec::new();
        let mut active_tool: Option<Rc<dyn IDockable>> = None;
        for pid in &primary_ids {
            if dock_side == PaletteDockSide::Dual
                && matches!(pid, PaletteId::Layers | PaletteId::Explorer)
            {
                continue;
            }
            let t = Self::make_tool(palette_tool_id(*pid), palette_tab_title(*pid));
            if *pid == active_palette {
                active_tool = Some(t.clone());
            }
            tool_list.push(Some(t));
        }
        // Include edge auto-hide tools in the primary dock initially so `init_layout` wires their
        // `owner` and `factory`, then immediately pin them onto the edge rail right after layout init.
        let mut to_pin: Vec<Rc<dyn IDockable>> = Vec::new();
        for pid in plan.pinned_edge {
            if primary_ids.contains(pid)
                || (dock_side == PaletteDockSide::Dual
                    && matches!(pid, PaletteId::Layers | PaletteId::Explorer))
            {
                continue;
            }
            let t = Self::make_tool(palette_tool_id(*pid), palette_tab_title(*pid));
            let t_dyn: Rc<dyn IDockable> = t.clone();
            tool_list.push(Some(t_dyn.clone()));
            to_pin.push(t_dyn);
        }
        if active_tool.is_none() {
            active_tool = tool_list.first().and_then(|t| t.clone());
        }

        let palette_dock = ToolDock::new();
        palette_dock.set_id("CadPalettesDock".to_string());
        palette_dock.set_title("Tool Palettes".to_string());
        palette_dock.set_can_drag(true);
        palette_dock.set_can_float(true);
        palette_dock.set_can_drop(true);
        palette_dock.set_proportion(if agent_open { 0.255 } else { 0.275 });
        palette_dock.set_min_width(340.0);
        palette_dock.set_min_height(240.0);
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
        agent_dock.set_title("Shadow Agent".to_string());
        agent_dock.set_can_drag(true);
        agent_dock.set_can_float(true);
        agent_dock.set_can_drop(true);
        agent_dock.set_proportion(0.285);
        agent_dock.set_min_width(360.0);
        agent_dock.set_min_height(260.0);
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
                let layers_tool = Self::make_tool(
                    palette_tool_id(PaletteId::Layers),
                    palette_tab_title(PaletteId::Layers),
                );
                let explorer_tool = Self::make_tool(
                    palette_tool_id(PaletteId::Explorer),
                    palette_tab_title(PaletteId::Explorer),
                );
                let left_active: Rc<dyn IDockable> = if active_palette == PaletteId::Explorer {
                    explorer_tool.clone()
                } else {
                    layers_tool.clone()
                };
                let left_dock = ToolDock::new();
                left_dock.set_id("LeftPalettesDock".to_string());
                left_dock.set_title("Layers & Explorer".to_string());
                left_dock.set_can_drag(true);
                left_dock.set_can_float(true);
                left_dock.set_can_drop(true);
                left_dock.set_proportion(0.24);
                left_dock.set_min_width(320.0);
                left_dock.set_min_height(240.0);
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
        (root, to_pin)
    }

    /// Recursively collects all FerroDock `Document`s across the main root AND all floating windows.
    fn collect_all_doc_dockables(root: &Rc<dyn IRootDock>) -> Vec<Rc<dyn IDockable>> {
        fn walk_dock(dock: &Rc<dyn IDock>, out: &mut Vec<Rc<dyn IDockable>>) {
            if let Some(vis) = dock.visible_dockables() {
                for item in vis.iter().flatten() {
                    if item.clone().as_document().is_some()
                        && dock_id_to_doc_id(&item.id()).is_some()
                    {
                        out.push(item.clone());
                    }
                    if let Some(sub) = item.as_dock() {
                        walk_dock(&sub, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        let root_dock: Rc<dyn IDock> = root.clone();
        walk_dock(&root_dock, &mut out);
        if let Some(wins) = root.windows() {
            for win in wins.iter().flatten() {
                if let Some(layout) = win.layout() {
                    let sub_dock: Rc<dyn IDock> = layout;
                    walk_dock(&sub_dock, &mut out);
                }
            }
        }
        out
    }

    /// Finds the primary `IDocumentDock` in the main workspace root.
    fn find_primary_document_dock(&self) -> Option<Rc<dyn IDocumentDock>> {
        let root_dyn: Rc<dyn IDock> = self.root.borrow().clone();
        self.factory
            .find_dockable(
                Some(root_dyn),
                Some(Rc::new(|d: Option<Rc<dyn IDockable>>| {
                    d.is_some_and(|x| x.as_document_dock().is_some())
                })),
            )
            .and_then(|d| d.as_document_dock())
    }

    /// Incrementally synchronizes `StudioController::documents` with FerroDock `Document`s across
    /// all docked, split, and floating windows without disturbing user layout changes.
    pub fn sync_documents(&self, state: &StudioAppState) {
        if self.syncing_docs.get() {
            return;
        }
        let Ok(ctrl) = state.controller.try_borrow() else {
            return;
        };
        let desired: Vec<(String, String, bool)> = ctrl
            .documents
            .iter()
            .map(|d| (d.id.clone(), d.title.clone(), d.dirty))
            .collect();
        let active_doc_id = ctrl
            .documents
            .get(ctrl.active_doc_index)
            .map(|d| doc_dock_id(&d.id));
        drop(ctrl);

        self.syncing_docs.set(true);
        let root_ref = self.root.borrow().clone();
        let existing = Self::collect_all_doc_dockables(&root_ref);

        // 1. Remove closed documents that are no longer in StudioController
        for item in &existing {
            let keep = dock_id_to_doc_id(&item.id())
                .is_some_and(|did| desired.iter().any(|(id, _, _)| id == did));
            if !keep {
                self.factory.remove_dockable(Some(item.clone()), false);
            }
        }

        // 2. Update titles/modified flags for existing documents and add newly opened ones
        let primary_dock = self.find_primary_document_dock();
        let mut active_target: Option<Rc<dyn IDockable>> = None;
        for (doc_id, title, dirty) in &desired {
            let full_id = doc_dock_id(doc_id);
            if let Some(found) = existing.iter().find(|d| d.id() == full_id) {
                if found.title() != *title {
                    found.set_title(title.clone());
                }
                if found.is_modified() != *dirty {
                    found.set_is_modified(*dirty);
                }
                if active_doc_id.as_deref() == Some(full_id.as_str()) {
                    active_target = Some(found.clone());
                }
            } else if let Some(ref dock) = primary_dock {
                let doc: Rc<dyn IDockable> = Self::make_document(doc_id, title, *dirty);
                let dock_dyn: Rc<dyn IDock> = dock.clone();
                self.factory.add_dockable(Some(dock_dyn), Some(doc.clone()));
                if active_doc_id.as_deref() == Some(full_id.as_str()) {
                    active_target = Some(doc);
                }
            }
        }

        // 3. Ensure active drawing tab is selected in its owning DocumentDock
        if let Some(target) = active_target {
            let already_active = target
                .owner()
                .and_then(|o| o.as_dock())
                .and_then(|d| d.active_dockable())
                .is_some_and(|a| a.id() == target.id());
            if !already_active {
                self.factory.set_active_dockable(Some(target));
            }
        }
        self.syncing_docs.set(false);
    }

    /// Finds a pinned dockable by ID across all four edge auto-hide rails on the root dock.
    fn find_pinned_by_id(root: &Rc<dyn IRootDock>, target_id: &str) -> Option<Rc<dyn IDockable>> {
        for list in [
            root.left_pinned_dockables(),
            root.right_pinned_dockables(),
            root.top_pinned_dockables(),
            root.bottom_pinned_dockables(),
        ]
        .into_iter()
        .flatten()
        {
            for item in list.iter().flatten() {
                if item.id() == target_id {
                    return Some(item);
                }
            }
        }
        None
    }

    /// Activates the FerroDock `Tool` for `pid`: unpins if auto-hidden on an edge rail,
    /// focuses if already docked, restores if closed, or docks on-demand into `CadPalettesDock`.
    pub fn activate_palette(&self, pid: PaletteId) {
        let target_id = palette_tool_id(pid).to_string();
        let root_ref = self.root.borrow().clone();

        // 1. If auto-hidden in an edge pinned rail, unpin back into its dock & focus it
        if let Some(pinned) = Self::find_pinned_by_id(&root_ref, &target_id) {
            self.factory.pin_dockable(Some(pinned.clone()));
            self.factory.set_active_dockable(Some(pinned));
            return;
        }

        // 2. If already present in the live dock tree, focus it directly
        let root_dyn: Rc<dyn IDock> = root_ref.clone();
        let found = self.factory.find_dockable(
            Some(root_dyn.clone()),
            Some(Rc::new({
                let tid = target_id.clone();
                move |d: Option<Rc<dyn IDockable>>| d.is_some_and(|x| x.id() == tid)
            })),
        );
        if let Some(dockable) = found {
            self.factory.set_active_dockable(Some(dockable));
            return;
        }

        // 3. If previously closed/hidden, restore it
        if self.factory.restore_dockable_by_id(target_id.clone()).is_some() {
            if let Some(restored) = self.factory.find_dockable(
                Some(root_dyn.clone()),
                Some(Rc::new({
                    let tid = target_id.clone();
                    move |d: Option<Rc<dyn IDockable>>| d.is_some_and(|x| x.id() == tid)
                })),
            ) {
                self.factory.set_active_dockable(Some(restored));
            }
            return;
        }

        // 4. On-demand palette not in this workspace's initial curated set: add cleanly to CadPalettesDock
        let cad_dock = self
            .factory
            .find_dockable(
                Some(root_dyn),
                Some(Rc::new(|d: Option<Rc<dyn IDockable>>| {
                    d.is_some_and(|x| x.id() == "CadPalettesDock")
                })),
            )
            .and_then(|d| d.as_dock());
        if let Some(dock) = cad_dock {
            let tool: Rc<dyn IDockable> = Self::make_tool(&target_id, palette_tab_title(pid));
            self.factory.add_dockable(Some(dock), Some(tool.clone()));
            self.factory.set_active_dockable(Some(tool));
        }
    }

    /// Floats the FerroDock `Tool` for `pid` into a movable, resizable managed floating window
    /// positioned cleanly over the drafting canvas with crisp CAD palette proportions.
    pub fn float_palette(&self, pid: PaletteId) {
        let target_id = palette_tool_id(pid).to_string();
        let root_ref = self.root.borrow().clone();
        // If the palette is currently pinned on an edge rail or not yet docked in this workspace,
        // bring it into the active dock first so splitting to a floating window always succeeds.
        if Self::find_pinned_by_id(&root_ref, &target_id).is_some()
            || self
                .factory
                .find_dockable(
                    Some(root_ref.clone() as Rc<dyn IDock>),
                    Some(Rc::new({
                        let tid = target_id.clone();
                        move |d: Option<Rc<dyn IDockable>>| d.is_some_and(|x| x.id() == tid)
                    })),
                )
                .is_none()
        {
            self.activate_palette(pid);
        }
        let root_ref = self.root.borrow().clone();
        let existing_windows = root_ref
            .windows()
            .map(|list| list.count())
            .unwrap_or(0) as f64;
        let root_dyn: Rc<dyn IDock> = root_ref;
        if let Some(dockable) = self.factory.find_dockable(
            Some(root_dyn),
            Some(Rc::new({
                let tid = target_id.clone();
                move |d: Option<Rc<dyn IDockable>>| d.is_some_and(|x| x.id() == tid)
            })),
        ) {
            let x = 350.0 + existing_windows * 28.0;
            let y = 44.0 + existing_windows * 28.0;
            if let Some(owner_dock) = dockable.owner().and_then(|o| o.as_dock()) {
                self.factory
                    .split_to_window(Some(owner_dock), Some(dockable.clone()), x, y, 400.0, 540.0);
            } else {
                self.factory.float_dockable(Some(dockable.clone()));
            }
            self.factory.activate_window(Some(dockable));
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

    /// Rebuilds the FerroDock layout for the active workspace, dock side, and agent open state
    /// after clearing stale recycled controls so no control is ever attached to two presenters.
    pub fn rebuild_layout(
        &self,
        workspace_name: &str,
        active_palette: PaletteId,
        dock_side: PaletteDockSide,
        agent_open: bool,
    ) {
        self.dock_control.set_layout(None);
        self.recycling.clear();
        let (next_root, to_pin) = Self::build_workspace_root(
            &self.factory,
            &self.state_weak,
            &self.syncing_docs,
            workspace_name,
            active_palette,
            dock_side,
            agent_open,
        );
        let next: Rc<dyn IRootDock> = next_root;
        *self.root.borrow_mut() = next.clone();
        self.dock_control.set_layout(Some(next));
        for tool in to_pin {
            self.factory.pin_dockable(Some(tool.clone()));
            let (_, _, pw, ph) = tool.get_pinned_bounds();
            if !pw.is_finite() || pw < 340.0 || !ph.is_finite() || ph < 260.0 {
                let default_w = if tool.id() == AGENT_TOOL_ID { 420.0 } else { 390.0 };
                tool.set_pinned_bounds(0.0, 0.0, default_w, 320.0);
            }
        }
    }

    /// Serializes the active Studio FerroDock layout snapshot to JSON.
    pub fn export_layout_json(&self) -> Option<String> {
        let state = self.state_weak.upgrade()?;
        let ctrl = state.controller.borrow();
        let active_palette = palette_tool_id(ctrl.active_palette);
        let dock_side = match ctrl.palette_dock {
            PaletteDockSide::Left => "left",
            PaletteDockSide::Right => "right",
            PaletteDockSide::Dual => "dual",
        };
        let agent_open = state.agent_dock_open.get_untracked();
        let workspace = ctrl.active_workspace_name.clone();
        let root = self.root.borrow().clone();
        let mut pinned_ids: Vec<String> = Vec::new();
        for list in [
            root.left_pinned_dockables(),
            root.right_pinned_dockables(),
            root.top_pinned_dockables(),
            root.bottom_pinned_dockables(),
        ]
        .into_iter()
        .flatten()
        {
            for item in list.iter().flatten() {
                let id = item.id();
                if !id.is_empty() && !pinned_ids.contains(&id) {
                    pinned_ids.push(id);
                }
            }
        }
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": "netdxf-shadow-dock-layout/v1",
            "workspace": workspace,
            "activePalette": active_palette,
            "dockSide": dock_side,
            "agentOpen": agent_open,
            "pinnedTools": pinned_ids,
        }))
        .ok()
    }

    /// Restores a previously serialized Studio FerroDock layout JSON snapshot.
    pub fn load_layout_json(&self, json: &str) -> bool {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
            return false;
        };
        let Some(obj) = value.as_object() else {
            return false;
        };
        let Some(state) = self.state_weak.upgrade() else {
            return false;
        };

        let workspace = obj
            .get("workspace")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| state.controller.borrow().active_workspace_name.clone());
        let dock_side = match obj.get("dockSide").and_then(|v| v.as_str()) {
            Some("left") => PaletteDockSide::Left,
            Some("right") => PaletteDockSide::Right,
            Some("dual") => PaletteDockSide::Dual,
            _ => state.controller.borrow().palette_dock,
        };
        let agent_open = obj
            .get("agentOpen")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| state.agent_dock_open.get_untracked());
        let active_palette = obj
            .get("activePalette")
            .and_then(|v| v.as_str())
            .and_then(tool_id_to_palette)
            .unwrap_or_else(|| state.controller.borrow().active_palette);

        {
            let mut ctrl = state.controller.borrow_mut();
            ctrl.active_workspace_name = workspace.clone();
            ctrl.active_palette = active_palette;
            ctrl.palette_dock = dock_side;
        }
        state.agent_dock_open.set(agent_open);
        self.rebuild_layout(&workspace, active_palette, dock_side, agent_open);

        if let Some(pinned) = obj.get("pinnedTools").and_then(|v| v.as_array()) {
            let root = self.root.borrow().clone();
            let root_dyn: Rc<dyn IDock> = root.clone();
            for id in pinned.iter().filter_map(|v| v.as_str()) {
                let target_id = id.to_string();
                if let Some(dockable) = self.factory.find_dockable(
                    Some(root_dyn.clone()),
                    Some(Rc::new(move |d: Option<Rc<dyn IDockable>>| {
                        d.is_some_and(|x| x.id() == target_id)
                    })),
                ) && !self.factory.is_dockable_pinned(Some(dockable.clone()), Some(root.clone()))
                {
                    self.factory.pin_dockable(Some(dockable));
                }
            }
        }
        true
    }
}
