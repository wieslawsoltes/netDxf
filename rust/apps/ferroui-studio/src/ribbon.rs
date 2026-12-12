//! Native `FerroRibbon` integration for Shadow CAD Studio.
//!
//! Provides:
//! - `RibbonTitleBar` with AppLogo menu, live document title, hosted `RibbonQuickAccessToolBar`,
//!   embedded live `RibbonSearchBox` (indexing all ribbon controls + all 110 CAD commands),
//!   and `LOCAL CAD` / `Customize Ribbon` / `Help` end chrome.
//! - `RibbonApplicationMenu` (nested File/Save/Export/Utilities/Close menus, live Recent/Open
//!   drawings list, search bar, and Drafting Settings / Customize / Reset footer).
//! - `Ribbon` with `Compact` density, adaptive `GroupByGroup` reduction, `CycleAll` minimize
//!   behavior, floating ribbon groups (`CanFloatGroups`), visibility context menu, KeyTips (`Alt`),
//!   built-in `RibbonCustomizeDialog`, 9 permanent tabs (`Home`, `Insert`, `Annotate`, `Graph`,
//!   `View`, `Manage`, `Output`, `Modules`, `Agents`), 4 reactive contextual tab groups
//!   (`Selection`, `Block Editor`, `Hatch Creation`, `Text Editor`), split buttons with `MenuFlyout`,
//!   slide-out drawers (`RibbonGroup::slide_out_items`), inline Current Layer & Workspace combos,
//!   and rich CAD `RibbonScreenTip`s.

use crate::cad_icons;
use crate::state::{
    brush_text_accent, brush_text_primary, StudioAppState, StudioModal,
};
use ferroribbon::controls::{
    Ribbon, RibbonApplicationMenu, RibbonApplicationMenuItem, RibbonApplicationMenuRecentItem,
    RibbonButton, RibbonColorPicker, RibbonComboBox, RibbonContextualTabGroup, RibbonCustomizePage,
    RibbonGallery, RibbonGalleryItem, RibbonGroup, RibbonMenu, RibbonObjectItemsExt,
    RibbonQuickAccessToolBar, RibbonScreenTip, RibbonScreenTipService, RibbonSearch,
    RibbonSimplifiedLabel, RibbonSpinner, RibbonSplitButton, RibbonStackPanel, RibbonTab,
    RibbonTitleBar, RibbonToggleButton,
};
use ferroribbon_core::collections::{RibbonFixedItems, RibbonReadOnlyList};
use ferroribbon_core::layout::RibbonReductionStrategy;
use ferroribbon_core::search::{RibbonSearchEntry, RibbonSearchEntryOptions};
use ferroribbon_core::{
    RibbonContextualActivation, RibbonDensity, RibbonItemSize, RibbonMinimizeBehavior,
};
use ferroui_base::animation::SignedDuration;
use ferroui_base::controls::{resource_provider_ptr_eq, IResourceProvider, ResourceDictionary};
use ferroui_base::data::core::ValueTypes;
use ferroui_base::input::{Cursor, ICommand, InputElement, KeyboardNavigation, StandardCursorType};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{Color, FontFamily, FontManagerOptions, TextTrimming};
use ferroui_base::metadata::MarkupDelegate;
use ferroui_base::reactive::{Disposable, IDisposable};
use ferroui_base::styling::{Selectors, Setter, Style};
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use ferroui_base::{BoxedValue, CornerRadius, Ref, Thickness, Visual, WeakRef};
use ferroui_controls::automation::AutomationProperties;
use ferroui_controls::primitives::{FlyoutBase, TemplatedControl};
use ferroui_controls::{
    Application, Border, Button, Control, Flyout, Grid, MenuFlyout, PlacementMode, TextBlock,
    TextBox,
};
use ferroui_view::prelude::*;
use netdxf_shadow_agents::AgentPermissionMode;
use netdxf_shadow_studio_ui::{ActiveTool, PaletteId, StudioCommandCatalog};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const SYMBOL_FONT: &str = "ferres://FerroRibbon/Assets/Fonts/uno-fluentui-assets.ttf#Symbols";

/// Configures the symbol font bundled by `FerroRibbon` so Fluent/MDL2 icon glyphs render on macOS/Linux.
pub fn ribbon_font_options() -> FontManagerOptions {
    FontManagerOptions {
        font_family_mappings: Some(HashMap::from([
            ("Segoe Fluent Icons".into(), FontFamily::new(SYMBOL_FONT)),
            ("Segoe MDL2 Assets".into(), FontFamily::new(SYMBOL_FONT)),
        ])),
        ..Default::default()
    }
}

ferroui_base::ferro_thread_local! {
    static INSTALLED_THEMES: RefCell<Vec<(WeakRef<Application>, WeakRef<ResourceDictionary>)>> =
        const { RefCell::new(Vec::new()) };
}

/// Installs `FerroRibbon`'s theme resources and type registrations into the running `Application`.
pub fn install_ribbon_theme(app: &Application) {
    let installed = INSTALLED_THEMES.with_borrow_mut(|entries| {
        entries.retain(|(a, d)| a.upgrade().is_some() && d.upgrade().is_some());
        entries
            .iter()
            .any(|(a, _)| a.upgrade().is_some_and(|a| a.ptr_eq(&app.to_ref())))
    });
    if !installed {
        ferroribbon::register_types();
        app.resources().set(
            "SymbolThemeFontFamily",
            Some(Rc::new(FontFamily::new(SYMBOL_FONT))),
        );
        if let Ok(Some(value)) = ferroribbon::compiled_shared::try_load(
            None,
            "ferres://FerroRibbon/Themes/Generic.xaml",
        ) && let Some(resources) =
            ValueTypes::as_object(&*value).and_then(|v| v.cast::<ResourceDictionary>())
        {
            app.resources().add_merged_dictionary(resources.clone());
            INSTALLED_THEMES.with_borrow_mut(|entries| {
                entries.push((app.to_ref().downgrade(), resources.downgrade()));
            });
        }
    }

    let palette: Rc<dyn IResourceProvider> =
        ferroribbon::theming::RibbonTheme::ensure_resources().into();
    if !contains_merged_provider(&app.resources(), &palette) {
        app.resources().add_merged_dictionary(palette);
    }
    // Apply FerroRibbon's built-in CAD palette + Fluent WinUI 3 dark graphite surface harmonization
    let _ = ferroribbon::theming::RibbonTheme::apply_with_style(
        Some(ferroribbon_core::theming::RibbonThemePalette::cad()),
        ferroribbon_core::theming::RibbonChromeStyle::Neutral,
        ferroribbon_core::theming::RibbonThemeStyle::Cad,
    );
    let set_rb = |key: &str, hex: u32| {
        ferroribbon::theming::RibbonTheme::set_brush_color_for_theme(
            key,
            ferroui_cad_controls::theme::color_rgb(hex),
            Some("Dark"),
        );
    };
    // Exact Shadow Studio web ribbon palette (`cad/ribbon.css`, `cad/cad.css`, `cad/workspace-shell.css`)
    set_rb("RibbonWindowBackgroundBrush", 0x1C2026);
    set_rb("RibbonTitleBarBackgroundBrush", 0x202328);
    set_rb("RibbonChromeBackgroundBrush", 0x272B31);
    set_rb("RibbonCommandBarBackgroundBrush", 0x333941);
    set_rb("RibbonCommandBarBorderBrush", 0x15181D);
    set_rb("RibbonTabSelectedBackgroundBrush", 0x3A4049);
    set_rb("RibbonTabHoverBrush", 0x313740);
    set_rb("RibbonTabIndicatorBrush", 0x58BAFF);
    set_rb("RibbonAccentBrush", 0x58BAFF);
    set_rb("RibbonSeparatorBrush", 0x4B515A);
    set_rb("RibbonItemHoverBrush", 0x4A5360);
    set_rb("RibbonItemBorderHoverBrush", 0x8795A5);
    set_rb("RibbonItemPressedBrush", 0x235B83);
    set_rb("RibbonItemCheckedBrush", 0x1B6698);
    set_rb("RibbonItemCheckedHoverBrush", 0x2478B0);
    set_rb("RibbonItemCheckedBorderBrush", 0x45A3DF);
    set_rb("RibbonGroupCaptionForegroundBrush", 0xD3D7DD);
    set_rb("RibbonPopupBackgroundBrush", 0x333B46);
    set_rb("RibbonPopupBorderBrush", 0x8391A2);
    set_rb("RibbonStatusBarBackgroundBrush", 0x252B34);
    // Layer exact web `#363C44 -> #30363E` linear vertical gradient onto the ribbon command bar
    app.resources().set(
        "RibbonCommandBarBackgroundBrush",
        Some(Rc::new(ferroui_cad_controls::theme::brush_linear_v(0x363C44, 0x30363E)) as BoxedValue),
    );
    app.resources().set(
        "RibbonControlCornerRadius",
        Some(Rc::new(ferroui_base::CornerRadius::uniform(3.0)) as BoxedValue),
    );
    app.resources().set(
        "RibbonPopupCornerRadius",
        Some(Rc::new(ferroui_base::CornerRadius::uniform(
            ferroui_cad_controls::theme::RADIUS_LG,
        )) as BoxedValue),
    );
    RibbonScreenTipService::set_extended_delay(SignedDuration::from_ticks(12_000_000));

    // Non-editable CAD RibbonComboBox: strictly non-selectable/non-editable PART_TextBox
    // (no I-beam cursor, no text selection/focus) with centered text.
    let ro_tb = Style::with_selector(
        Selectors::of_type::<RibbonComboBox>()
            .class("cad-readonly-combo")
            .template()
            .of_type::<TextBox>()
            .name("PART_TextBox"),
    );
    ro_tb
        .setters()
        .add(Setter::new(InputElement::is_hit_test_visible_property(), false));
    ro_tb
        .setters()
        .add(Setter::new(InputElement::focusable_property(), false));
    ro_tb
        .setters()
        .add(Setter::new(KeyboardNavigation::is_tab_stop_property(), false));
    ro_tb
        .setters()
        .add(Setter::new(TextBox::is_read_only_property(), true));
    ro_tb.setters().add(Setter::new(
        TextBox::vertical_content_alignment_property(),
        VerticalAlignment::Center,
    ));
    app.styles().add(ro_tb);
}

/// Configures a `RibbonComboBox` as a vertically centered, strictly non-editable/non-selectable
/// CAD dropdown where text renders via a vertically centered `TextBlock` (zero `TextBox` hit/caret)
/// and clicking anywhere on the control opens/closes its popup.
fn configure_readonly_ribbon_combo(combo: &Ref<RibbonComboBox>) {
    combo.set_is_editable(false);
    // Override RibbonControlBase's default VerticalAlignment::Top so the control centers cleanly
    // inside the Quick Access Toolbar and ribbon rows.
    combo.set_vertical_alignment(VerticalAlignment::Center);
    combo.set_cursor(Some(Cursor::new(StandardCursorType::Arrow)));
    combo.classes().add("cad-readonly-combo");

    let display_label: Rc<RefCell<Option<Ref<TextBlock>>>> = Rc::new(RefCell::new(None));

    // Keep our pure TextBlock label synced whenever RibbonComboBox::Text changes
    {
        let lbl_slot = Rc::clone(&display_label);
        let c_weak = combo.downgrade();
        combo.add_property_changed_handler(Rc::new(move |e| {
            if e.property() == RibbonComboBox::text_property().as_property()
                && let Some(c) = c_weak.upgrade()
                && let Some(lbl) = lbl_slot.borrow().as_ref()
            {
                let txt = c.text().unwrap_or_default();
                if lbl.text().as_deref() != Some(txt.as_str()) {
                    lbl.set_text(Some(txt.as_str()));
                }
            }
        }));
    }

    let lbl_slot_tpl = Rc::clone(&display_label);
    let c_weak_tpl = combo.downgrade();
    let _ = combo.add_handler(TemplatedControl::template_applied_event(), move |_, e| {
        if let Some(tb) = e.name_scope().find_as::<TextBox>("PART_TextBox") {
            tb.set_is_visible(false);
            tb.set_is_read_only(true);
            tb.set_is_hit_test_visible(false);
            tb.set_focusable(false);
            KeyboardNavigation::set_is_tab_stop(&tb, false);
        }
        if let Some(btn) = e.name_scope().find_as::<Button>("PART_DropDownButton") {
            btn.set_vertical_alignment(VerticalAlignment::Stretch);
            btn.set_vertical_content_alignment(VerticalAlignment::Center);
            btn.set_cursor(Some(Cursor::new(StandardCursorType::Arrow)));
        }
        if let Some(b) = e.name_scope().find_as::<Border>("PART_InputBorder") {
            b.set_cursor(Some(Cursor::new(StandardCursorType::Arrow)));
            if let Some(inner_grid) = b.child().and_then(|ch| ch.cast::<Grid>()) {
                let lbl = TextBlock::new();
                lbl.set_name(Some("PART_CadReadOnlyText".into()));
                let initial = c_weak_tpl
                    .upgrade()
                    .and_then(|c| c.text())
                    .unwrap_or_default();
                lbl.set_text(Some(initial.as_str()));
                lbl.set_font_size(12.0);
                lbl.set_foreground(Some(brush_text_primary()));
                lbl.set_vertical_alignment(VerticalAlignment::Center);
                lbl.set_horizontal_alignment(HorizontalAlignment::Stretch);
                lbl.set_text_trimming(<dyn TextTrimming>::character_ellipsis());
                // Compensate for asymmetric font descender metrics so cap-height centers optically
                // with both the input border and the dropdown chevron.
                lbl.set_margin(Thickness::new(7.0, 1.5, 2.0, 0.0));
                lbl.set_is_hit_test_visible(false);
                Grid::set_column(&lbl, 0);
                inner_grid.children().add(&lbl);
                *lbl_slot_tpl.borrow_mut() = Some(lbl);
            }
        }
    });

    let c_press = combo.clone();
    let _ = combo.add_handler(InputElement::pointer_pressed_event(), move |_, e| {
        if e.handled() || !e.properties().is_left_button_pressed {
            return;
        }
        // Let PART_DropDownButton handle clicks on the chevron button itself.
        if let Some(src) = e.source().and_then(|s| s.cast::<Visual>()) {
            let mut cur = Some(src);
            while let Some(v) = cur {
                if v.cast::<Button>().is_some() {
                    return;
                }
                cur = v.visual_parent();
            }
        }
        e.set_handled(true);
        if c_press.is_drop_down_open() {
            c_press.close_drop_down();
        } else {
            let c_open = c_press.clone();
            Dispatcher::ui_thread()
                .post_local(move || c_open.open_drop_down(), DispatcherPriority::NORMAL);
        }
    });
}

fn contains_merged_provider(
    dictionary: &ResourceDictionary,
    target: &Rc<dyn IResourceProvider>,
) -> bool {
    let mut pending = dictionary.merged_dictionaries().snapshot().as_ref().clone();
    let mut visited: Vec<Rc<dyn IResourceProvider>> = Vec::new();
    while let Some(provider) = pending.pop() {
        if resource_provider_ptr_eq(&provider, target) {
            return true;
        }
        if visited
            .iter()
            .any(|entry| resource_provider_ptr_eq(entry, &provider))
        {
            continue;
        }
        if let Some(nested) = provider.resource_dictionary() {
            pending.extend(nested.merged_dictionaries_snapshot().iter().cloned());
        }
        visited.push(provider);
    }
    false
}

type CommandExecFn = Box<dyn Fn(Option<&BoxedValue>)>;
type CommandHandlers = Rc<RefCell<BTreeMap<u64, Rc<dyn Fn()>>>>;

/// Simple closure-backed `ICommand` for Ribbon buttons and menus.
struct StudioCommand {
    exec: CommandExecFn,
    can_exec: Box<dyn Fn() -> bool>,
    handlers: CommandHandlers,
    next_id: Cell<u64>,
}

impl StudioCommand {
    fn new(exec: impl Fn() + 'static) -> Rc<Self> {
        Rc::new(Self {
            exec: Box::new(move |_| exec()),
            can_exec: Box::new(|| true),
            handlers: Rc::new(RefCell::new(BTreeMap::new())),
            next_id: Cell::new(0),
        })
    }

    fn with_guard(exec: impl Fn() + 'static, can_exec: impl Fn() -> bool + 'static) -> Rc<Self> {
        Rc::new(Self {
            exec: Box::new(move |_| exec()),
            can_exec: Box::new(can_exec),
            handlers: Rc::new(RefCell::new(BTreeMap::new())),
            next_id: Cell::new(0),
        })
    }

    fn with_param(exec: impl Fn(Option<&BoxedValue>) + 'static) -> Rc<Self> {
        Rc::new(Self {
            exec: Box::new(exec),
            can_exec: Box::new(|| true),
            handlers: Rc::new(RefCell::new(BTreeMap::new())),
            next_id: Cell::new(0),
        })
    }

    fn notify(&self) {
        let list: Vec<_> = self.handlers.borrow().values().cloned().collect();
        for h in list {
            h();
        }
    }
}

impl ICommand for StudioCommand {
    fn can_execute(&self, _parameter: Option<&BoxedValue>) -> bool {
        (self.can_exec)()
    }

    fn execute(&self, parameter: Option<&BoxedValue>) {
        if (self.can_exec)() {
            (self.exec)(parameter);
        }
    }

    fn can_execute_changed(&self, handler: Rc<dyn Fn()>) -> Rc<dyn IDisposable> {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        self.handlers.borrow_mut().insert(id, handler);
        let weak = Rc::downgrade(&self.handlers);
        Disposable::create(move || {
            if let Some(h) = weak.upgrade() {
                h.borrow_mut().remove(&id);
            }
        })
    }
}

/// Output handles from constructing the native `FerroRibbon` chrome.
pub struct StudioRibbonChrome {
    pub title_bar: Element,
    pub title_bar_ctrl: Ref<RibbonTitleBar>,
    pub ribbon_element: Element,
    pub ribbon: Ref<Ribbon>,
}

/// Builds the complete native `RibbonTitleBar` + `Ribbon` + `RibbonApplicationMenu` +
/// `RibbonQuickAccessToolBar` once for the application lifetime, wiring reactive `effect`
/// updates so focus, floating groups, and popups are never disrupted.
pub fn build_native_ribbon_chrome(state: Rc<StudioAppState>) -> StudioRibbonChrome {
    let ribbon = Ribbon::new();
    ribbon.set_name(Some("ShadowCadRibbon".into()));
    AutomationProperties::set_name(&ribbon, Some("Shadow CAD Studio Ribbon"));
    ribbon.set_density(RibbonDensity::Comfortable);
    ribbon.set_is_adaptive_layout_enabled(true);
    ribbon.set_reduction_strategy(RibbonReductionStrategy::GroupByGroup);
    ribbon.set_is_application_button_visible(false);
    ribbon.set_is_minimize_button_visible(true);
    ribbon.set_minimize_behavior(RibbonMinimizeBehavior::CycleAll);
    ribbon.set_is_display_options_button_visible(true);
    ribbon.set_can_float_groups(true);
    ribbon.set_is_visibility_menu_enabled(true);
    ribbon.set_is_key_tips_enabled(true);
    ribbon.set_is_shortcut_routing_enabled(false);
    ribbon.set_compact_tab_strip_width(880.0);

    // -------------------------------------------------------------------------
    // 1. RibbonApplicationMenu inside Flyout (opened from TitleBar AppIcon)
    // -------------------------------------------------------------------------
    let app_menu = build_application_menu(Rc::clone(&state), &ribbon);
    let app_flyout = Flyout::new();
    app_flyout.set_placement(PlacementMode::BottomEdgeAlignedLeft);
    app_flyout.set_content(Some(Control::boxed(app_menu.clone())));
    ribbon.set_application_menu(Some(app_flyout.clone().upcast::<FlyoutBase>()));
    app_menu.set_ribbon(Some(ribbon.clone()));

    // -------------------------------------------------------------------------
    // 2. Quick Access Tool Bar (hosted inside RibbonTitleBar)
    // -------------------------------------------------------------------------
    let undo_cmd = StudioCommand::with_guard(
        {
            let s = Rc::clone(&state);
            move || {
                s.controller.borrow_mut().undo();
                s.refresh();
            }
        },
        {
            let s = Rc::clone(&state);
            move || !s.controller.borrow().active_doc().undo_stack.is_empty()
        },
    );
    let redo_cmd = StudioCommand::with_guard(
        {
            let s = Rc::clone(&state);
            move || {
                s.controller.borrow_mut().redo();
                s.refresh();
            }
        },
        {
            let s = Rc::clone(&state);
            move || !s.controller.borrow().active_doc().redo_stack.is_empty()
        },
    );

    let qat = RibbonQuickAccessToolBar::new();
    qat.items().add(Some(action_btn(
        "qat.new",
        "New",
        Some("Ctrl+N"),
        "Create a new blank drawing tab.",
        cad_icons::NEW_DOC,
        RibbonItemSize::Small,
        "",
        {
            let s = Rc::clone(&state);
            move || {
                s.controller.borrow_mut().new_blank_document();
                s.refresh();
            }
        },
    )));
    qat.items().add(Some(action_btn(
        "qat.open",
        "Open",
        Some("Ctrl+O"),
        "Open a DXF, DWG, or SHX font file via the native OS file picker.",
        cad_icons::OPEN_DOC,
        RibbonItemSize::Small,
        "",
        {
            let s = Rc::clone(&state);
            move || s.open_file_native()
        },
    )));
    qat.items().add(Some(action_btn(
        "qat.save",
        "Save",
        Some("Ctrl+S"),
        "Save the active drawing (or open Save As if unsaved).",
        cad_icons::SAVE_DOC,
        RibbonItemSize::Small,
        "",
        {
            let s = Rc::clone(&state);
            move || s.save_active_direct()
        },
    )));
    qat.items().add(Some(command_btn(
        "qat.undo",
        "Undo",
        Some("Ctrl+Z"),
        "Undo the last drawing edit.",
        cad_icons::UNDO,
        RibbonItemSize::Small,
        "",
        undo_cmd.clone(),
    )));
    qat.items().add(Some(command_btn(
        "qat.redo",
        "Redo",
        Some("Ctrl+Y"),
        "Redo the previously undone edit.",
        cad_icons::REDO,
        RibbonItemSize::Small,
        "",
        redo_cmd.clone(),
    )));
    qat.items().add(Some(action_btn(
        "qat.fit",
        "Zoom Extents",
        None,
        "Fit all drawing geometry in the viewport.",
        cad_icons::ZOOM_EXTENTS,
        RibbonItemSize::Small,
        "",
        {
            let s = Rc::clone(&state);
            move || {
                s.controller.borrow_mut().zoom_extents();
                s.refresh();
            }
        },
    )));

    // Workspace ComboBox in Quick Access Toolbar
    let workspace_combo = RibbonComboBox::new();
    workspace_combo.set_id(Some("qat.workspace".into()));
    workspace_combo.set_label(Some("Workspace".into()));
    configure_readonly_ribbon_combo(&workspace_combo);
    workspace_combo.set_input_width(166.0);
    workspace_combo.set_margin(Thickness::new(4.0, 0.0, 2.0, 0.0));
    workspace_combo.set_can_add_to_quick_access(false);
    {
        let (ws_names, active_ws) = {
            let ctrl = state.controller.borrow();
            (
                ctrl.workspace_profiles
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>(),
                ctrl.active_workspace_name.clone(),
            )
        };
        for name in ws_names {
            workspace_combo.items().add_native(Some(Rc::new(name)));
        }
        workspace_combo.set_text(Some(active_ws));
    }
    let s_ws_combo = Rc::clone(&state);
    let ws_combo_cmd = StudioCommand::with_param(move |param| {
        if let Some(name) = param.and_then(|v| v.downcast_ref::<String>()) {
            let mut ctrl = s_ws_combo.controller.borrow_mut();
            if ctrl.active_workspace_name != *name && ctrl.apply_workspace_profile(name) {
                drop(ctrl);
                s_ws_combo.sync_dock_layout();
                s_ws_combo.refresh();
            }
        }
    });
    workspace_combo.set_command(Some(ws_combo_cmd));
    qat.items().add(Some(workspace_combo.clone().upcast()));
    ribbon.set_quick_access_tool_bar(Some(qat));

    // -------------------------------------------------------------------------
    // 3. Contextual Tab Groups (Selection, Block Editor, Hatch Creation, Text Editor)
    // -------------------------------------------------------------------------
    add_contextual_group(
        &ribbon,
        "ctx.selection",
        "Selection",
        Color::new(0xFF, 0x3B, 0x82, 0xF6),
        RibbonContextualActivation::None,
    );
    add_contextual_group(
        &ribbon,
        "ctx.bedit",
        "Block Editor",
        Color::new(0xFF, 0xF5, 0x9E, 0x0B),
        RibbonContextualActivation::SelectOnShow,
    );
    add_contextual_group(
        &ribbon,
        "ctx.hatch",
        "Hatch Creation",
        Color::new(0xFF, 0x3D, 0xA9, 0xF5),
        RibbonContextualActivation::SelectOnShow,
    );
    add_contextual_group(
        &ribbon,
        "ctx.text",
        "Text Editor",
        Color::new(0xFF, 0x4C, 0xAF, 0x50),
        RibbonContextualActivation::SelectOnShow,
    );

    // Track split-button MenuFlyouts & checkable active tool highlights
    let mut flyouts: Vec<Ref<MenuFlyout>> = Vec::new();
    let mut tool_toggles: Vec<(ActiveTool, Ref<RibbonToggleButton>)> = Vec::new();
    let mut split_toggles: Vec<(Vec<ActiveTool>, Ref<RibbonSplitButton>)> = Vec::new();
    let mut perm_toggles: Vec<(AgentPermissionMode, Ref<RibbonToggleButton>)> = Vec::new();

    // Inline Current Layer combo in Home -> Layers (92px so all Home groups fit with labels at 1480px)
    let layer_combo = RibbonComboBox::new();
    layer_combo.set_id(Some("home.currentLayer".into()));
    layer_combo.set_label(Some("Current Layer".into()));
    configure_readonly_ribbon_combo(&layer_combo);
    layer_combo.set_input_width(92.0);
    {
        let (init_layers, cur_layer) = {
            let ctrl = state.controller.borrow();
            (
                ctrl.active_doc().studio.layers(),
                ctrl.active_doc().current_layer.clone(),
            )
        };
        for l in init_layers {
            layer_combo.items().add_native(Some(Rc::new(l)));
        }
        layer_combo.set_text(Some(cur_layer));
    }
    let s_lay_cmd = Rc::clone(&state);
    layer_combo.set_command(Some(StudioCommand::with_param(move |param| {
        if let Some(name) = param.and_then(|v| v.downcast_ref::<String>()) {
            let mut ctrl = s_lay_cmd.controller.borrow_mut();
            if ctrl.active_doc().current_layer != *name {
                ctrl.set_current_layer(name);
                drop(ctrl);
                s_lay_cmd.refresh();
            }
        }
    })));

    // -------------------------------------------------------------------------
    // 4. Permanent Ribbon Tabs (Home, Insert, Annotate, Graph, View, Manage, Output, Modules, Agents)
    // -------------------------------------------------------------------------
    let (prop_color_picker, prop_lwt_combo, prop_lt_combo) = build_home_tab(
        &ribbon,
        Rc::clone(&state),
        &layer_combo,
        &mut flyouts,
        &mut tool_toggles,
        &mut split_toggles,
    );
    build_insert_tab(&ribbon, Rc::clone(&state), &mut tool_toggles);
    build_annotate_tab(&ribbon, Rc::clone(&state), &mut flyouts, &mut tool_toggles);
    build_graph_tab(&ribbon, Rc::clone(&state));
    build_view_tab(&ribbon, Rc::clone(&state), &mut tool_toggles);
    build_manage_tab(&ribbon, Rc::clone(&state));
    build_output_tab(&ribbon, Rc::clone(&state));
    build_modules_tab(&ribbon, Rc::clone(&state));
    build_agents_tab(&ribbon, Rc::clone(&state), &mut perm_toggles);

    // -------------------------------------------------------------------------
    // 5. Contextual Ribbon Tabs
    // -------------------------------------------------------------------------
    let spinner_syncing = Rc::new(std::cell::Cell::new(false));
    let (h_scale_spin, h_angle_spin, tx_height_spin, tx_rot_spin) = build_contextual_tabs(
        &ribbon,
        Rc::clone(&state),
        &mut tool_toggles,
        Rc::clone(&spinner_syncing),
    );

    // -------------------------------------------------------------------------
    // 6. Register all CAD Catalog Commands in Ribbon Search
    // -------------------------------------------------------------------------
    for entry in StudioCommandCatalog::entries() {
        let s_cmd = Rc::clone(&state);
        let target = entry.target;
        let action = MarkupDelegate::action(move || {
            if target.eq_ignore_ascii_case("DEMO") {
                s_cmd.modal.set(StudioModal::SamplePicker);
                return;
            }
            s_cmd.execute_command(target);
        });
        let mut kw: Vec<Option<ferroribbon_core::RibbonString>> = entry
            .aliases
            .iter()
            .map(|a| Some((*a).into()))
            .collect();
        kw.push(Some(entry.target.into()));
        kw.push(Some(entry.category.into()));
        let keywords = RibbonFixedItems::new(kw) as RibbonReadOnlyList<_>;
        let search_entry = RibbonSearchEntry::with_options(
            Some(entry.id.into()),
            Some(format!("{} ({})", entry.label, entry.target).into()),
            RibbonSearchEntryOptions {
                path: Some(entry.category.into()),
                description: Some(entry.description.into()),
                keywords: Some(keywords),
                shortcut: (!entry.shortcut.is_empty()).then(|| entry.shortcut.into()),
                target: ferroribbon::mvvm::model_values::from_native(Some(
                    Rc::new(action) as BoxedValue
                )),
                is_enabled: true,
            },
        );
        ribbon.additional_search_entries().add(Some(search_entry));
    }

    // Restore saved ribbon customization if present & persist whenever CUI customization changes
    if let Some(saved_json) = state.controller.borrow().ribbon_state_json.clone() {
        let _ = ribbon.load_state_from_json(Some(saved_json.into()));
    }
    {
        let s_persist = Rc::clone(&state);
        ribbon.add_state_changed(Some(MarkupDelegate::action(move || {
            s_persist.persist_preferences();
        })));
    }
    ribbon.select_tab_id("home");

    // -------------------------------------------------------------------------
    // 7. RibbonTitleBar wired to Ribbon (unified extended client title bar)
    // -------------------------------------------------------------------------
    let title_bar = RibbonTitleBar::new();
    title_bar.set_name(Some("ShadowCadTitleBar".into()));
    title_bar.set_title(Some(state.controller.borrow().active_doc().title.clone()));
    title_bar.set_subtitle(Some("netDxf Shadow Studio".into()));
    title_bar.set_height(38.0);
    title_bar.set_search_width(240.0);
    title_bar.set_app_icon(cad_icons::app_logo());
    title_bar.set_is_app_icon_menu_enabled(true);
    title_bar.set_ribbon(Some(ribbon.clone()));

    let r_cui = ribbon.clone();
    let s_help = Rc::clone(&state);
    let end_chrome = stack_panel()
        .orientation(Orientation::Horizontal)
        .vertical_alignment(VerticalAlignment::Center)
        .spacing(6.0)
        .child(
            border()
                .height(22.0)
                .vertical_alignment(VerticalAlignment::Center)
                .background(Some(ferroui_cad_controls::theme::brush_rgb(
                    ferroui_cad_controls::theme::COLOR_CARD,
                )))
                .border_brush(Some(ferroui_cad_controls::theme::brush_rgb(
                    ferroui_cad_controls::theme::COLOR_BORDER_SUBTLE,
                )))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(
                    ferroui_cad_controls::theme::RADIUS_SM,
                ))
                .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                .child(
                    text_block()
                        .text("LOCAL CAD")
                        .font_size(9.5)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_accent())),
                ),
        )
        .child(
            button()
                .height(24.0)
                .padding(Thickness::new(8.0, 0.0, 8.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .class("cad-chrome-btn")
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(
                    ferroui_cad_controls::theme::RADIUS_MD,
                ))
                .foreground(Some(brush_text_primary()))
                .tool_tip_tip(Some(Rc::new("Customize Ribbon (CUI)".to_string()) as BoxedValue))
                .on_click(move |_| {
                    let _ = r_cui.show_customize_dialog(RibbonCustomizePage::Ribbon);
                })
                .child(
                    text_block()
                        .text("CUI")
                        .font_size(10.5)
                        .vertical_alignment(VerticalAlignment::Center),
                ),
        )
        .child(
            button()
                .width(24.0)
                .height(24.0)
                .padding(Thickness::uniform(0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .class("cad-chrome-btn")
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(
                    ferroui_cad_controls::theme::RADIUS_MD,
                ))
                .tool_tip_tip(Some(Rc::new("Shortcuts & Command Help (F1)".to_string()) as BoxedValue))
                .on_click(move |_| s_help.modal.set(StudioModal::Help))
                .child(ferroui_cad_controls::shell_icon(
                    "help",
                    13.0,
                    ferroui_cad_controls::theme::COLOR_TEXT_PRIMARY,
                )),
        )
        .into_element()
        .mount();
    title_bar.set_end_content(Some(Control::boxed(end_chrome)));

    // Store Ribbon handle on StudioAppState
    *state.ribbon_control.borrow_mut() = Some(ribbon.clone());

    // -------------------------------------------------------------------------
    // 8. Reactive Effect synchronizing Title, Contextual Tabs, Layer/Workspace/Properties combos & Tool toggles
    // -------------------------------------------------------------------------
    {
        let s_eff = Rc::clone(&state);
        let r_eff = ribbon.clone();
        let tb_eff = title_bar.clone();
        let lay_eff = layer_combo.clone();
        let ws_eff = workspace_combo.clone();
        let col_eff = prop_color_picker.clone();
        let lwt_eff = prop_lwt_combo.clone();
        let lt_eff = prop_lt_combo.clone();
        let undo_eff = undo_cmd.clone();
        let redo_eff = redo_cmd.clone();
        let hs_eff = h_scale_spin.clone();
        let ha_eff = h_angle_spin.clone();
        let th_eff = tx_height_spin.clone();
        let tr_eff = tx_rot_spin.clone();
        let spin_sync_eff = Rc::clone(&spinner_syncing);
        let last_ctx = RefCell::new(Vec::<&'static str>::new());
        let last_layers = RefCell::new(Vec::<String>::new());
        let last_linetypes = RefCell::new(Vec::<String>::new());
        let last_ws_names = RefCell::new(Vec::<String>::new());
        effect(move || {
            let _ = s_eff.rev.get();
            let (want_hs, want_ha, want_th, want_tr) = {
                let c = s_eff.controller.borrow();
                (
                    c.aids.hatch_scale,
                    c.aids.hatch_angle_deg,
                    c.aids.text_height,
                    c.aids.text_rotation_deg,
                )
            };
            spin_sync_eff.set(true);
            if (hs_eff.value() - want_hs).abs() > 1e-3 {
                hs_eff.set_numeric_value(want_hs);
            }
            if (ha_eff.value() - want_ha).abs() > 1e-3 {
                ha_eff.set_numeric_value(want_ha);
            }
            if (th_eff.value() - want_th).abs() > 1e-3 {
                th_eff.set_numeric_value(want_th);
            }
            if (tr_eff.value() - want_tr).abs() > 1e-3 {
                tr_eff.set_numeric_value(want_tr);
            }
            spin_sync_eff.set(false);
            let (
                title_text,
                active_tool,
                active_perm,
                has_sel,
                in_bedit,
                cur_layer,
                layers,
                linetypes,
                sel_color_argb,
                sel_color_label,
                layer_color_argb,
                sel_lwt_label,
                sel_lt_label,
                ws_name,
                ws_names,
                clean_screen,
            ) = {
                let ctrl = s_eff.controller.borrow();
                let doc = ctrl.active_doc();
                let t = if doc.dirty {
                    format!("{}*", doc.title)
                } else {
                    doc.title.clone()
                };
                let ls = doc.studio.layers();
                let lts = ctrl.all_linetype_names();
                let layer_row = ctrl
                    .layer_rows("")
                    .into_iter()
                    .find(|r| r.name.eq_ignore_ascii_case(&doc.current_layer));
                let lay_argb = layer_row
                    .as_ref()
                    .map(|r| r.color_argb)
                    .unwrap_or(0xFFE4_E8EF);
                let has_selection = !doc.studio.selection.is_empty();
                let (c_argb, c_lbl, lw_lbl, lt_lbl) = if has_selection {
                    let argb = ctrl.selected_primary_color_argb();
                    let col_lbl = ctrl
                        .selected_property_rows()
                        .into_iter()
                        .find(|r| r.property == "Color")
                        .map(|r| r.value)
                        .unwrap_or_else(|| "ByLayer".to_string());
                    (
                        argb,
                        col_lbl,
                        ctrl.selected_common_lineweight(),
                        ctrl.selected_common_linetype(),
                    )
                } else {
                    (
                        lay_argb,
                        "ByLayer".to_string(),
                        layer_row
                            .as_ref()
                            .map(|r| r.lineweight.clone())
                            .unwrap_or_else(|| "ByLayer".to_string()),
                        layer_row
                            .as_ref()
                            .map(|r| r.linetype.clone())
                            .unwrap_or_else(|| "ByLayer".to_string()),
                    )
                };
                let wn: Vec<String> = ctrl
                    .workspace_profiles
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                (
                    t,
                    ctrl.active_tool,
                    ctrl.agent_session.options.permission_mode,
                    has_selection,
                    doc.studio.active_block.is_some(),
                    doc.current_layer.clone(),
                    ls,
                    lts,
                    c_argb,
                    c_lbl,
                    lay_argb,
                    lw_lbl,
                    lt_lbl,
                    ctrl.active_workspace_name.clone(),
                    wn,
                    ctrl.clean_screen,
                )
            };

            tb_eff.set_title(Some(title_text));
            r_eff.set_is_visible(!clean_screen);
            undo_eff.notify();
            redo_eff.notify();

            // Sync checked state on tool toggle buttons & split buttons
            for (tool, btn) in &tool_toggles {
                let want = Some(*tool == active_tool);
                if btn.is_checked() != want {
                    btn.set_is_checked(want);
                }
            }
            for (tools, btn) in &split_toggles {
                let want = Some(tools.contains(&active_tool));
                if btn.is_checked() != want {
                    btn.set_is_checked(want);
                }
            }
            for (mode, btn) in &perm_toggles {
                let want = Some(*mode == active_perm);
                if btn.is_checked() != want {
                    btn.set_is_checked(want);
                }
            }

            // Sync Home -> Properties ColorPicker, Lineweight, and Linetype controls
            let col_rgb = Color::from_rgb(
                ((sel_color_argb >> 16) & 0xFF) as u8,
                ((sel_color_argb >> 8) & 0xFF) as u8,
                (sel_color_argb & 0xFF) as u8,
            );
            let lay_rgb = Color::from_rgb(
                ((layer_color_argb >> 16) & 0xFF) as u8,
                ((layer_color_argb >> 8) & 0xFF) as u8,
                (layer_color_argb & 0xFF) as u8,
            );
            col_eff.set_automatic_color(lay_rgb);
            if col_eff.selected_color() != Some(col_rgb) {
                col_eff.set_selected_color(Some(col_rgb));
            }
            if col_eff.label().as_deref() != Some(sel_color_label.as_str()) {
                col_eff.set_label(Some(sel_color_label));
            }
            if lwt_eff.text().as_deref() != Some(sel_lwt_label.as_str()) {
                lwt_eff.set_text(Some(sel_lwt_label));
            }
            if *last_linetypes.borrow() != linetypes {
                *last_linetypes.borrow_mut() = linetypes.clone();
                lt_eff.items().clear();
                for lt in &linetypes {
                    lt_eff.items().add_native(Some(Rc::new(lt.clone())));
                }
            }
            if lt_eff.text().as_deref() != Some(sel_lt_label.as_str()) {
                lt_eff.set_text(Some(sel_lt_label));
            }

            // Sync active contextual tab groups
            let mut active_ctx: Vec<&'static str> = Vec::new();
            if has_sel {
                active_ctx.push("ctx.selection");
            }
            if in_bedit {
                active_ctx.push("ctx.bedit");
            }
            if matches!(active_tool, ActiveTool::Hatch | ActiveTool::HatchPoly) {
                active_ctx.push("ctx.hatch");
            }
            if matches!(active_tool, ActiveTool::Text | ActiveTool::MText) {
                active_ctx.push("ctx.text");
            }
            if *last_ctx.borrow() != active_ctx {
                *last_ctx.borrow_mut() = active_ctx.clone();
                let opt_ids: Vec<Option<&str>> = active_ctx.into_iter().map(Some).collect();
                r_eff.set_active_contextual_groups(&opt_ids);
            }

            // Sync Current Layer combo items when layer list changes
            if *last_layers.borrow() != layers {
                *last_layers.borrow_mut() = layers.clone();
                lay_eff.items().clear();
                for l in &layers {
                    lay_eff.items().add_native(Some(Rc::new(l.clone())));
                }
            }
            if lay_eff.text().as_deref() != Some(cur_layer.as_str()) {
                lay_eff.set_text(Some(cur_layer));
            }

            // Sync Workspace combo items
            if *last_ws_names.borrow() != ws_names {
                *last_ws_names.borrow_mut() = ws_names.clone();
                ws_eff.items().clear();
                for w in &ws_names {
                    ws_eff.items().add_native(Some(Rc::new(w.clone())));
                }
            }
            if ws_eff.text().as_deref() != Some(ws_name.as_str()) {
                ws_eff.set_text(Some(ws_name));
            }
        });
    }

    // Close detached popups/flyouts cleanly when owner disposes
    let r_cleanup = ribbon.clone();
    let app_f_cleanup = app_flyout.clone();
    on_cleanup(move || {
        r_cleanup.suspend_popups();
        app_f_cleanup.hide();
        for f in flyouts {
            f.hide();
        }
    });

    StudioRibbonChrome {
        title_bar_ctrl: title_bar.clone(),
        title_bar: title_bar.into_element(),
        ribbon_element: ribbon.clone().into_element(),
        ribbon,
    }
}

fn build_application_menu(
    state: Rc<StudioAppState>,
    ribbon: &Ref<Ribbon>,
) -> Ref<RibbonApplicationMenu> {
    let menu = RibbonApplicationMenu::new();
    menu.set_recent_header(Some("Built-in Samples & Drawings".into()));

    // New
    let new_item = app_menu_item("app.new", "New", cad_icons::NEW_DOC, None, false);
    new_item.items().add(Some(app_menu_item(
        "app.new.blank",
        "Blank Drawing",
        cad_icons::NEW_DOC,
        Some("Create a new empty CAD drawing tab (Ctrl+N)."),
        false,
    )));
    for (id, label, desc) in [
        ("app.sample.pid", "P&ID Process Sample", "Open Piping & Instrumentation diagram sample."),
        ("app.sample.electrical", "Electrical Schematic", "Open industrial electrical schematic sample."),
        ("app.sample.piping", "Piping Layout", "Open process piping layout sample."),
        ("app.sample.architectural", "Architectural Plan", "Open floor plan drawing sample."),
        ("app.sample.mechanical", "Mechanical Blocks", "Open mechanical assembly & block sample."),
        ("app.sample.typography", "Typography & Hatch", "Open SHX text & hatch pattern showcase."),
    ] {
        new_item
            .items()
            .add(Some(app_menu_item(id, label, cad_icons::SYMBOLS, Some(desc), false)));
    }
    menu.items().add(Some(new_item));

    // Open
    let open_item = app_menu_item("app.open", "Open", cad_icons::OPEN_DOC, None, false);
    open_item.items().add(Some(app_menu_item(
        "app.open.file",
        "Open DXF / DWG Drawing...",
        cad_icons::OPEN_DOC,
        Some("Browse and open a local .dxf or .dwg drawing."),
        false,
    )));
    open_item.items().add(Some(app_menu_item(
        "app.open.font",
        "Load SHX Vector Font...",
        cad_icons::TEXT,
        Some("Load a compiled .shx/.shp vector font for CAD text rendering."),
        false,
    )));
    menu.items().add(Some(open_item));

    // Save / Save As
    menu.items().add(Some(app_menu_item(
        "app.save",
        "Save",
        cad_icons::SAVE_DOC,
        Some("Save active drawing immediately (Ctrl+S)."),
        false,
    )));
    menu.items().add(Some(app_menu_item(
        "app.saveAs",
        "Save As…",
        cad_icons::SAVE_DOC,
        Some("Save active drawing to a new file path via OS dialog (Ctrl+Shift+S)."),
        false,
    )));
    menu.items().add(Some(app_menu_item(
        "app.saveAll",
        "Save All Modified",
        cad_icons::SAVE_DOC,
        Some("Save all modified drawings with existing paths."),
        false,
    )));

    // Export
    let export_item = app_menu_item("app.export", "Export", cad_icons::EXPORT, None, true);
    export_item.items().add(Some(app_menu_item(
        "app.export.svg",
        "Export SVG Vector…",
        cad_icons::EXPORT,
        Some("Export the current CAD viewport to scalable SVG."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.png",
        "Export PNG Image…",
        cad_icons::EXPORT,
        Some("Rasterize current viewport via ProGPU or Skia to a PNG image."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.r12",
        "Export DXF R12 (ASCII)…",
        cad_icons::SAVE_DOC,
        Some("Export active drawing in legacy DXF R12 ASCII format."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.dwg",
        "Export DWG…",
        cad_icons::SAVE_DOC,
        Some("Export active drawing as binary DWG."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.json",
        "Export Shadow Snapshot JSON…",
        cad_icons::GRAPH,
        Some("Export immutable Shadow Graph snapshot to JSON."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.csv",
        "Export Schedule CSV…",
        cad_icons::MODULES,
        Some("Export active discipline schedule table to CSV."),
        false,
    )));
    export_item.items().add(Some(app_menu_item(
        "app.export.options",
        "Advanced Format & Export Options…",
        cad_icons::SETTINGS,
        Some("Open advanced format selector (DXF Binary, R12, DWG, SVG, PNG, JSON)."),
        true,
    )));
    menu.items().add(Some(export_item));

    // Drawing Utilities
    let util_item = app_menu_item("app.utilities", "Drawing Utilities", cad_icons::HEALTH, None, true);
    util_item.items().add(Some(app_menu_item(
        "app.util.units",
        "Drawing Units… (UNITS)",
        cad_icons::UNITS,
        Some("Configure linear display format (Decimal, Architectural, Fractional) and precision."),
        false,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.dimstyle",
        "Dimension Style… (DIMSTYLE)",
        cad_icons::DIMENSION,
        Some("Configure dimension text height, arrow size, and drafting standards."),
        false,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.audit",
        "Health & Audit",
        cad_icons::HEALTH,
        Some("Check drawing integrity, tiny gaps, and duplicate geometry."),
        true,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.purge",
        "Purge Unused",
        cad_icons::PURGE,
        Some("Remove unused layers and definitions."),
        false,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.previews",
        "Edit Previews",
        cad_icons::PROPERTIES,
        Some("Inspect and apply staged edit diff previews."),
        false,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.workflows",
        "Workflow Recorder",
        cad_icons::WORKSPACES,
        Some("Record and replay deterministic CAD workflows."),
        false,
    )));
    util_item.items().add(Some(app_menu_item(
        "app.util.diag",
        "Render Diagnostics",
        cad_icons::SETTINGS,
        Some("View render telemetry and font coverage."),
        false,
    )));
    menu.items().add(Some(util_item));

    // Print / Page Setup
    menu.items().add(Some(app_menu_item(
        "app.print",
        "Print / Page Setup…",
        cad_icons::EXPORT,
        Some("Configure paper size, plot scale, CTB style, and plot to vector SVG or PNG."),
        true,
    )));

    // Close
    let close_item = app_menu_item("app.close", "Close", cad_icons::ERASE, None, true);
    close_item.items().add(Some(app_menu_item(
        "app.close.current",
        "Close Current Drawing",
        cad_icons::ERASE,
        Some("Close the active drawing tab."),
        false,
    )));
    close_item.items().add(Some(app_menu_item(
        "app.close.others",
        "Close Other Drawings",
        cad_icons::ERASE,
        Some("Keep only the active drawing open."),
        false,
    )));
    menu.items().add(Some(close_item));

    // Reactive Recent Files + Pinned Built-in Samples list
    {
        let menu_rec = menu.clone();
        let s_rec_sync = Rc::clone(&state);
        effect(move || {
            let recents = s_rec_sync.recent_files.get();
            menu_rec.recent_items().clear();
            for path_str in &recents {
                let fname = std::path::Path::new(path_str)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path_str);
                let r = RibbonApplicationMenuRecentItem::new();
                r.set_title(Some(fname.to_string()));
                r.set_path(Some(path_str.clone()));
                r.set_is_pinned(false);
                menu_rec.recent_items().add(Some(r));
            }
            for (title, path, pinned) in [
                ("P&ID Process Plant", "Built-in Sample › pid", true),
                ("Electrical One-Line", "Built-in Sample › electrical", true),
                ("Piping Isometric", "Built-in Sample › piping", false),
                ("Architectural Floor Plan", "Built-in Sample › architectural", false),
                ("Mechanical Blocks", "Built-in Sample › mechanical", false),
            ] {
                let r = RibbonApplicationMenuRecentItem::new();
                r.set_title(Some(title.into()));
                r.set_path(Some(path.into()));
                r.set_is_pinned(pinned);
                menu_rec.recent_items().add(Some(r));
            }
        });
    }

    // Footer buttons (close app_flyout cleanly before opening modals / resetting layout)
    let s_opt = Rc::clone(&state);
    let r_opt = ribbon.clone();
    let opt_btn = button()
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
        .on_click(move |_| {
            r_opt.suspend_popups();
            s_opt.modal.set(StudioModal::DraftingSettings);
        })
        .child(text_block().text("Drafting Settings").font_size(11.5))
        .into_element()
        .mount();
    let r_cust = ribbon.clone();
    let cust_btn = button()
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
        .on_click(move |_| {
            r_cust.suspend_popups();
            let _ = r_cust.show_customize_dialog(RibbonCustomizePage::Ribbon);
        })
        .child(text_block().text("Customize Ribbon").font_size(11.5))
        .into_element()
        .mount();
    let s_rst = Rc::clone(&state);
    let r_rst = ribbon.clone();
    let rst_btn = button()
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
        .on_click(move |_| {
            r_rst.suspend_popups();
            if let Ok(mut ctrl) = s_rst.controller.try_borrow_mut() {
                ctrl.reset_ui();
            }
            s_rst.sync_dock_layout();
            s_rst.refresh();
        })
        .child(text_block().text("Reset UI").font_size(11.5))
        .into_element()
        .mount();
    menu.footer_items().add(Some(opt_btn));
    menu.footer_items().add(Some(cust_btn));
    menu.footer_items().add(Some(rst_btn));

    // Handle item invocation
    let s_inv = Rc::clone(&state);
    let _ = menu.item_invoked(move |_, args| {
        let id = args.item().id().unwrap_or_default();
        match id.as_str() {
            "app.new" | "app.new.blank" => {
                s_inv.controller.borrow_mut().new_blank_document();
                s_inv.refresh();
            }
            "app.sample.pid" => {
                s_inv.controller.borrow_mut().open_sample_tab("pid");
                s_inv.refresh();
            }
            "app.sample.electrical" => {
                s_inv.controller.borrow_mut().open_sample_tab("electrical");
                s_inv.refresh();
            }
            "app.sample.piping" => {
                s_inv.controller.borrow_mut().open_sample_tab("piping");
                s_inv.refresh();
            }
            "app.sample.architectural" => {
                s_inv.controller.borrow_mut().open_sample_tab("architectural");
                s_inv.refresh();
            }
            "app.sample.mechanical" => {
                s_inv.controller.borrow_mut().open_sample_tab("mechanical");
                s_inv.refresh();
            }
            "app.sample.typography" => {
                s_inv.controller.borrow_mut().open_sample_tab("typography");
                s_inv.refresh();
            }
            "app.open" | "app.open.file" => {
                s_inv.open_file_native();
            }
            "app.open.font" => {
                s_inv.open_shx_font_native();
            }
            "app.save" => {
                s_inv.save_active_direct();
            }
            "app.saveAs" => {
                s_inv.save_file_as_native(None);
            }
            "app.saveAll" => {
                s_inv.controller.borrow_mut().dispatch_catalog_target("SAVEALL", "");
                s_inv.refresh();
            }
            "app.export" | "app.export.svg" => {
                s_inv.save_file_as_native(Some("svg"));
            }
            "app.export.png" => {
                s_inv.save_file_as_native(Some("png"));
            }
            "app.export.r12" => {
                s_inv.save_file_as_native(Some("dxf-r12"));
            }
            "app.export.dwg" => {
                s_inv.save_file_as_native(Some("dwg"));
            }
            "app.export.json" => {
                s_inv.save_file_as_native(Some("json"));
            }
            "app.export.csv" => {
                s_inv.save_file_as_native(Some("csv"));
            }
            "app.export.options" => {
                s_inv.modal.set(StudioModal::SaveFile);
            }
            "app.print" => {
                s_inv.modal.set(StudioModal::PageSetup);
            }
            "app.util.units" => {
                s_inv.modal.set(StudioModal::DrawingUnits);
            }
            "app.util.dimstyle" => {
                s_inv.modal.set(StudioModal::DimensionStyleManager);
            }
            "app.util.audit" => {
                s_inv.controller.borrow_mut().dispatch_catalog_target("AUDIT", "");
                s_inv.sync_dock_active_palette();
                s_inv.refresh();
            }
            "app.util.purge" => {
                s_inv.controller.borrow_mut().dispatch_catalog_target("PURGE", "");
                s_inv.refresh();
            }
            "app.util.previews" => {
                s_inv.controller.borrow_mut().open_palette(PaletteId::EditPreviews);
                s_inv.sync_dock_active_palette();
                s_inv.refresh();
            }
            "app.util.workflows" => {
                s_inv.controller.borrow_mut().open_palette(PaletteId::Workflows);
                s_inv.sync_dock_active_palette();
                s_inv.refresh();
            }
            "app.util.diag" => {
                s_inv.controller.borrow_mut().dispatch_catalog_target("DIAGNOSTICS", "");
                s_inv.sync_dock_active_palette();
                s_inv.refresh();
            }
            "app.close" | "app.close.current" => {
                let idx = s_inv.controller.borrow().active_doc_index;
                s_inv.controller.borrow_mut().close_document(idx);
                s_inv.refresh();
            }
            "app.close.others" => {
                s_inv.controller.borrow_mut().close_other_documents();
                s_inv.refresh();
            }
            _ => {}
        }
    });

    // Handle recent document or built-in sample click
    let s_rec = Rc::clone(&state);
    let _ = menu.recent_item_invoked(move |_, item| {
        let p = item.path().unwrap_or_default();
        if let Some(sample) = p.strip_prefix("Built-in Sample › ") {
            s_rec.controller.borrow_mut().open_sample_tab(sample.trim());
        } else if !p.is_empty() {
            let res = s_rec
                .controller
                .borrow_mut()
                .open_file_path(std::path::Path::new(&p));
            if let Err(e) = res {
                s_rec.controller.borrow_mut().log_error(e);
            } else {
                s_rec.record_recent_file(&p);
            }
        }
        s_rec.refresh();
    });

    menu
}

fn app_menu_item(
    id: &str,
    label: &str,
    icon_spec: &str,
    desc: Option<&str>,
    sep: bool,
) -> Ref<RibbonApplicationMenuItem> {
    let item = RibbonApplicationMenuItem::new();
    item.set_id(Some(id.into()));
    item.set_label(Some(label.into()));
    item.set_icon(cad_icons::icon_boxed(icon_spec));
    if let Some(d) = desc {
        item.set_description(Some(d.into()));
    }
    item.set_has_separator_before(sep);
    item
}

fn build_home_tab(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    layer_combo: &Ref<RibbonComboBox>,
    flyouts: &mut Vec<Ref<MenuFlyout>>,
    tool_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
    split_toggles: &mut Vec<(Vec<ActiveTool>, Ref<RibbonSplitButton>)>,
) -> (Ref<RibbonColorPicker>, Ref<RibbonComboBox>, Ref<RibbonComboBox>) {
    let tab = make_tab("home", "Home", "H");

    // 1. Draw Group + Split buttons + Slide-out drawer
    let draw = make_group("home.draw", "Draw", 10, cad_icons::LINE);
    attach_dialog_launcher(
        &draw,
        "Drafting Settings",
        "Configure Grid, Snap, Polar Tracking, and 9-mode OSNAP.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::DraftingSettings)
        },
    );
    draw.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.line",
        "Line",
        "LI",
        "Creates straight line segments (LINE).",
        cad_icons::LINE,
        RibbonItemSize::Large,
        ActiveTool::Line,
        tool_toggles,
    )));
    draw.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.pline",
        "Polyline",
        "PL",
        "Creates a 2D polyline composed of connected segments (PLINE).",
        cad_icons::POLYLINE,
        RibbonItemSize::Large,
        ActiveTool::Polyline,
        tool_toggles,
    )));
    draw.items().add(Some(split_btn(
        Rc::clone(&state),
        "draw.circle",
        "Circle",
        "CI",
        "Creates a circle using center and radius (CIRCLE).",
        cad_icons::CIRCLE,
        RibbonItemSize::Large,
        ActiveTool::Circle,
        &[ActiveTool::Circle],
        &[
            ("Center, Radius (CIRCLE)", cad_icons::CIRCLE, "CIRCLE"),
            ("Polygon (POLYGON)", cad_icons::POLYGON, "POLYGON"),
        ],
        flyouts,
        split_toggles,
    )));
    draw.items().add(Some(split_btn(
        Rc::clone(&state),
        "draw.arc",
        "Arc",
        "AC",
        "Creates a 3-point arc (ARC).",
        cad_icons::ARC,
        RibbonItemSize::Large,
        ActiveTool::Arc,
        &[ActiveTool::Arc],
        &[
            ("3-Point Arc (ARC)", cad_icons::ARC, "ARC"),
            ("Ellipse (ELLIPSE)", cad_icons::ELLIPSE, "ELLIPSE"),
            ("Spline Fit (SPLINE)", cad_icons::SPLINE, "SPLINE"),
        ],
        flyouts,
        split_toggles,
    )));
    draw.items().add(Some(split_btn(
        Rc::clone(&state),
        "draw.rect",
        "Rectangle",
        "RC",
        "Creates a closed rectangular polyline (RECTANG).",
        cad_icons::RECTANGLE,
        RibbonItemSize::Medium,
        ActiveTool::Rectangle,
        &[ActiveTool::Rectangle, ActiveTool::Polygon],
        &[
            ("Rectangle (RECTANG)", cad_icons::RECTANGLE, "RECTANG"),
            ("Polygon (POLYGON)", cad_icons::POLYGON, "POLYGON"),
        ],
        flyouts,
        split_toggles,
    )));
    draw.items().add(Some(split_btn(
        Rc::clone(&state),
        "draw.hatch",
        "Hatch",
        "HA",
        "Fills an enclosed region with a hatch pattern (HATCH).",
        cad_icons::HATCH,
        RibbonItemSize::Medium,
        ActiveTool::Hatch,
        &[ActiveTool::Hatch, ActiveTool::HatchPoly],
        &[
            ("Hatch Region (HATCH)", cad_icons::HATCH, "HATCH"),
            ("Polygon Hatch (HATCHPOLY)", cad_icons::HATCH_POLY, "HATCHPOLY"),
            ("Edit Selected Hatch (HATCHEDIT)", cad_icons::HATCH, "HATCHEDIT"),
        ],
        flyouts,
        split_toggles,
    )));
    draw.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.ellipse",
        "Ellipse",
        "EL",
        "Creates an ellipse from center and axis endpoints (ELLIPSE).",
        cad_icons::ELLIPSE,
        RibbonItemSize::Medium,
        ActiveTool::Ellipse,
        tool_toggles,
    )));
    // Draw Slide-out Drawer
    let draw_slide = RibbonStackPanel::new();
    draw_slide.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.spline",
        "Spline Fit",
        "SP",
        "Draws a smooth curve through fit points (SPLINE).",
        cad_icons::SPLINE,
        RibbonItemSize::Medium,
        ActiveTool::Spline,
        tool_toggles,
    )));
    draw_slide.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.point",
        "Point",
        "PO",
        "Places point markers (POINT).",
        cad_icons::POINT,
        RibbonItemSize::Medium,
        ActiveTool::Point,
        tool_toggles,
    )));
    draw_slide.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "draw.select",
        "Select",
        "SE",
        "Return to selection pointer (ESC).",
        cad_icons::SELECT,
        RibbonItemSize::Medium,
        ActiveTool::Select,
        tool_toggles,
    )));
    draw.slide_out_items().add(Some(draw_slide.upcast()));
    tab.groups().add(Some(draw));

    // 2. Modify Group + Split buttons + Slide-out drawer
    let modify = make_group("home.modify", "Modify", 20, cad_icons::MOVE);
    attach_dialog_launcher(
        &modify,
        "Drafting & Fillet Settings",
        "Configure Fillet radius, Chamfer, Polygon sides, and drafting defaults.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::DraftingSettings)
        },
    );
    for (id, label, kt, tip, icon, tool) in [
        ("mod.move", "Move", "MV", "Move selected entities (MOVE).", cad_icons::MOVE, ActiveTool::Move),
        ("mod.copy", "Copy", "CO", "Copy selected entities (COPY).", cad_icons::COPY, ActiveTool::Copy),
        ("mod.stretch", "Stretch", "ST", "Stretch vertices inside crossing window (STRETCH).", cad_icons::STRETCH, ActiveTool::Stretch),
        ("mod.rotate", "Rotate", "RO", "Rotate selected entities around a base point (ROTATE).", cad_icons::ROTATE, ActiveTool::Rotate),
        ("mod.mirror", "Mirror", "MI", "Mirror selected entities across an axis (MIRROR).", cad_icons::MIRROR, ActiveTool::Mirror),
        ("mod.scale", "Scale", "SC", "Scale selected entities from a base point (SCALE).", cad_icons::SCALE, ActiveTool::Scale),
    ] {
        modify.items().add(Some(tool_toggle(
            Rc::clone(&state),
            id,
            label,
            kt,
            tip,
            icon,
            RibbonItemSize::Medium,
            tool,
            tool_toggles,
        )));
    }
    modify.items().add(Some(split_btn(
        Rc::clone(&state),
        "mod.trim",
        "Trim",
        "TR",
        "Trims objects to meet nearest intersecting boundaries (TRIM).",
        cad_icons::TRIM,
        RibbonItemSize::Medium,
        ActiveTool::Trim,
        &[ActiveTool::Trim, ActiveTool::Extend],
        &[
            ("Trim (TRIM)", cad_icons::TRIM, "TRIM"),
            ("Extend (EXTEND)", cad_icons::EXTEND, "EXTEND"),
        ],
        flyouts,
        split_toggles,
    )));
    modify.items().add(Some(split_btn(
        Rc::clone(&state),
        "mod.fillet",
        "Fillet",
        "F",
        "Rounds corners between two lines (FILLET).",
        cad_icons::FILLET,
        RibbonItemSize::Medium,
        ActiveTool::Fillet,
        &[ActiveTool::Fillet, ActiveTool::Chamfer],
        &[
            ("Fillet (FILLET)", cad_icons::FILLET, "FILLET"),
            ("Chamfer (CHAMFER)", cad_icons::CHAMFER, "CHAMFER"),
        ],
        flyouts,
        split_toggles,
    )));
    modify.items().add(Some(split_btn(
        Rc::clone(&state),
        "mod.array",
        "Array",
        "AR",
        "Creates rectangular or polar arrays of selected entities (ARRAY).",
        cad_icons::ARRAY,
        RibbonItemSize::Medium,
        ActiveTool::ArrayRect,
        &[ActiveTool::ArrayRect, ActiveTool::ArrayPolar],
        &[
            ("Rectangular Array (ARRAY)", cad_icons::ARRAY, "ARRAY"),
            ("Polar Array (ARRAYPOLAR)", cad_icons::ARRAY, "ARRAYPOLAR"),
        ],
        flyouts,
        split_toggles,
    )));
    modify.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "mod.erase",
        "Erase",
        Some("Del"),
        "Erase selected objects (ERASE).",
        cad_icons::ERASE,
        RibbonItemSize::Medium,
        "E",
        "ERASE",
    )));
    modify.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "mod.explode",
        "Explode",
        None,
        "Explode compound polylines into segments (EXPLODE).",
        cad_icons::EXPLODE,
        RibbonItemSize::Medium,
        "X",
        "EXPLODE",
    )));
    modify.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "mod.offset",
        "Offset",
        "O",
        "Create parallel lines or concentric circles (OFFSET).",
        cad_icons::OFFSET,
        RibbonItemSize::Medium,
        ActiveTool::Offset,
        tool_toggles,
    )));
    // Modify Slide-out Drawer
    let mod_slide = RibbonStackPanel::new();
    mod_slide.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "mod.break",
        "Break",
        "BR",
        "Break a line between two picked points (BREAK).",
        cad_icons::BREAK_CMD,
        RibbonItemSize::Medium,
        ActiveTool::Break,
        tool_toggles,
    )));
    mod_slide.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "mod.breakpt",
        "Break at Point",
        "BP",
        "Split a line into two at one point (BREAKATPOINT).",
        cad_icons::BREAK_AT_POINT,
        RibbonItemSize::Medium,
        ActiveTool::BreakAtPoint,
        tool_toggles,
    )));
    mod_slide.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "mod.join",
        "Join",
        None,
        "Join connected lines into a polyline (JOIN).",
        cad_icons::JOIN_CMD,
        RibbonItemSize::Medium,
        "J",
        "JOIN",
    )));
    mod_slide.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "mod.qselect",
        "Quick Select",
        None,
        "Select all entities of the same type (QSELECT).",
        cad_icons::SELECT,
        RibbonItemSize::Medium,
        "QS",
        "QSELECT",
    )));
    modify.slide_out_items().add(Some(mod_slide.upcast()));
    tab.groups().add(Some(modify));

    // 3. Annotation Group
    let annot = make_group("home.annotation", "Annotation", 30, cad_icons::MTEXT);
    attach_dialog_launcher(
        &annot,
        "Text Style Manager",
        "Configure default text height, font style, and annotation scale.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::TextStyleManager)
        },
    );
    annot.items().add(Some(split_btn(
        Rc::clone(&state),
        "annot.text",
        "Text",
        "TX",
        "Create multiline or single-line text (MTEXT / TEXT).",
        cad_icons::MTEXT,
        RibbonItemSize::Large,
        ActiveTool::MText,
        &[ActiveTool::MText, ActiveTool::Text],
        &[
            ("Multiline Text (MTEXT)", cad_icons::MTEXT, "MTEXT"),
            ("Single-Line Text (TEXT)", cad_icons::TEXT, "TEXT"),
        ],
        flyouts,
        split_toggles,
    )));
    annot.items().add(Some(split_btn(
        Rc::clone(&state),
        "annot.dim",
        "Dimension",
        "D",
        "Create linear, aligned, angular, radial, or diametric dimensions.",
        cad_icons::DIMENSION,
        RibbonItemSize::Large,
        ActiveTool::DimLinear,
        &[
            ActiveTool::DimLinear,
            ActiveTool::DimAligned,
            ActiveTool::DimAngular,
            ActiveTool::DimRadial,
            ActiveTool::DimDiametric,
        ],
        &[
            ("Linear (DIMLINEAR)", cad_icons::DIMENSION, "DIMLINEAR"),
            ("Aligned (DIMALIGNED)", cad_icons::DIM_ALIGNED, "DIMALIGNED"),
            ("Angular (DIMANGULAR)", cad_icons::DIM_ANGULAR, "DIMANGULAR"),
            ("Radius (DIMRADIUS)", cad_icons::DIM_RADIUS, "DIMRADIUS"),
            ("Diameter (DIMDIAMETER)", cad_icons::DIM_DIAMETER, "DIMDIAMETER"),
        ],
        flyouts,
        split_toggles,
    )));
    tab.groups().add(Some(annot));

    // 4. Layers Group (with live Current Layer RibbonComboBox!)
    let layers = make_group("home.layers", "Layers", 40, cad_icons::LAYERS);
    attach_dialog_launcher(
        &layers,
        "Layer Properties & Filters",
        "Open Layer Filters, isolation controls, and Layer States Manager.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::LayerFilters)
        },
    );
    layers.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "lay.manager",
        "Layer Properties",
        None,
        "Open the Layer Manager palette (LAYER).",
        cad_icons::LAYERS,
        RibbonItemSize::Large,
        "LA",
        "LAYER",
    )));
    layers.items().add(Some(layer_combo.clone().upcast()));
    layers.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "lay.isolate",
        "Isolate",
        None,
        "Isolate layers of selected objects (LAYISO).",
        cad_icons::ISOLATE,
        RibbonItemSize::Medium,
        "IS",
        "LAYISO",
    )));
    layers.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "lay.unisolate",
        "Unisolate",
        None,
        "Restore previously isolated layers (LAYUNISO).",
        cad_icons::UNISOLATE,
        RibbonItemSize::Medium,
        "LU",
        "LAYUNISO",
    )));
    let lay_slide = RibbonStackPanel::new();
    lay_slide.items().add(Some(action_btn(
        "lay.filters",
        "Layer Filters...",
        None,
        "Filter and search drawing layers (LAYERFILTER).",
        cad_icons::LAYER_FILTERS,
        RibbonItemSize::Medium,
        "LF",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::LayerFilters)
        },
    )));
    lay_slide.items().add(Some(action_btn(
        "lay.las",
        "Layer States & LAS...",
        None,
        "Capture, restore, import, or export .las layer states.",
        cad_icons::LAYER_STATES,
        RibbonItemSize::Medium,
        "LS",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::LayerStateTransfer)
        },
    )));
    layers.slide_out_items().add(Some(lay_slide.upcast()));
    tab.groups().add(Some(layers));

    // 4b. Properties Group (ColorPicker + Lineweight + Linetype + Dialog Launcher)
    let props_grp = make_group("home.properties", "Properties", 45, cad_icons::PROPERTIES);
    attach_dialog_launcher(
        &props_grp,
        "Properties & Linetype Manager",
        "Open the Properties Palette or manage global LTSCALE and linetypes.",
        {
            let s = Rc::clone(&state);
            move || {
                s.controller.borrow_mut().open_palette(PaletteId::Properties);
                s.sync_dock_active_palette();
                s.refresh();
            }
        },
    );

    // Built-in FerroRibbon ColorPicker for Entity / Drawing Color
    let color_picker = RibbonColorPicker::new();
    color_picker.set_id(Some("prop.color".into()));
    color_picker.set_label(Some("ByLayer".into()));
    color_picker.set_automatic_color(Color::from_rgb(0xE4, 0xE8, 0xEF));
    color_picker.set_selected_color(Some(Color::from_rgb(0xE4, 0xE8, 0xEF)));
    color_picker.set_show_automatic(true);
    color_picker.set_show_more_colors(true);
    color_picker.set_size(RibbonItemSize::Medium);
    color_picker.set_key_tip(Some("CL".into()));
    {
        let pal = color_picker.palette();
        for (rgb, cname) in [
            ((0xFF, 0x33, 0x33), "ACI 1 — Red"),
            ((0xFF, 0xE0, 0x33), "ACI 2 — Yellow"),
            ((0x33, 0xD9, 0x57), "ACI 3 — Green"),
            ((0x33, 0xE6, 0xF0), "ACI 4 — Cyan"),
            ((0x3B, 0x82, 0xF6), "ACI 5 — Blue"),
            ((0xE0, 0x4D, 0xE8), "ACI 6 — Magenta"),
            ((0xE6, 0xEB, 0xF2), "ACI 7 — White"),
            ((0x8E, 0x99, 0xAA), "ACI 8 — Dark Gray"),
        ] {
            pal.set_color_name(Color::from_rgb(rgb.0, rgb.1, rgb.2), Some(cname.into()));
        }
        let s_col = Rc::clone(&state);
        let cp_ref = color_picker.clone();
        color_picker.set_command(Some(StudioCommand::with_param(move |param| {
            if let Some(c) = param.and_then(|p| p.downcast_ref::<Color>().copied()) {
                let auto_c = cp_ref.automatic_color();
                if let Ok(mut ctrl) = s_col.controller.try_borrow_mut() {
                    if !ctrl.active_doc().studio.selection.is_empty() && c == auto_c {
                        ctrl.apply_selected_property_filtered("Color", "ByLayer", None);
                    } else {
                        let applied = ctrl.apply_selected_color_rgb(c.r, c.g, c.b);
                        if applied == 0 {
                            let layer = ctrl.active_doc().current_layer.clone();
                            ctrl.set_layer_color_rgb(&layer, c.r, c.g, c.b);
                        }
                    }
                }
                s_col.refresh();
            }
        })));
    }
    ToolTip::set_tip(
        &color_picker,
        Some(make_screen_tip(
            "Object Color",
            "Set TrueColor on selected entities (Automatic resets to ByLayer; edits current layer when nothing is selected).",
            None,
        )),
    );

    // Lineweight ComboBox (edits selected entities first, falls back to current layer for valid non-ByLayer weights)
    let lwt_combo = RibbonComboBox::new();
    lwt_combo.set_id(Some("prop.lineweight".into()));
    lwt_combo.set_label(Some("Lineweight".into()));
    configure_readonly_ribbon_combo(&lwt_combo);
    lwt_combo.set_input_width(92.0);
    lwt_combo.set_text(Some("ByLayer".into()));
    for &(lw, _) in netdxf_shadow_studio_ui::StudioController::all_lineweight_options() {
        lwt_combo.items().add_native(Some(Rc::new(lw.to_string())));
    }
    {
        let s_lw = Rc::clone(&state);
        let lw_c = lwt_combo.clone();
        lwt_combo.set_command(Some(StudioCommand::new(move || {
            let txt = lw_c.text().unwrap_or_default();
            let raw = netdxf_shadow_studio_ui::StudioController::all_lineweight_options()
                .iter()
                .find(|(lbl, _)| *lbl == txt.as_str())
                .map(|(_, v)| *v)
                .unwrap_or(-3);
            if let Ok(mut ctrl) = s_lw.controller.try_borrow_mut()
                && ctrl.apply_selected_lineweight(raw) == 0
                && raw != -1
                && raw != -2
            {
                let layer = ctrl.active_doc().current_layer.clone();
                ctrl.set_layer_lineweight(&layer, raw);
            }
            s_lw.refresh();
        })));
    }

    // Linetype ComboBox (edits selected entities first, falls back to current layer)
    let lt_combo = RibbonComboBox::new();
    lt_combo.set_id(Some("prop.linetype.combo".into()));
    lt_combo.set_label(Some("Linetype".into()));
    configure_readonly_ribbon_combo(&lt_combo);
    lt_combo.set_input_width(92.0);
    lt_combo.set_text(Some("ByLayer".into()));
    for lt in state.controller.borrow().all_linetype_names() {
        lt_combo.items().add_native(Some(Rc::new(lt)));
    }
    {
        let s_lt = Rc::clone(&state);
        let lt_c = lt_combo.clone();
        lt_combo.set_command(Some(StudioCommand::new(move || {
            let txt = lt_c.text().unwrap_or_default();
            if !txt.is_empty() {
                if let Ok(mut ctrl) = s_lt.controller.try_borrow_mut()
                    && ctrl.apply_selected_linetype(&txt) == 0
                    && !txt.eq_ignore_ascii_case("ByLayer")
                    && !txt.eq_ignore_ascii_case("ByBlock")
                {
                    let layer = ctrl.active_doc().current_layer.clone();
                    ctrl.set_layer_linetype(&layer, &txt);
                }
                s_lt.refresh();
            }
        })));
    }

    // Match Properties (Large) + Color/Lineweight/Linetype 3-high column (gives Properties caption room & frees Layers width)
    props_grp.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "prop.match",
        "Match Prop",
        None,
        "Copy Layer, Color, Linetype, Lineweight, and Transparency from first selected object to others (MATCHPROP).",
        cad_icons::MATCH_PROP,
        RibbonItemSize::Large,
        "MA",
        "MATCHPROP",
    )));
    props_grp.items().add(Some(color_picker.clone().upcast()));
    props_grp.items().add(Some(lwt_combo.clone().upcast()));
    props_grp.items().add(Some(lt_combo.clone().upcast()));

    props_grp.slide_out_items().add(Some(action_btn(
        "prop.linetypes",
        "Linetype Manager…",
        None,
        "Manage global LTSCALE and drawing linetypes (LINETYPE).",
        cad_icons::POLYLINE,
        RibbonItemSize::Medium,
        "LT",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::LinetypeManager)
        },
    )));
    props_grp.slide_out_items().add(Some(action_btn(
        "prop.textstyles",
        "Text Style Manager…",
        None,
        "Configure default text style height and drafting string (STYLE).",
        cad_icons::TEXT,
        RibbonItemSize::Medium,
        "TS",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::TextStyleManager)
        },
    )));
    props_grp.slide_out_items().add(Some(action_btn(
        "prop.annoscale",
        "Annotation Scale…",
        None,
        "Set active annotation scale (CANNOSCALE).",
        cad_icons::DIMENSION,
        RibbonItemSize::Medium,
        "AS",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::AnnotationScale)
        },
    )));
    tab.groups().add(Some(props_grp));

    // 5. Block Group
    let blk = make_group("home.block", "Block", 50, cad_icons::BLOCK);
    attach_dialog_launcher(
        &blk,
        "Block & Attribute Manager",
        "Rename blocks, edit attribute definitions (BATTMAN/EATTEDIT), and sync references.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::BlockManagerDialog)
        },
    );
    blk.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "blk.insert",
        "Insert",
        None,
        "Insert a block reference (INSERT).",
        cad_icons::INSERT,
        RibbonItemSize::Large,
        "IN",
        "INSERT",
    )));
    blk.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "blk.create",
        "Create",
        None,
        "Create a block definition from selection (BLOCK).",
        cad_icons::BLOCK,
        RibbonItemSize::Medium,
        "BK",
        "BLOCK",
    )));
    blk.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "blk.bedit",
        "Block Editor",
        None,
        "Edit a block definition in place (BEDIT).",
        cad_icons::BLOCK_EDIT,
        RibbonItemSize::Medium,
        "BE",
        "BEDIT",
    )));
    blk.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "blk.attsync",
        "Sync Attrs",
        None,
        "Synchronize block insert attributes (ATTSYNC).",
        cad_icons::PROPERTIES,
        RibbonItemSize::Medium,
        "AT",
        "ATTSYNC",
    )));
    let blk_slide = RibbonStackPanel::new();
    blk_slide.items().add(Some(action_btn(
        "blk.dialog",
        "Block & Attribute Manager...",
        None,
        "Rename blocks, inspect attributes, and export block libraries.",
        cad_icons::BLOCK,
        RibbonItemSize::Medium,
        "BM",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::BlockManagerDialog)
        },
    )));
    blk.slide_out_items().add(Some(blk_slide.upcast()));
    tab.groups().add(Some(blk));

    // 6. Utilities Group
    let util = make_group("home.util", "Utilities", 60, cad_icons::MEASURE);
    util.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "util.dist",
        "Measure",
        "DI",
        "Measure distance and angle between two points (DIST).",
        cad_icons::MEASURE,
        RibbonItemSize::Large,
        ActiveTool::MeasureDistance,
        tool_toggles,
    )));
    util.items().add(Some(tool_toggle(
        Rc::clone(&state),
        "util.area",
        "Area",
        "AA",
        "Measure enclosed polygon area and perimeter (AREA).",
        cad_icons::AREA,
        RibbonItemSize::Medium,
        ActiveTool::MeasureArea,
        tool_toggles,
    )));
    util.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "util.props",
        "Properties",
        Some("Ctrl+1"),
        "Open the Properties Inspector palette.",
        cad_icons::PROPERTIES,
        RibbonItemSize::Medium,
        "PR",
        "PROPERTIES",
    )));
    util.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "util.fit",
        "Zoom Extents",
        None,
        "Fit entire drawing in viewport (ZOOMEXTENTS).",
        cad_icons::ZOOM_EXTENTS,
        RibbonItemSize::Medium,
        "ZE",
        "ZOOMEXTENTS",
    )));
    tab.groups().add(Some(util));

    // 7. Clipboard Group
    let clip = make_group("home.clip", "Clipboard", 70, cad_icons::COPY);
    clip.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "clip.paste",
        "Paste",
        Some("Ctrl+V"),
        "Paste entities from the CAD clipboard (PASTECLIP).",
        cad_icons::INSERT,
        RibbonItemSize::Large,
        "PA",
        "PASTECLIP",
    )));
    clip.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "clip.cut",
        "Cut",
        Some("Ctrl+X"),
        "Cut selected entities to the CAD clipboard (CUTCLIP).",
        cad_icons::ERASE,
        RibbonItemSize::Medium,
        "CU",
        "CUTCLIP",
    )));
    clip.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "clip.copy",
        "Copy",
        Some("Ctrl+C"),
        "Copy selected entities to the CAD clipboard (COPYCLIP).",
        cad_icons::COPY,
        RibbonItemSize::Medium,
        "CP",
        "COPYCLIP",
    )));
    clip.items().add(Some(dispatch_btn(
        Rc::clone(&state),
        "clip.copybase",
        "Copy Base",
        Some("Ctrl+Shift+C"),
        "Copy selected entities with an explicit base point (COPYBASE).",
        cad_icons::COPY,
        RibbonItemSize::Medium,
        "CB",
        "COPYBASE",
    )));
    tab.groups().add(Some(clip));

    ribbon.tabs().add(Some(tab));
    (color_picker, lwt_combo, lt_combo)
}

fn build_insert_tab(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    _tool_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
) {
    let tab = make_tab("insert", "Insert", "N");
    let g_blk = make_group("ins.blk", "Blocks & Attributes", 10, cad_icons::BLOCK);
    attach_dialog_launcher(
        &g_blk,
        "Block & Attribute Manager",
        "Rename block definitions, edit insert attributes (BATTMAN/EATTEDIT), and sync references.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::BlockManagerDialog)
        },
    );
    g_blk.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.insert", "Insert Block", None, "Insert a block instance.", cad_icons::INSERT, RibbonItemSize::Large, "I", "INSERT")));
    g_blk.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.create", "Create Block", None, "Create block from selection.", cad_icons::BLOCK, RibbonItemSize::Medium, "B", "BLOCK")));
    g_blk.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.bedit", "Block Editor", None, "Open Block Editor.", cad_icons::BLOCK_EDIT, RibbonItemSize::Medium, "BE", "BEDIT")));
    g_blk.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.palette", "Blocks Palette", None, "Open Blocks palette.", cad_icons::BLOCK, RibbonItemSize::Medium, "BP", "BLOCKS")));
    g_blk.items().add(Some(action_btn("ins.battman", "Attributes", None, "Open Block & Attribute Manager.", cad_icons::PROPERTIES, RibbonItemSize::Medium, "BA", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::BlockManagerDialog)
    })));
    tab.groups().add(Some(g_blk));

    let g_sym = make_group("ins.sym", "Discipline Symbols", 20, cad_icons::SYMBOLS);
    g_sym.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.sym.browser", "Symbol Browser", None, "Open P&ID / Electrical / Piping symbols.", cad_icons::SYMBOLS, RibbonItemSize::Large, "SY", "SYMBOLS")));
    for (id, label, sym_id, icon) in [
        ("ins.sym.valve", "P&ID Gate Valve", "pid.valve.gate", cad_icons::SYM_VALVE),
        ("ins.sym.pump", "P&ID Pump", "pid.pump.centrifugal", cad_icons::SYM_PUMP),
        ("ins.sym.motor", "Electrical Motor", "elec.motor", cad_icons::SYM_MOTOR),
        ("ins.sym.flange", "Piping Flange", "piping.flange", cad_icons::SYM_FLANGE),
    ] {
        let s = Rc::clone(&state);
        let sid = sym_id.to_string();
        g_sym.items().add(Some(action_btn(id, label, None, "Place discipline symbol with ghost preview.", icon, RibbonItemSize::Medium, "", move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.pending_symbol_id = Some(sid.clone());
            ctrl.set_tool(ActiveTool::InsertSymbol);
            drop(ctrl);
            s.refresh();
        })));
    }
    tab.groups().add(Some(g_sym));

    let g_ref = make_group("ins.ref", "Import & Fonts", 30, cad_icons::OPEN_DOC);
    g_ref.items().add(Some(action_btn("ins.open", "Open DXF/DWG", Some("Ctrl+O"), "Open a DXF or DWG drawing via native OS picker.", cad_icons::OPEN_DOC, RibbonItemSize::Large, "O", {
        let s = Rc::clone(&state);
        move || s.open_file_native()
    })));
    g_ref.items().add(Some(action_btn("ins.font", "Load SHX Font…", None, "Load an external .shx CAD vector font via native OS picker.", cad_icons::TEXT, RibbonItemSize::Medium, "SF", {
        let s = Rc::clone(&state);
        move || s.open_shx_font_native()
    })));
    g_ref.items().add(Some(action_btn("ins.samples", "Built-in Samples", None, "Open built-in CAD samples.", cad_icons::NEW_DOC, RibbonItemSize::Medium, "SA", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::SamplePicker)
    })));
    g_ref.items().add(Some(dispatch_btn(Rc::clone(&state), "ins.refgraph", "Reference Graph", None, "Inspect object dependencies.", cad_icons::GRAPH, RibbonItemSize::Medium, "RF", "REFERENCES")));
    tab.groups().add(Some(g_ref));

    ribbon.tabs().add(Some(tab));
}

fn build_annotate_tab(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    _flyouts: &mut Vec<Ref<MenuFlyout>>,
    tool_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
) {
    let tab = make_tab("annotate", "Annotate", "A");
    let g_txt = make_group("ann.txt", "Text", 10, cad_icons::MTEXT);
    attach_dialog_launcher(
        &g_txt,
        "Text Style Manager",
        "Configure default text height, drafting string, and SHX vector fonts (STYLE).",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::TextStyleManager)
        },
    );
    g_txt.items().add(Some(tool_toggle(Rc::clone(&state), "ann.mtext", "Multiline Text", "MT", "Place formatted MText.", cad_icons::MTEXT, RibbonItemSize::Large, ActiveTool::MText, tool_toggles)));
    g_txt.items().add(Some(tool_toggle(Rc::clone(&state), "ann.text", "Single-Line", "T", "Place single-line Text.", cad_icons::TEXT, RibbonItemSize::Medium, ActiveTool::Text, tool_toggles)));
    g_txt.items().add(Some(action_btn("ann.h_up", "Height +1", None, "Increase text height.", cad_icons::TEXT_UP, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            s.controller.borrow_mut().aids.text_height += 1.0;
            s.refresh();
        }
    })));
    g_txt.items().add(Some(action_btn("ann.h_dn", "Height -1", None, "Decrease text height.", cad_icons::TEXT_DOWN, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.aids.text_height = (ctrl.aids.text_height - 1.0).max(0.5);
            drop(ctrl);
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_txt));

    let g_dim = make_group("ann.dim", "Dimensions", 20, cad_icons::DIMENSION);
    attach_dialog_launcher(
        &g_dim,
        "Dimension Style Manager",
        "Configure dimension text height, arrow size, and drafting standards (DIMSTYLE).",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::DimensionStyleManager)
        },
    );
    for (id, label, kt, icon, tool) in [
        ("ann.dli", "Linear", "DL", cad_icons::DIMENSION, ActiveTool::DimLinear),
        ("ann.dal", "Aligned", "DA", cad_icons::DIM_ALIGNED, ActiveTool::DimAligned),
        ("ann.dan", "Angular", "DG", cad_icons::DIM_ANGULAR, ActiveTool::DimAngular),
        ("ann.dra", "Radius", "DR", cad_icons::DIM_RADIUS, ActiveTool::DimRadial),
        ("ann.ddi", "Diameter", "DD", cad_icons::DIM_DIAMETER, ActiveTool::DimDiametric),
    ] {
        g_dim.items().add(Some(tool_toggle(Rc::clone(&state), id, label, kt, "Create CAD dimension.", icon, RibbonItemSize::Medium, tool, tool_toggles)));
    }
    tab.groups().add(Some(g_dim));

    let g_hatch = make_group("ann.hatch", "Hatch & Scale", 30, cad_icons::HATCH);
    g_hatch.items().add(Some(tool_toggle(Rc::clone(&state), "ann.hatch.btn", "Hatch", "H", "Create hatch pattern.", cad_icons::HATCH, RibbonItemSize::Large, ActiveTool::Hatch, tool_toggles)));
    g_hatch.items().add(Some(tool_toggle(Rc::clone(&state), "ann.hatchpoly", "Polygon Hatch", "HP", "Pick polygon boundary to hatch.", cad_icons::HATCH_POLY, RibbonItemSize::Medium, ActiveTool::HatchPoly, tool_toggles)));
    g_hatch.items().add(Some(action_btn("ann.hatch.cfg", "Hatch Settings...", None, "Configure pattern, scale, and angle.", cad_icons::SETTINGS, RibbonItemSize::Medium, "HS", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::HatchSettings)
    })));
    g_hatch.items().add(Some(action_btn("ann.scale1", "Anno 1:1", None, "Set annotation view scale to 1.0.", cad_icons::ANNO_SCALE, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            s.annotation_scale.set(1.0);
            s.controller.borrow_mut().set_annotation_scale(1.0);
            s.refresh();
        }
    })));
    g_hatch.items().add(Some(action_btn("ann.scale2", "Anno 1:2", None, "Set annotation view scale to 2.0.", cad_icons::ANNO_SCALE, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            s.annotation_scale.set(2.0);
            s.controller.borrow_mut().set_annotation_scale(2.0);
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_hatch));

    ribbon.tabs().add(Some(tab));
}

fn build_graph_tab(ribbon: &Ref<Ribbon>, state: Rc<StudioAppState>) {
    let tab = make_tab("graph", "Graph", "G");
    let g_top = make_group("gr.top", "Topology Graph", 10, cad_icons::GRAPH);
    g_top.items().add(Some(dispatch_btn(Rc::clone(&state), "gr.palette", "Topology Palette", None, "Open Topology Graph workspace.", cad_icons::GRAPH, RibbonItemSize::Large, "TG", "GRAPH")));
    g_top.items().add(Some(dispatch_btn(Rc::clone(&state), "gr.overlay", "Toggle Overlay", None, "Show or hide topology edges on viewport.", cad_icons::GRAPH_OVERLAY, RibbonItemSize::Large, "OV", "GRAPHOVERLAY")));
    for (id, label, op, icon) in [
        ("gr.summary", "Summary", "summary", cad_icons::HEALTH),
        ("gr.components", "Components", "components", cad_icons::GRAPH_COMPONENTS),
        ("gr.orphans", "Orphans", "orphans", cad_icons::GRAPH_ORPHANS),
        ("gr.cycles", "Cycle Basis", "cycles", cad_icons::GRAPH_CYCLES),
        ("gr.bridges", "Bridges", "bridges", cad_icons::GRAPH_BRIDGES),
    ] {
        let s = Rc::clone(&state);
        g_top.items().add(Some(action_btn(id, label, None, "Run topology graph query.", icon, RibbonItemSize::Medium, "", move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.run_topology_operation(op);
            ctrl.open_palette(PaletteId::Graph);
            drop(ctrl);
            s.sync_dock_active_palette();
            s.refresh();
        })));
    }
    tab.groups().add(Some(g_top));

    let g_ref = make_group("gr.ref", "Reference Graph", 20, cad_icons::GRAPH);
    g_ref.items().add(Some(dispatch_btn(Rc::clone(&state), "gr.refs", "References Palette", None, "Open Reference Dependency Graph palette.", cad_icons::GRAPH, RibbonItemSize::Large, "RG", "REFERENCES")));
    g_ref.items().add(Some(action_btn("gr.impact", "Impact Analysis", None, "Analyze incoming/outgoing references for selection.", cad_icons::HEALTH, RibbonItemSize::Medium, "IM", {
        let s = Rc::clone(&state);
        move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.run_reference_graph_query("impact", "");
            ctrl.open_palette(PaletteId::References);
            drop(ctrl);
            s.sync_dock_active_palette();
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_ref));

    let g_diff = make_group("gr.diff", "Edit Previews", 30, cad_icons::PROPERTIES);
    g_diff.items().add(Some(dispatch_btn(Rc::clone(&state), "gr.previews", "Edit Previews", None, "Open Edit Previews & visual diff palette.", cad_icons::PROPERTIES, RibbonItemSize::Large, "EP", "EDITPREVIEWS")));
    g_diff.items().add(Some(action_btn("gr.mkdiff", "Stage Move Diff", None, "Stage a +10,+10 move diff preview for selected objects.", cad_icons::MOVE, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.create_move_edit_preview(10.0, 10.0);
            ctrl.open_palette(PaletteId::EditPreviews);
            drop(ctrl);
            s.sync_dock_active_palette();
            s.refresh();
        }
    })));
    g_diff.items().add(Some(action_btn("gr.applydiff", "Apply Diff", None, "Apply active edit preview as one undoable edit.", cad_icons::DIFF_APPLY, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || {
            s.controller.borrow_mut().apply_active_edit_preview();
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_diff));

    ribbon.tabs().add(Some(tab));
}

fn build_view_tab(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    tool_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
) {
    let tab = make_tab("view", "View", "V");
    let g_nav = make_group("vw.nav", "Navigate", 10, cad_icons::ZOOM_EXTENTS);
    g_nav.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.fit", "Zoom Extents", None, "Fit all geometry in view.", cad_icons::ZOOM_EXTENTS, RibbonItemSize::Large, "ZE", "ZOOMEXTENTS")));
    g_nav.items().add(Some(tool_toggle(Rc::clone(&state), "vw.pan", "Pan", "P", "Pan viewport by dragging.", cad_icons::PAN, RibbonItemSize::Medium, ActiveTool::Pan, tool_toggles)));
    g_nav.items().add(Some(tool_toggle(Rc::clone(&state), "vw.zw", "Zoom Window", "ZW", "Zoom to rectangular window.", cad_icons::ZOOM_WINDOW, RibbonItemSize::Medium, ActiveTool::ZoomWindow, tool_toggles)));
    g_nav.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.zi", "Zoom In", None, "Zoom in 25%.", cad_icons::ZOOM_IN, RibbonItemSize::Medium, "ZI", "ZOOMIN")));
    g_nav.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.zo", "Zoom Out", None, "Zoom out 20%.", cad_icons::ZOOM_OUT, RibbonItemSize::Medium, "ZO", "ZOOMOUT")));
    g_nav.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.regen", "Regen", None, "Rebuild scene and render caches.", cad_icons::REGEN, RibbonItemSize::Medium, "RE", "REGEN")));
    tab.groups().add(Some(g_nav));

    let g_ren = make_group("vw.ren", "Projection & Render", 20, cad_icons::UI_PROJECTION);
    g_ren.items().add(Some(action_btn("vw.proj", "Projection", None, "Cycle Top 2D / SE Isometric / Perspective projection.", cad_icons::UI_PROJECTION, RibbonItemSize::Large, "PJ", {
        let s = Rc::clone(&state);
        move || {
            s.controller.borrow_mut().cycle_viewport_projection();
            s.refresh();
        }
    })));
    g_ren.items().add(Some(action_btn("vw.backend", "Render Backend", None, "Switch between FerroUI Vector, Skia Raster, and SVG.", cad_icons::SETTINGS, RibbonItemSize::Medium, "RB", {
        let s = Rc::clone(&state);
        move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.render_backend = ctrl.render_backend.cycle();
            let label = ctrl.render_backend.label();
            ctrl.log_info(format!("Switched render backend to {label}."));
            drop(ctrl);
            s.refresh();
        }
    })));
    g_ren.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.diag", "Diagnostics", None, "Open Render Diagnostics palette.", cad_icons::HEALTH, RibbonItemSize::Medium, "DG", "DIAGNOSTICS")));
    tab.groups().add(Some(g_ren));

    let g_ui = make_group("vw.ui", "Interface", 30, cad_icons::CLEAN_SCREEN);
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.clean", "Clean Screen", Some("Ctrl+0"), "Maximize canvas by hiding chrome.", cad_icons::CLEAN_SCREEN, RibbonItemSize::Large, "CS", "CLEANSCREEN")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.pal", "Palettes", Some("Ctrl+Shift+H"), "Show or hide docked palettes.", cad_icons::UI_PALETTES, RibbonItemSize::Medium, "PL", "PALETTES")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.dock", "Dock L/R/Dual", None, "Cycle palette dock side: Right, Left, or Dual.", cad_icons::UI_DOCK, RibbonItemSize::Medium, "DK", "DOCK")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.cmd", "Command Line", Some("Ctrl+9"), "Toggle command line bar.", cad_icons::UI_CMDLINE, RibbonItemSize::Medium, "CL", "COMMANDLINE")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.menu", "Menu Bar", None, "Toggle classic CAD menu bar (MENUBAR).", cad_icons::UI_MENUBAR, RibbonItemSize::Medium, "MB", "MENUBAR")));
    g_ui.items().add(Some(action_btn("vw.textwin", "Text Window", Some("Ctrl+F2"), "Open full scrollable command log window.", cad_icons::UI_TEXTWIN, RibbonItemSize::Medium, "TW", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::CommandTextWindow)
    })));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.vcube", "ViewCube", None, "Toggle viewport orientation cube (VIEWCUBE).", cad_icons::UI_PROJECTION, RibbonItemSize::Medium, "VC", "VIEWCUBE")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.navbar", "Nav Bar", None, "Toggle floating viewport navigation bar (NAVBAR).", cad_icons::PAN, RibbonItemSize::Medium, "NB", "NAVBAR")));
    g_ui.items().add(Some(dispatch_btn(Rc::clone(&state), "vw.ucs", "UCS Icon", None, "Toggle coordinate UCS axes triad (UCSICON).", cad_icons::SETTINGS, RibbonItemSize::Medium, "UC", "UCSICON")));
    tab.groups().add(Some(g_ui));

    ribbon.tabs().add(Some(tab));
}

fn build_manage_tab(ribbon: &Ref<Ribbon>, state: Rc<StudioAppState>) {
    let tab = make_tab("manage", "Manage", "M");
    let g_auto = make_group("mg.auto", "Scripting & Variables", 5, cad_icons::WORKSPACES);
    g_auto.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.script", "Run Script", None, "Open CAD .scr Script Runner and sample scripts (SCRIPT).", cad_icons::WORKSPACES, RibbonItemSize::Large, "SC", "SCRIPT")));
    g_auto.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.sysvars", "System Variables", None, "Browse and edit all 50+ CAD system variables (SYSVDLG).", cad_icons::SETTINGS, RibbonItemSize::Medium, "SV", "SYSVDLG")));
    g_auto.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.dwgprops", "Drawing Props", None, "Inspect drawing statistics and metadata (DWGPROPS).", cad_icons::PROPERTIES, RibbonItemSize::Medium, "DP", "DWGPROPS")));
    tab.groups().add(Some(g_auto));

    let g_ws = make_group("mg.ws", "Workspaces & Branches", 10, cad_icons::WORKSPACES);
    g_ws.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.workspaces", "Workspaces", None, "Open Workspaces, Branches & Snapshots palette.", cad_icons::WORKSPACES, RibbonItemSize::Large, "WS", "WORKSPACE")));
    g_ws.items().add(Some(action_btn("mg.transfer", "UI Profiles JSON", None, "Save, export, or import UI workspace profiles.", cad_icons::EXPORT, RibbonItemSize::Medium, "TR", {
        let s = Rc::clone(&state);
        move || {
            let json = s.controller.borrow().export_ui_workspaces_json();
            s.transfer_json_input.set(json);
            s.modal.set(StudioModal::WorkspaceTransfer);
        }
    })));
    g_ws.items().add(Some(action_btn("mg.saveprefs", "Save Prefs", None, "Persist UI preferences and Ribbon state to disk.", cad_icons::SAVE_DOC, RibbonItemSize::Medium, "SP", {
        let s = Rc::clone(&state);
        move || {
            s.persist_preferences();
            s.controller.borrow_mut().log_info("Saved Studio preferences to disk.");
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_ws));

    let g_clean = make_group("mg.clean", "Health, Workflows & Settings", 20, cad_icons::HEALTH);
    g_clean.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.audit", "Health Audit", None, "Run drawing health audit.", cad_icons::HEALTH, RibbonItemSize::Large, "AU", "AUDIT")));
    g_clean.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.purge", "Purge Unused", None, "Purge unused layers and objects.", cad_icons::PURGE, RibbonItemSize::Medium, "PU", "PURGE")));
    g_clean.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.workflows", "Workflows", None, "Open Workflow Recorder & Replay palette.", cad_icons::WORKSPACES, RibbonItemSize::Medium, "WF", "WORKFLOWS")));
    g_clean.items().add(Some(action_btn("mg.settings", "Drafting Settings", None, "Configure Grid, Snap, Polar, and 9 OSNAP modes.", cad_icons::SETTINGS, RibbonItemSize::Medium, "DS", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::DraftingSettings)
    })));
    let r_cui = ribbon.clone();
    g_clean.items().add(Some(action_btn("mg.cui", "Customize Ribbon", None, "Open native FerroRibbon Customize Dialog.", cad_icons::UI_PALETTES, RibbonItemSize::Medium, "CU", move || {
        let _ = r_cui.show_customize_dialog(RibbonCustomizePage::Ribbon);
    })));
    g_clean.items().add(Some(dispatch_btn(Rc::clone(&state), "mg.reset", "Reset UI", None, "Reset interface layout and aids to defaults.", cad_icons::REGEN, RibbonItemSize::Medium, "RS", "RESETUI")));
    g_clean.items().add(Some(action_btn("mg.help", "Shortcuts", Some("F1"), "Show command reference and keyboard shortcuts.", cad_icons::HELP, RibbonItemSize::Medium, "HP", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::Help)
    })));
    tab.groups().add(Some(g_clean));

    ribbon.tabs().add(Some(tab));
}

fn build_output_tab(ribbon: &Ref<Ribbon>, state: Rc<StudioAppState>) {
    let tab = make_tab("output", "Output", "O");
    let g_plot = make_group("out.plot", "Plot & Page Setup", 5, cad_icons::EXPORT);
    g_plot.items().add(Some(dispatch_btn(Rc::clone(&state), "out.plot.now", "Plot…", Some("Ctrl+P"), "Plot or export active layout using Page Setup settings (PLOT).", cad_icons::EXPORT, RibbonItemSize::Large, "PL", "PLOT")));
    g_plot.items().add(Some(dispatch_btn(Rc::clone(&state), "out.pagesetup", "Page Setup", None, "Configure paper size, orientation, scale, and plot style (PAGESETUP).", cad_icons::SETTINGS, RibbonItemSize::Medium, "PS", "PAGESETUP")));
    g_plot.items().add(Some(dispatch_btn(Rc::clone(&state), "out.dwgprops", "Drawing Props", None, "Inspect drawing metadata and summary statistics (DWGPROPS).", cad_icons::PROPERTIES, RibbonItemSize::Medium, "DP", "DWGPROPS")));
    tab.groups().add(Some(g_plot));

    let g_save = make_group("out.save", "Save Drawings", 10, cad_icons::SAVE_DOC);
    g_save.items().add(Some(action_btn("out.save.now", "Save", Some("Ctrl+S"), "Save active drawing in place (or Save As if unsaved).", cad_icons::SAVE_DOC, RibbonItemSize::Large, "SV", {
        let s = Rc::clone(&state);
        move || s.save_active_direct()
    })));
    g_save.items().add(Some(action_btn("out.save.as", "Save As…", Some("Ctrl+Shift+S"), "Save drawing to a new DXF/DWG path via OS dialog.", cad_icons::SAVE_DOC, RibbonItemSize::Medium, "AS", {
        let s = Rc::clone(&state);
        move || s.save_file_as_native(None)
    })));
    g_save.items().add(Some(dispatch_btn(Rc::clone(&state), "out.saveall", "Save All", None, "Save all modified drawings with existing paths.", cad_icons::SAVE_ALL, RibbonItemSize::Medium, "SA", "SAVEALL")));
    g_save.items().add(Some(action_btn("out.save.opts", "Format Options", None, "Choose DXF Binary, R12, DWG, or batch export options.", cad_icons::SETTINGS, RibbonItemSize::Medium, "FO", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::SaveFile)
    })));
    tab.groups().add(Some(g_save));

    let g_exp = make_group("out.exp", "Export", 20, cad_icons::EXPORT);
    g_exp.items().add(Some(action_btn("out.svg", "Export SVG…", None, "Export active viewport to scalable SVG via OS save dialog.", cad_icons::EXPORT, RibbonItemSize::Large, "SG", {
        let s = Rc::clone(&state);
        move || s.save_file_as_native(Some("svg"))
    })));
    g_exp.items().add(Some(action_btn("out.png", "Export PNG…", None, "Export raster PNG (1600×1000) via OS save dialog.", cad_icons::EXPORT_PNG, RibbonItemSize::Medium, "PN", {
        let s = Rc::clone(&state);
        move || s.save_file_as_native(Some("png"))
    })));
    g_exp.items().add(Some(action_btn("out.json", "Snapshot JSON…", None, "Export Shadow Graph JSON via OS save dialog.", cad_icons::GRAPH, RibbonItemSize::Medium, "JS", {
        let s = Rc::clone(&state);
        move || s.save_file_as_native(Some("json"))
    })));
    g_exp.items().add(Some(action_btn("out.csv", "Schedule CSV…", None, "Export active discipline schedule CSV via OS save dialog.", cad_icons::EXPORT_CSV, RibbonItemSize::Medium, "CS", {
        let s = Rc::clone(&state);
        move || s.save_file_as_native(Some("csv"))
    })));
    tab.groups().add(Some(g_exp));

    ribbon.tabs().add(Some(tab));
}

fn build_modules_tab(ribbon: &Ref<Ribbon>, state: Rc<StudioAppState>) {
    let tab = make_tab("modules", "Modules", "U");
    let g_disc = make_group("mod.disc", "Disciplines", 10, cad_icons::MODULES);
    g_disc.items().add(Some(dispatch_btn(Rc::clone(&state), "mod.open", "Modules Palette", None, "Open Discipline Modules palette.", cad_icons::MODULES, RibbonItemSize::Large, "MD", "MODULES")));
    for (id, label, mod_key, icon) in [
        ("mod.pid", "P&ID Analysis", "pid", cad_icons::MOD_PID),
        ("mod.elec", "Electrical Analysis", "electrical", cad_icons::MOD_ELEC),
        ("mod.pipe", "Piping Analysis", "piping", cad_icons::MOD_PIPE),
    ] {
        let s = Rc::clone(&state);
        g_disc.items().add(Some(action_btn(id, label, None, "Run discipline validation, schedule, and connectivity.", icon, RibbonItemSize::Medium, "", move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.active_module_id = mod_key.to_string();
            ctrl.run_module_analysis(mod_key);
            ctrl.open_palette(PaletteId::Modules);
            drop(ctrl);
            s.sync_dock_active_palette();
            s.refresh();
        })));
    }
    tab.groups().add(Some(g_disc));

    let g_views = make_group("mod.views", "Module Views", 20, cad_icons::MOD_SCHEDULE);
    for (id, label, subtab, icon) in [
        ("mod.tab.sched", "Schedules / BOM", "schedules", cad_icons::MOD_SCHEDULE),
        ("mod.tab.val", "Validation", "validation", cad_icons::MOD_VALIDATE),
        ("mod.tab.conn", "Connectivity", "connectivity", cad_icons::MOD_CONNECT),
    ] {
        let s = Rc::clone(&state);
        g_views.items().add(Some(action_btn(id, label, None, "Switch discipline module view.", icon, RibbonItemSize::Medium, "", move || {
            let mut ctrl = s.controller.borrow_mut();
            ctrl.active_module_subtab = subtab.to_string();
            ctrl.open_palette(PaletteId::Modules);
            drop(ctrl);
            s.sync_dock_active_palette();
            s.refresh();
        })));
    }
    tab.groups().add(Some(g_views));

    ribbon.tabs().add(Some(tab));
}

fn build_agents_tab(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    perm_toggles: &mut Vec<(AgentPermissionMode, Ref<RibbonToggleButton>)>,
) {
    let tab = make_tab("agents", "Agents", "T");
    let g_ai = make_group("ag.ai", "Shadow AI & MCP", 10, cad_icons::AGENTS);
    g_ai.items().add(Some(dispatch_btn(Rc::clone(&state), "ag.open", "Agents Palette", Some("Ctrl+Shift+A"), "Open or close the Shadow AI Agent workspace dock.", cad_icons::AGENTS, RibbonItemSize::Large, "AI", "AGENTS")));
    g_ai.items().add(Some(action_btn("ag.attach", "Attach @Ref", None, "Attach selected drawing objects to Agent prompt context.", cad_icons::ATTACH_REF, RibbonItemSize::Medium, "AT", {
        let s = Rc::clone(&state);
        move || {
            s.controller.borrow_mut().attach_selection_to_agent();
            if !s.agent_dock_open.get_untracked() {
                s.agent_dock_open.set(true);
                s.sync_dock_layout();
            }
            s.refresh();
        }
    })));
    g_ai.items().add(Some(action_btn("ag.mcp", "MCP Catalog", None, "Browse and execute all Shadow MCP tools.", cad_icons::MCP_CATALOG, RibbonItemSize::Medium, "MC", {
        let s = Rc::clone(&state);
        move || {
            s.controller.borrow_mut().active_agent_subtab = "mcp".to_string();
            if !s.agent_dock_open.get_untracked() {
                s.agent_dock_open.set(true);
                s.sync_dock_layout();
            }
            s.refresh();
        }
    })));
    tab.groups().add(Some(g_ai));

    let g_perm = make_group("ag.perm", "Permissions", 20, cad_icons::PERM_APPROVE);
    for (id, label, kt, desc, icon, mode) in [
        (
            "ag.perm.ro",
            "Read Only",
            "RO",
            "Inspect drawing & run read-only analysis tools without staging edits.",
            cad_icons::PERM_READONLY,
            AgentPermissionMode::ReadOnly,
        ),
        (
            "ag.perm.ws",
            "Approve Edits",
            "AP",
            "Stage non-destructive edit diffs for user approval before applying.",
            cad_icons::PERM_APPROVE,
            AgentPermissionMode::WorkspaceWrite,
        ),
        (
            "ag.perm.full",
            "Full Access",
            "FA",
            "Allow AI agent tools to apply undoable drawing edits directly.",
            cad_icons::PERM_FULL,
            AgentPermissionMode::FullAccess,
        ),
    ] {
        let s = Rc::clone(&state);
        let b = RibbonToggleButton::new();
        b.set_id(Some(id.into()));
        b.set_label(Some(label.into()));
        b.set_key_tip(Some(kt.into()));
        b.set_icon(cad_icons::icon_boxed(icon));
        b.set_screen_tip(Some(make_screen_tip(label, desc, None)));
        b.set_size(RibbonItemSize::Medium);
        b.set_simplified_label(RibbonSimplifiedLabel::Show);
        b.set_command(Some(StudioCommand::new(move || {
            s.controller.borrow_mut().set_agent_permission_mode(mode);
            s.refresh();
        })));
        perm_toggles.push((mode, b.clone()));
        let ctrl: Ref<Control> = b.upcast();
        RibbonSearch::set_keywords(&ctrl, Some(format!("{label}, {desc}")));
        g_perm.items().add(Some(ctrl));
    }
    tab.groups().add(Some(g_perm));

    ribbon.tabs().add(Some(tab));
}

fn build_contextual_tabs(
    ribbon: &Ref<Ribbon>,
    state: Rc<StudioAppState>,
    tool_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
    spinner_syncing: Rc<std::cell::Cell<bool>>,
) -> (
    Ref<RibbonSpinner>,
    Ref<RibbonSpinner>,
    Ref<RibbonSpinner>,
    Ref<RibbonSpinner>,
) {
    // 1. Selection Contextual Tab
    let sel_tab = make_tab("ctx.selection.tab", "Selection", "JS");
    sel_tab.set_contextual_group_id(Some("ctx.selection".into()));
    let g_sel = make_group("ctx.sel.act", "Selected Objects", 10, cad_icons::SELECT);
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.props", "Properties", None, "Inspect selected entity properties.", cad_icons::PROPERTIES, RibbonItemSize::Large, "PR", "PROPERTIES")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.move", "Move", None, "Move selection.", cad_icons::MOVE, RibbonItemSize::Medium, "M", "MOVE")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.copy", "Copy", None, "Copy selection.", cad_icons::COPY, RibbonItemSize::Medium, "CO", "COPY")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.rot", "Rotate", None, "Rotate selection.", cad_icons::ROTATE, RibbonItemSize::Medium, "RO", "ROTATE")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.scale", "Scale", None, "Scale selection.", cad_icons::SCALE, RibbonItemSize::Medium, "SC", "SCALE")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.iso", "Isolate Layer", None, "Isolate selected object layers.", cad_icons::ISOLATE, RibbonItemSize::Medium, "IS", "LAYISO")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.exp", "Explode", None, "Explode selection.", cad_icons::EXPLODE, RibbonItemSize::Medium, "X", "EXPLODE")));
    g_sel.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.sel.erase", "Erase", Some("Del"), "Delete selected objects.", cad_icons::ERASE, RibbonItemSize::Large, "E", "ERASE")));
    sel_tab.groups().add(Some(g_sel));
    ribbon.tabs().add(Some(sel_tab));

    // 2. Block Editor Contextual Tab (Full C# Shadow Studio parity: Definition, Draw, Modify, Attributes)
    let bedit_tab = make_tab("ctx.bedit.tab", "Block Editor", "JB");
    bedit_tab.set_contextual_group_id(Some("ctx.bedit".into()));
    let g_be = make_group("ctx.be.def", "Block Definition", 10, cad_icons::BLOCK_EDIT);
    g_be.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.save", "Save Block", None, "Save edits and exit Block Editor (BSAVE).", cad_icons::CLOSE_EDITOR, RibbonItemSize::Large, "SV", "BSAVE")));
    g_be.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.close", "Close Editor", None, "Discard changes and exit Block Editor (BCLOSE).", cad_icons::ERASE, RibbonItemSize::Large, "CL", "BCLOSE")));
    bedit_tab.groups().add(Some(g_be));

    let g_be_draw = make_group("ctx.be.draw", "Draw in Block", 20, cad_icons::LINE);
    g_be_draw.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.line", "Line", "L", "Draw a line inside block.", cad_icons::LINE, RibbonItemSize::Medium, ActiveTool::Line, tool_toggles)));
    g_be_draw.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.pline", "Polyline", "PL", "Draw a polyline inside block.", cad_icons::POLYLINE, RibbonItemSize::Medium, ActiveTool::Polyline, tool_toggles)));
    g_be_draw.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.circle", "Circle", "C", "Draw a circle inside block.", cad_icons::CIRCLE, RibbonItemSize::Medium, ActiveTool::Circle, tool_toggles)));
    g_be_draw.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.arc", "Arc", "A", "Draw an arc inside block.", cad_icons::ARC, RibbonItemSize::Medium, ActiveTool::Arc, tool_toggles)));
    g_be_draw.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.rect", "Rectangle", "RC", "Draw a rectangle inside block.", cad_icons::RECTANGLE, RibbonItemSize::Medium, ActiveTool::Rectangle, tool_toggles)));
    bedit_tab.groups().add(Some(g_be_draw));

    let g_be_mod = make_group("ctx.be.mod", "Modify in Block", 30, cad_icons::MOVE);
    g_be_mod.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.move", "Move", "M", "Move entities inside block.", cad_icons::MOVE, RibbonItemSize::Medium, ActiveTool::Move, tool_toggles)));
    g_be_mod.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.copy", "Copy", "CO", "Copy entities inside block.", cad_icons::COPY, RibbonItemSize::Medium, ActiveTool::Copy, tool_toggles)));
    g_be_mod.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.rot", "Rotate", "RO", "Rotate entities inside block.", cad_icons::ROTATE, RibbonItemSize::Medium, ActiveTool::Rotate, tool_toggles)));
    g_be_mod.items().add(Some(tool_toggle(Rc::clone(&state), "ctx.be.trim", "Trim", "TR", "Trim geometry inside block.", cad_icons::TRIM, RibbonItemSize::Medium, ActiveTool::Trim, tool_toggles)));
    g_be_mod.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.erase", "Erase", None, "Erase selected entities inside block.", cad_icons::ERASE, RibbonItemSize::Medium, "E", "ERASE")));
    bedit_tab.groups().add(Some(g_be_mod));

    let g_be_att = make_group("ctx.be.att", "Attributes", 40, cad_icons::PROPERTIES);
    g_be_att.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.attdef", "Define Attr", None, "Define block attribute (ATTDEF).", cad_icons::TEXT, RibbonItemSize::Medium, "AD", "ATTDEF")));
    g_be_att.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.battman", "Manage Attrs", None, "Open Block Attribute Manager (BATTMAN).", cad_icons::PROPERTIES, RibbonItemSize::Medium, "BM", "BATTMAN")));
    g_be_att.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.be.sync", "Sync Attrs", None, "Synchronize block attributes (ATTSYNC).", cad_icons::PROPERTIES, RibbonItemSize::Medium, "SY", "ATTSYNC")));
    bedit_tab.groups().add(Some(g_be_att));
    ribbon.tabs().add(Some(bedit_tab));

    // 3. Hatch Creation Contextual Tab (with Vector Icon RibbonGallery & Scrubbable RibbonSpinners)
    let hatch_tab = make_tab("ctx.hatch.tab", "Hatch Creation", "JH");
    hatch_tab.set_contextual_group_id(Some("ctx.hatch".into()));
    let g_hp = make_group("ctx.hp.pat", "Pattern Gallery & Properties", 10, cad_icons::HATCH);
    attach_dialog_launcher(
        &g_hp,
        "Hatch Pattern Settings",
        "Open Hatch Settings dialog for custom pattern, scale, and angle.",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::HatchSettings)
        },
    );
    let hatch_gal = RibbonGallery::new();
    hatch_gal.set_id(Some("ctx.hp.gallery".into()));
    hatch_gal.set_item_width(64.0);
    hatch_gal.set_item_height(46.0);
    hatch_gal.set_min_columns(3);
    hatch_gal.set_max_columns(5);
    hatch_gal.set_rows(1);
    for (pat, cat, icon_spec) in [
        ("SOLID", "Solid", cad_icons::HATCH_SOLID),
        ("ANSI31", "ANSI", cad_icons::HATCH_ANSI31),
        ("ANSI37", "ANSI", cad_icons::HATCH_ANSI37),
        ("CROSS", "ISO", cad_icons::HATCH_CROSS),
        ("DOTS", "ISO", cad_icons::HATCH_DOTS),
        ("DASH", "ISO", cad_icons::HATCH_DASH),
        ("LINE", "ISO", cad_icons::HATCH_LINE),
        ("NET", "Architectural", cad_icons::HATCH_NET),
        ("BRICK", "Architectural", cad_icons::HATCH_BRICK),
    ] {
        let item = RibbonGalleryItem::new();
        item.set_label(Some(pat.into()));
        item.set_category(Some(cat.into()));
        item.set_icon(cad_icons::icon_boxed(icon_spec));
        item.set_item_value(Some(Rc::new(pat.to_string())));
        hatch_gal.items().add_native(Some(Rc::new(item)));
    }
    {
        let s_hg = Rc::clone(&state);
        hatch_gal.set_command(Some(StudioCommand::with_param(move |param| {
            let pat = param
                .and_then(|p| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "ANSI31".into());
            if let Ok(mut ctrl) = s_hg.controller.try_borrow_mut() {
                ctrl.aids.hatch_pattern = pat.clone();
                ctrl.log_info(format!("Hatch pattern = {pat}"));
            }
            s_hg.refresh();
        })));
    }
    g_hp.items().add(Some(hatch_gal.upcast()));

    let h_scale = RibbonSpinner::new();
    h_scale.set_id(Some("ctx.hp.scale".into()));
    h_scale.set_label(Some("Scale:".into()));
    h_scale.set_minimum(0.05);
    h_scale.set_maximum(500.0);
    h_scale.set_increment(0.25);
    h_scale.set_numeric_value(1.0);
    h_scale.set_unit(Some("×".into()));
    h_scale.set_is_scrub_enabled(true);
    {
        let s_hs = Rc::clone(&state);
        let sync_hs = Rc::clone(&spinner_syncing);
        h_scale.set_command(Some(StudioCommand::with_param(move |param| {
            if sync_hs.get() {
                return;
            }
            if let Some(v) = param.and_then(|p| p.downcast_ref::<f64>().copied())
                && v.is_finite()
                && v > 0.0
            {
                if let Ok(mut ctrl) = s_hs.controller.try_borrow_mut() {
                    ctrl.aids.hatch_scale = v;
                }
                s_hs.refresh();
            }
        })));
    }

    let h_angle = RibbonSpinner::new();
    h_angle.set_id(Some("ctx.hp.angle".into()));
    h_angle.set_label(Some("Angle:".into()));
    h_angle.set_minimum(0.0);
    h_angle.set_maximum(360.0);
    h_angle.set_increment(15.0);
    h_angle.set_numeric_value(0.0);
    h_angle.set_unit(Some("°".into()));
    h_angle.set_is_scrub_enabled(true);
    {
        let s_ha = Rc::clone(&state);
        let sync_ha = Rc::clone(&spinner_syncing);
        h_angle.set_command(Some(StudioCommand::with_param(move |param| {
            if sync_ha.get() {
                return;
            }
            if let Some(v) = param.and_then(|p| p.downcast_ref::<f64>().copied())
                && v.is_finite()
            {
                if let Ok(mut ctrl) = s_ha.controller.try_borrow_mut() {
                    ctrl.aids.hatch_angle_deg = v.rem_euclid(360.0);
                }
                s_ha.refresh();
            }
        })));
    }

    let h_spin_stack = RibbonStackPanel::new();
    h_spin_stack.set_orientation(Orientation::Vertical);
    h_spin_stack.items().add(Some(h_scale.clone().upcast()));
    h_spin_stack.items().add(Some(h_angle.clone().upcast()));
    h_spin_stack.items().add(Some(action_btn("ctx.hp.cfg", "More Options…", None, "Open Hatch Settings dialog.", cad_icons::SETTINGS, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::HatchSettings)
    })));
    g_hp.items().add(Some(h_spin_stack.upcast()));
    g_hp.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.hp.close", "Close Hatch", None, "Exit Hatch tool.", cad_icons::CLOSE_EDITOR, RibbonItemSize::Large, "CL", "SELECT")));
    hatch_tab.groups().add(Some(g_hp));
    ribbon.tabs().add(Some(hatch_tab));

    // 4. Text Editor Contextual Tab (with native RibbonSpinners!)
    let text_tab = make_tab("ctx.text.tab", "Text Editor", "JT");
    text_tab.set_contextual_group_id(Some("ctx.text".into()));
    let g_tx = make_group("ctx.tx.style", "Text Height & Rotation", 10, cad_icons::MTEXT);
    attach_dialog_launcher(
        &g_tx,
        "Text Style Manager",
        "Manage default text style, height, and SHX vector fonts (STYLE).",
        {
            let s = Rc::clone(&state);
            move || s.modal.set(StudioModal::TextStyleManager)
        },
    );
    let tx_height = RibbonSpinner::new();
    tx_height.set_id(Some("ctx.tx.height".into()));
    tx_height.set_label(Some("Height:".into()));
    tx_height.set_minimum(0.5);
    tx_height.set_maximum(500.0);
    tx_height.set_increment(0.5);
    tx_height.set_numeric_value(3.5);
    tx_height.set_unit(Some("mm".into()));
    {
        let s_th = Rc::clone(&state);
        let sync_th = Rc::clone(&spinner_syncing);
        tx_height.set_command(Some(StudioCommand::with_param(move |param| {
            if sync_th.get() {
                return;
            }
            if let Some(v) = param.and_then(|p| p.downcast_ref::<f64>().copied())
                && v.is_finite()
                && v > 0.0
            {
                if let Ok(mut ctrl) = s_th.controller.try_borrow_mut() {
                    ctrl.aids.text_height = v;
                }
                s_th.refresh();
            }
        })));
    }
    let tx_rot = RibbonSpinner::new();
    tx_rot.set_id(Some("ctx.tx.rot".into()));
    tx_rot.set_label(Some("Rotation:".into()));
    tx_rot.set_minimum(0.0);
    tx_rot.set_maximum(360.0);
    tx_rot.set_increment(15.0);
    tx_rot.set_numeric_value(0.0);
    tx_rot.set_unit(Some("°".into()));
    {
        let s_tr = Rc::clone(&state);
        let sync_tr = Rc::clone(&spinner_syncing);
        tx_rot.set_command(Some(StudioCommand::with_param(move |param| {
            if sync_tr.get() {
                return;
            }
            if let Some(v) = param.and_then(|p| p.downcast_ref::<f64>().copied())
                && v.is_finite()
            {
                if let Ok(mut ctrl) = s_tr.controller.try_borrow_mut() {
                    ctrl.aids.text_rotation_deg = v.rem_euclid(360.0);
                }
                s_tr.refresh();
            }
        })));
    }
    let tx_stack = RibbonStackPanel::new();
    tx_stack.set_orientation(Orientation::Vertical);
    tx_stack.items().add(Some(tx_height.clone().upcast()));
    tx_stack.items().add(Some(tx_rot.clone().upcast()));
    tx_stack.items().add(Some(action_btn("ctx.tx.mgr", "Text Styles…", None, "Open Text Style Manager.", cad_icons::TEXT, RibbonItemSize::Medium, "", {
        let s = Rc::clone(&state);
        move || s.modal.set(StudioModal::TextStyleManager)
    })));
    g_tx.items().add(Some(tx_stack.upcast()));
    g_tx.items().add(Some(dispatch_btn(Rc::clone(&state), "ctx.tx.close", "Close Text", None, "Exit Text placement tool.", cad_icons::CLOSE_EDITOR, RibbonItemSize::Large, "CL", "SELECT")));
    text_tab.groups().add(Some(g_tx));
    ribbon.tabs().add(Some(text_tab));
    (h_scale, h_angle, tx_height, tx_rot)
}

// =============================================================================
// Builders & Helpers
// =============================================================================

fn add_contextual_group(
    ribbon: &Ref<Ribbon>,
    id: &str,
    header: &str,
    color: Color,
    activation: RibbonContextualActivation,
) {
    let g = RibbonContextualTabGroup::new();
    g.set_id(Some(id.into()));
    g.set_header(Some(header.into()));
    g.set_color(color);
    g.set_activation(activation);
    ribbon.contextual_groups().add(Some(g));
}

fn make_tab(id: &str, header: &str, key_tip: &str) -> Ref<RibbonTab> {
    let tab = RibbonTab::new();
    tab.set_id(Some(id.into()));
    tab.set_header(Some(header.into()));
    tab.set_key_tip(Some(key_tip.into()));
    tab
}

fn make_group(id: &str, header: &str, reduction_order: i32, icon_spec: &str) -> Ref<RibbonGroup> {
    let g = RibbonGroup::new();
    g.set_id(Some(id.into()));
    g.set_header(Some(header.into()));
    g.set_reduction_order(reduction_order);
    g.set_icon(cad_icons::icon_boxed(icon_spec));
    g
}

fn attach_dialog_launcher(
    group: &Ref<RibbonGroup>,
    title: &str,
    desc: &str,
    on_click: impl Fn() + 'static,
) {
    group.set_is_dialog_launcher_visible(true);
    group.set_dialog_launcher_command(Some(StudioCommand::new(on_click)));
    group.set_dialog_launcher_screen_tip(Some(make_screen_tip(title, desc, None)));
}

fn make_screen_tip(title: &str, desc: &str, shortcut: Option<&str>) -> BoxedValue {
    let tip = RibbonScreenTip::new();
    tip.set_title(Some(title.into()));
    tip.set_description(Some(desc.into()));
    if let Some(sc) = shortcut {
        let formatted = if cfg!(target_os = "macos") {
            sc.replace("Ctrl+", "Cmd+")
        } else {
            sc.to_string()
        };
        tip.set_shortcut(Some(formatted));
    }
    tip.set_help_text(Some("Press F1 for shortcuts & command help".into()));
    Control::boxed(tip)
}

#[allow(clippy::too_many_arguments)]
fn command_btn(
    id: &str,
    label: &str,
    shortcut: Option<&str>,
    desc: &str,
    icon_spec: &str,
    size: RibbonItemSize,
    key_tip: &str,
    cmd: Rc<StudioCommand>,
) -> Ref<Control> {
    let b = RibbonButton::new();
    b.set_id(Some(id.into()));
    b.set_label(Some(label.into()));
    if !key_tip.is_empty() {
        b.set_key_tip(Some(key_tip.into()));
    }
    if let Some(sc) = shortcut {
        b.set_shortcut(Some(if cfg!(target_os = "macos") {
            sc.replace("Ctrl+", "Cmd+")
        } else {
            sc.to_string()
        }));
    }
    b.set_icon(cad_icons::icon_boxed(icon_spec));
    b.set_large_icon(cad_icons::icon_large_boxed(icon_spec));
    b.set_screen_tip(Some(make_screen_tip(label, desc, shortcut)));
    b.set_size(size);
    b.set_simplified_label(RibbonSimplifiedLabel::Show);
    b.set_command(Some(cmd));
    let ctrl: Ref<Control> = b.upcast();
    RibbonSearch::set_keywords(&ctrl, Some(format!("{label}, {desc}")));
    ctrl
}

#[allow(clippy::too_many_arguments)]
fn action_btn(
    id: &str,
    label: &str,
    shortcut: Option<&str>,
    desc: &str,
    icon_spec: &str,
    size: RibbonItemSize,
    key_tip: &str,
    action: impl Fn() + 'static,
) -> Ref<Control> {
    command_btn(id, label, shortcut, desc, icon_spec, size, key_tip, StudioCommand::new(action))
}

#[allow(clippy::too_many_arguments)]
fn dispatch_btn(
    state: Rc<StudioAppState>,
    id: &str,
    label: &str,
    shortcut: Option<&str>,
    desc: &str,
    icon_spec: &str,
    size: RibbonItemSize,
    key_tip: &str,
    target: &'static str,
) -> Ref<Control> {
    action_btn(id, label, shortcut, desc, icon_spec, size, key_tip, move || {
        state.execute_command(target);
    })
}

#[allow(clippy::too_many_arguments)]
fn tool_toggle(
    state: Rc<StudioAppState>,
    id: &str,
    label: &str,
    key_tip: &str,
    desc: &str,
    icon_spec: &str,
    size: RibbonItemSize,
    tool: ActiveTool,
    out_toggles: &mut Vec<(ActiveTool, Ref<RibbonToggleButton>)>,
) -> Ref<Control> {
    let b = RibbonToggleButton::new();
    b.set_id(Some(id.into()));
    b.set_label(Some(label.into()));
    if !key_tip.is_empty() {
        b.set_key_tip(Some(key_tip.into()));
    }
    b.set_icon(cad_icons::icon_boxed(icon_spec));
    b.set_large_icon(cad_icons::icon_large_boxed(icon_spec));
    b.set_screen_tip(Some(make_screen_tip(label, desc, None)));
    b.set_size(size);
    b.set_simplified_label(RibbonSimplifiedLabel::Show);
    b.set_command(Some(StudioCommand::new(move || {
        state.controller.borrow_mut().set_tool(tool);
        state.refresh();
    })));
    out_toggles.push((tool, b.clone()));
    let ctrl: Ref<Control> = b.upcast();
    RibbonSearch::set_keywords(&ctrl, Some(format!("{label}, {}", tool.name())));
    ctrl
}

#[allow(clippy::too_many_arguments)]
fn split_btn(
    state: Rc<StudioAppState>,
    id: &str,
    label: &str,
    key_tip: &str,
    desc: &str,
    icon_spec: &str,
    size: RibbonItemSize,
    primary_tool: ActiveTool,
    match_tools: &[ActiveTool],
    variants: &[(&str, &str, &'static str)],
    flyouts: &mut Vec<Ref<MenuFlyout>>,
    split_toggles: &mut Vec<(Vec<ActiveTool>, Ref<RibbonSplitButton>)>,
) -> Ref<Control> {
    let b = RibbonSplitButton::new();
    b.set_id(Some(id.into()));
    b.set_label(Some(label.into()));
    if !key_tip.is_empty() {
        b.set_key_tip(Some(key_tip.into()));
    }
    b.set_icon(cad_icons::icon_boxed(icon_spec));
    b.set_large_icon(cad_icons::icon_large_boxed(icon_spec));
    b.set_screen_tip(Some(make_screen_tip(label, desc, None)));
    b.set_size(size);
    b.set_is_checkable(true);
    b.set_follow_last_choice(true);
    let s_prim = Rc::clone(&state);
    b.set_command(Some(StudioCommand::new(move || {
        s_prim.controller.borrow_mut().set_tool(primary_tool);
        s_prim.refresh();
    })));

    let flyout = MenuFlyout::new();
    for &(item_label, item_icon, target) in variants {
        let s_v = Rc::clone(&state);
        let act = MarkupDelegate::action(move || {
            s_v.execute_command(target);
        });
        if let Ok(mi) = RibbonMenu::item(
            Some(item_label.to_string()),
            Some(act),
            cad_icons::icon_boxed(item_icon),
            None,
        ) {
            flyout.items().add(Some(Control::boxed(mi)));
        }
    }
    b.set_flyout(Some(flyout.clone().upcast::<FlyoutBase>()));
    flyouts.push(flyout);
    split_toggles.push((match_tools.to_vec(), b.clone()));
    let ctrl: Ref<Control> = b.upcast();
    RibbonSearch::set_keywords(&ctrl, Some(format!("{label}, {desc}")));
    ctrl
}
