#![forbid(unsafe_code)]

//! Shared FerroUI + FerroRibbon + FerroDock CAD Studio shell (`netDxf.Shadow`).
//!
//! Used by both the native desktop binary (`netdxf-ferroui-studio`) and the
//! WebAssembly browser host (`netdxf-ferroui-studio-browser`).

pub mod cad_icons;
pub mod chrome;
pub mod command_bar;
pub mod dialogs;
pub mod dock_workspace;
pub mod grids;
pub mod palettes;
pub mod palettes_extra;
pub mod ribbon;
pub mod state;
pub mod viewport_control;
pub mod viewport_renderer;

ferroui_markup_xaml::include_compiled_xaml!();
use compiled_markup::THEME_PARTS_FERROUI_THEMES_WINUI_WINUITHEME as WINUI_THEME_PARTS;

use crate::chrome::{build_classic_menubar, build_document_tabs};
use crate::command_bar::{
    build_command_autocomplete_overlay, build_command_bar, build_layout_bar, build_status_bar,
};
use crate::dialogs::build_modal_overlay;
use crate::dock_workspace::{install_dock_theme, register_dock_templates, StudioDockHost};
use crate::grids::install_treedatagrid_and_colorpicker_themes;
use crate::ribbon::{build_native_ribbon_chrome, install_ribbon_theme};
use crate::state::{brush_bg_root, brush_splitter, StudioAppState, StudioModal};
use crate::viewport_control::{build_viewport_overlay_host, CadViewportControl};
use ferroui_base::input::{InputElement, Key, KeyModifiers};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::media::{FontFamily, FontManagerOptions};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::{Ref, Visual};
use ferroui_controls::{Application, GridResizeDirection, TextBox, TopLevel};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteId;
use std::collections::HashMap;
use std::rc::Rc;

const RIBBON_SYMBOL_FONT: &str = "ferres://FerroRibbon/Assets/Fonts/uno-fluentui-assets.ttf#Symbols";
const INTER_FONT: &str = "fonts:Inter#Inter";

/// Font options for browser hosts where no OS system fonts are available.
/// Uses the embedded Inter family as default + maps Ribbon icon and monospace families.
pub fn browser_font_options() -> FontManagerOptions {
    FontManagerOptions {
        default_family_name: Some(INTER_FONT.into()),
        font_family_mappings: Some(HashMap::from([
            ("Segoe Fluent Icons".into(), FontFamily::new(RIBBON_SYMBOL_FONT)),
            ("Segoe MDL2 Assets".into(), FontFamily::new(RIBBON_SYMBOL_FONT)),
            ("Segoe UI".into(), FontFamily::new(INTER_FONT)),
            ("Consolas".into(), FontFamily::new(INTER_FONT)),
            ("monospace".into(), FontFamily::new(INTER_FONT)),
            ("sans-serif".into(), FontFamily::new(INTER_FONT)),
        ])),
        ..Default::default()
    }
}

/// Installs trimmed WinUI Compact, Fluent CAD, TreeDataGrid, ColorPicker, FerroRibbon, and FerroDock themes.
pub fn install_studio_themes(app: &Ref<Application>) {
    app.set_requested_theme_variant(Some(ThemeVariant::dark()));
    let winui_theme = ferroui_themes_winui::WinUITheme::with_parts(None, WINUI_THEME_PARTS);
    winui_theme.set_density_style(ferroui_themes_winui::DensityStyle::Compact);
    app.styles().add(winui_theme.as_style());
    ferroui_cad_controls::theme::install_fluent_cad_styles(app);
    install_treedatagrid_and_colorpicker_themes(app);
    install_ribbon_theme(app);
    install_dock_theme(app);
}

fn build_center_area(state: Rc<StudioAppState>, vp_ctrl: Ref<CadViewportControl>) -> Element {
    let viewport_host = build_viewport_overlay_host(Rc::clone(&state), vp_ctrl);
    let ac_overlay = build_command_autocomplete_overlay(Rc::clone(&state));
    let cmd_bar = build_command_bar(Rc::clone(&state));
    let layout_bar = build_layout_bar(Rc::clone(&state));
    let splitter = grid_splitter()
        .height(4.0)
        .is_visible(state.cmd_line_visible)
        .resize_direction(GridResizeDirection::Rows)
        .background(Some(brush_splitter()))
        .grid_row(1);
    grid()
        .row_definitions("*,Auto,Auto,Auto")
        .child(grid().grid_row(0).child(viewport_host).child(ac_overlay))
        .child(splitter)
        .child(border().grid_row(2).max_height(150.0).child(cmd_bar))
        .child(border().grid_row(3).child(layout_bar))
        .into()
}

/// Builds the full Shadow CAD Studio shell (`RibbonTitleBar`, Classic Menu Bar, `FerroRibbon`,
/// Document Bar, `FerroDock` workspace, `RibbonStatusBar`, and modal overlay host).
pub fn build_studio_shell(state: Rc<StudioAppState>, app: &Ref<Application>) -> Element {
    let ribbon_chrome = build_native_ribbon_chrome(Rc::clone(&state));
    *state.ribbon_control.borrow_mut() = Some(ribbon_chrome.ribbon.clone());
    *state.title_bar_control.borrow_mut() = Some(ribbon_chrome.title_bar_ctrl.clone());
    let menubar = build_classic_menubar(Rc::clone(&state));
    let doc_tabs = build_document_tabs(Rc::clone(&state));

    // Construct a fresh CAD center area per FerroDock Document template request so layout
    // rebuilds, dock-side switches, split drawings, and floating/redocking never reparent an
    // attached Grid and every open drawing renders independently.
    let s_center = Rc::clone(&state);
    let make_center: Rc<dyn Fn(Option<String>) -> Element> = Rc::new(move |doc_id| {
        let vp_ctrl = CadViewportControl::with_state_and_doc(Rc::clone(&s_center), doc_id);
        *s_center.viewport_control.borrow_mut() = Some(vp_ctrl.clone());
        build_center_area(Rc::clone(&s_center), vp_ctrl)
    });
    register_dock_templates(app, Rc::clone(&state), make_center);

    let initial_palette = state.controller.borrow().active_palette;
    let initial_agent = state.agent_dock_open.get_untracked();
    let dock_host = StudioDockHost::new(Rc::clone(&state), initial_palette, initial_agent);
    let dock_ctrl = dock_host.dock_control.clone();
    *state.dock_host.borrow_mut() = Some(dock_host);

    let workspace = border().with(move |b| {
        b.set_child(Some(dock_ctrl.clone().upcast()));
    });

    let status_bar = build_status_bar(Rc::clone(&state));
    let modal_overlay = build_modal_overlay(Rc::clone(&state));

    // Authentic Shadow Studio vertical shell:
    // Row 0: RibbonTitleBar | Row 1: Classic MenuBar (MENUBAR=1) | Row 2: FerroRibbon |
    // Row 3: Document Bar | Row 4: Native FerroDock Workspace (*) | Row 5: RibbonStatusBar
    let main_layout = border()
        .background(Some(brush_bg_root()))
        .child(
            grid()
                .row_definitions("Auto,Auto,Auto,Auto,*,Auto")
                .child(border().grid_row(0).child(ribbon_chrome.title_bar))
                .child(border().grid_row(1).child(menubar))
                .child(border().grid_row(2).child(ribbon_chrome.ribbon_element))
                .child(border().grid_row(3).child(doc_tabs))
                .child(border().grid_row(4).child(workspace))
                .child(border().grid_row(5).child(status_bar)),
        );

    grid().child(main_layout).child(modal_overlay).into()
}

/// Wires global CAD keyboard shortcuts, modal Escape tunneling, and Type-Anywhere command capture
/// on any `TopLevel` (desktop `Window` or browser single-view `TopLevel`).
pub fn wire_global_shortcuts(top_level: &Ref<TopLevel>, state: Rc<StudioAppState>) {
    // Tunnel Escape so an open modal ALWAYS dismisses even when a TextBox inside it has focus.
    let s_esc = Rc::clone(&state);
    let _ = top_level.add_handler_with(
        InputElement::key_down_event(),
        move |_, e| {
            if e.key == Key::Escape && s_esc.modal.get_untracked() != StudioModal::None {
                s_esc.modal.set(StudioModal::None);
                e.set_handled(true);
            }
        },
        RoutingStrategies::TUNNEL,
        false,
    );

    let s = Rc::clone(&state);
    let tl_ref = top_level.clone();
    let _ = top_level.add_handler(InputElement::key_down_event(), move |_, e| {
        if e.handled() {
            return;
        }
        // Block background CAD shortcuts while a modal dialog is open.
        if s.modal.get_untracked() != StudioModal::None {
            return;
        }
        let typing_in_text_box = tl_ref
            .focus_manager()
            .get_focused_element()
            .is_some_and(|el| {
                if el.cast::<TextBox>().is_some()
                    || el.cast::<ferroui_controls::ComboBox>().is_some()
                {
                    return true;
                }
                let mut cur = el.cast::<Visual>().and_then(|v| v.visual_parent());
                while let Some(v) = cur {
                    if v.cast::<TextBox>().is_some()
                        || v.cast::<ferroui_controls::ComboBox>().is_some()
                    {
                        return true;
                    }
                    cur = v.visual_parent();
                }
                false
            });

        let mods = e.key_modifiers;
        let ctrl = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
        let shift = mods.contains(KeyModifiers::SHIFT);
        let alt = mods.contains(KeyModifiers::ALT);

        // Alt+Q always focuses TitleBar Search even when Ribbon is hidden in Clean Screen mode.
        if alt
            && !ctrl
            && !shift
            && e.key == Key::Q
            && let Some(tb) = s.title_bar_control.borrow().clone()
            && let Some(sb) = tb.search_box()
        {
            let _ = sb.focus();
            e.set_handled(true);
            return;
        }

        match (ctrl, shift, e.key) {
            (true, false, Key::K) => {
                s.modal.set(StudioModal::CommandSearch);
                e.set_handled(true);
            }
            (true, false, Key::O) => {
                s.open_file_native();
                e.set_handled(true);
            }
            (true, false, Key::S) => {
                s.save_active_direct();
                e.set_handled(true);
            }
            (true, true, Key::S) => {
                s.save_file_as_native(None);
                e.set_handled(true);
            }
            (true, false, Key::N) => {
                s.controller.borrow_mut().new_blank_document();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::W) => {
                let idx = s.controller.borrow().active_doc_index;
                s.controller.borrow_mut().close_document(idx);
                s.refresh();
                e.set_handled(true);
            }
            (true, true, Key::W) => {
                let mut c = s.controller.borrow_mut();
                c.aids.selection_cycling = !c.aids.selection_cycling;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::Z) if !typing_in_text_box => {
                s.execute_command("UNDO");
                e.set_handled(true);
            }
            (true, true, Key::Z) | (true, false, Key::Y) if !typing_in_text_box => {
                s.execute_command("REDO");
                e.set_handled(true);
            }
            (true, false, Key::A) if !typing_in_text_box => {
                s.execute_command("SELECTALL");
                e.set_handled(true);
            }
            (true, true, Key::A) => {
                s.toggle_agent_dock();
                e.set_handled(true);
            }
            (true, false, Key::D0) => {
                s.controller.borrow_mut().toggle_clean_screen();
                s.sync_dock_layout();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::D1) => {
                s.controller.borrow_mut().open_palette(PaletteId::Properties);
                s.sync_dock_active_palette();
                s.refresh();
                e.set_handled(true);
            }
            (true, true, Key::P) => {
                s.quick_props_enabled.update(|v| *v = !*v);
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::D9) => {
                let mut c = s.controller.borrow_mut();
                c.command_line_visible = !c.command_line_visible;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (true, true, Key::H) => {
                let mut c = s.controller.borrow_mut();
                c.palette_open = !c.palette_open;
                drop(c);
                s.sync_dock_layout();
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::F2) => {
                s.modal.set(StudioModal::CommandTextWindow);
                e.set_handled(true);
            }
            (false, false, Key::F1) => {
                s.modal.set(StudioModal::Help);
                e.set_handled(true);
            }
            (false, false, Key::F2) => {
                s.cmd_history_open.update(|v| *v = !*v);
                e.set_handled(true);
            }
            (false, false, Key::F3) => {
                let mut c = s.controller.borrow_mut();
                c.aids.osnap = !c.aids.osnap;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F7) => {
                let mut c = s.controller.borrow_mut();
                c.aids.grid = !c.aids.grid;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F8) => {
                let mut c = s.controller.borrow_mut();
                c.aids.ortho = !c.aids.ortho;
                if c.aids.ortho {
                    c.aids.polar = false;
                }
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F9) => {
                let mut c = s.controller.borrow_mut();
                c.aids.snap = !c.aids.snap;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F10) => {
                let mut c = s.controller.borrow_mut();
                c.aids.polar = !c.aids.polar;
                if c.aids.polar {
                    c.aids.ortho = false;
                }
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F11) => {
                let mut c = s.controller.borrow_mut();
                c.aids.otrack = !c.aids.otrack;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (false, false, Key::F12) => {
                let mut c = s.controller.borrow_mut();
                c.aids.dynamic_input = !c.aids.dynamic_input;
                drop(c);
                s.refresh();
                e.set_handled(true);
            }
            (true, false, Key::C) if !typing_in_text_box => {
                s.execute_command("COPYCLIP");
                e.set_handled(true);
            }
            (true, true, Key::C) if !typing_in_text_box => {
                s.execute_command("COPYBASE");
                e.set_handled(true);
            }
            (true, false, Key::X) if !typing_in_text_box => {
                s.execute_command("CUTCLIP");
                e.set_handled(true);
            }
            (true, false, Key::V) if !typing_in_text_box => {
                s.execute_command("PASTECLIP");
                e.set_handled(true);
            }
            (false, false, Key::Escape) if !typing_in_text_box => {
                s.cmd_input.set(String::new());
                s.cmd_ac_index.set(0);
                s.cmd_ac_navigated.set(false);
                {
                    let mut c = s.controller.borrow_mut();
                    c.cancel_tool();
                    c.log_info("*Cancel*");
                }
                s.refresh();
                e.set_handled(true);
            }
            _ => {
                // Window-level Type-Anywhere CAD Command & Coordinate Capture when no TextBox has focus
                if !typing_in_text_box
                    && !ctrl
                    && !alt
                    && crate::state::handle_type_anywhere_key(&s, e.key, shift)
                {
                    e.set_handled(true);
                }
            }
        }
    });
}
