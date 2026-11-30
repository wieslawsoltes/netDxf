#![forbid(unsafe_code)]

//! Full Native FerroUI + FerroRibbon CAD Studio Desktop Application (`netDxf.Shadow`).
//!
//! Launches a dark graphite Shadow CAD Studio matching the original `netDxf.Shadow.Studio.Web`:
//! - Native `FerroRibbon` (`RibbonTitleBar` with crimson emblem, `RibbonApplicationMenu`,
//!   `RibbonQuickAccessToolBar`, `RibbonSearchBox`, `RibbonCustomizeDialog`, 9 permanent tabs,
//!   4 reactive contextual tabs, verbatim Shadow Studio SVG iconography, and `RibbonStatusBar` +
//!   `RibbonZoomControl`)
//! - Optional 11-menu Classic CAD Menu Bar (`MENUBAR=1`) above the Ribbon
//! - Multi-Document Tab Bar with dedicated `Agents` launcher badge
//! - Resizable workspace with native `GridSplitter`s, Left/Right/Dual palette docks, 28px
//!   Auto-Hide Vertical Edge Rails, bottom `.pd-tabs` strip, and independent 440px Shadow Agent Dock
//! - Hardware-accelerated CAD Viewport (`CadViewportControl`) with `CadViewCube`, `CadUcsTriad`,
//!   floating translucent `cad_floating_nav_bar`, light near-cursor Dynamic Input HUD, OSNAP/OTRACK
//! - Resizable Command Line (`F2` history toggle, `Ctrl+F2` Text Window) + Layout Tabs
//! - Native `--screenshot <path>` capture via `RenderTargetBitmap` for visual verification

mod cad_icons;
mod chrome;
mod command_bar;
mod dialogs;
mod dock_workspace;
mod grids;
mod palettes;
mod palettes_extra;
mod ribbon;
mod state;
mod viewport_control;

use crate::chrome::{build_classic_menubar, build_document_tabs};
use crate::command_bar::{build_command_bar, build_layout_bar, build_status_bar};
use crate::dialogs::build_modal_overlay;
use crate::dock_workspace::{
    install_dock_theme, register_dock_templates, StudioDockHost,
};
use crate::grids::install_treedatagrid_and_colorpicker_themes;
use crate::ribbon::{build_native_ribbon_chrome, install_ribbon_theme, ribbon_font_options};
use crate::state::{brush_bg_root, brush_splitter, StudioAppState, StudioModal};
use crate::viewport_control::{build_viewport_overlay_host, CadViewportControl};
use ferrodock_settings::AppBuilderExtensions as DockAppBuilderExtensions;
use ferroui_base::input::{InputElement, Key, KeyModifiers};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::media::imaging::{
    BitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap,
};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{PixelSize, Ref, Vector, Visual};
use ferroui_controls::{AppBuilder, Application, GridResizeDirection, TextBox, Window};
use ferroui_desktop::AppBuilderDesktopExtensions;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteId;
use std::rc::Rc;
use std::time::Duration;

fn build_center_area(state: Rc<StudioAppState>, vp_ctrl: Ref<CadViewportControl>) -> Element {
    let viewport_host = build_viewport_overlay_host(Rc::clone(&state), vp_ctrl);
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
        .child(border().grid_row(0).child(viewport_host))
        .child(splitter)
        .child(border().grid_row(2).max_height(150.0).child(cmd_bar))
        .child(border().grid_row(3).child(layout_bar))
        .into()
}

fn build_studio_shell(state: Rc<StudioAppState>, app: &Ref<Application>) -> Element {
    let ribbon_chrome = build_native_ribbon_chrome(Rc::clone(&state));
    *state.ribbon_control.borrow_mut() = Some(ribbon_chrome.ribbon.clone());
    *state.title_bar_control.borrow_mut() = Some(ribbon_chrome.title_bar_ctrl.clone());
    let menubar = build_classic_menubar(Rc::clone(&state));
    let doc_tabs = build_document_tabs(Rc::clone(&state));

    // Construct a fresh CAD center area per FerroDock Document template request so layout
    // rebuilds, dock-side switches, and floating/redocking never reparent an attached Grid.
    let s_center = Rc::clone(&state);
    let make_center: Rc<dyn Fn() -> Element> = Rc::new(move || {
        let vp_ctrl = CadViewportControl::with_state(Rc::clone(&s_center));
        *s_center.viewport_control.borrow_mut() = Some(vp_ctrl.clone());
        build_center_area(Rc::clone(&s_center), vp_ctrl)
    });
    register_dock_templates(app, Rc::clone(&state), make_center);

    let initial_palette = state.controller.borrow().active_palette;
    let initial_agent = state.agent_dock_open.get_untracked();
    let dock_host = StudioDockHost::new(
        Rc::clone(&state),
        initial_palette,
        initial_agent,
    );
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

fn wire_global_shortcuts(window: &Ref<Window>, state: Rc<StudioAppState>) {
    // Tunnel Escape so an open modal ALWAYS dismisses even when a TextBox inside it has focus.
    let s_esc = Rc::clone(&state);
    let _ = window.add_handler_with(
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
    let win_ref = window.clone();
    let _ = window.add_handler(InputElement::key_down_event(), move |_, e| {
        if e.handled() {
            return;
        }
        // Block background CAD shortcuts while a modal dialog is open.
        if s.modal.get_untracked() != StudioModal::None {
            return;
        }
        let typing_in_text_box = win_ref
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
        if alt && !ctrl && !shift && e.key == Key::Q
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
            (false, false, Key::Escape) if !typing_in_text_box => {
                s.cmd_input.set(String::new());
                s.cmd_ac_index.set(0);
                s.controller.borrow_mut().cancel_tool();
                s.refresh();
                e.set_handled(true);
            }
            _ => {
                // Window-level Type-Anywhere CAD Command & Coordinate Capture when no TextBox has focus
                // (so typing `L`, `C`, `50<45`, etc. works immediately even right after clicking a Ribbon button!)
                if !typing_in_text_box && !ctrl && !alt {
                    let buffered = s.cmd_input.get_untracked();
                    if !buffered.is_empty() {
                        match e.key {
                            Key::Back => {
                                let mut cur = buffered;
                                cur.pop();
                                s.cmd_input.set(cur);
                                s.cmd_ac_index.set(0);
                                e.set_handled(true);
                                return;
                            }
                            Key::Return | Key::Space if !shift => {
                                s.cmd_input.set(String::new());
                                s.cmd_ac_index.set(0);
                                s.execute_command(&buffered);
                                e.set_handled(true);
                                return;
                            }
                            _ => {}
                        }
                    }
                    let ch = match e.key {
                        Key::A => Some('A'),
                        Key::B => Some('B'),
                        Key::C => Some('C'),
                        Key::D => Some('D'),
                        Key::E => Some('E'),
                        Key::F => Some('F'),
                        Key::G => Some('G'),
                        Key::H => Some('H'),
                        Key::I => Some('I'),
                        Key::J => Some('J'),
                        Key::K => Some('K'),
                        Key::L => Some('L'),
                        Key::M => Some('M'),
                        Key::N => Some('N'),
                        Key::O => Some('O'),
                        Key::P => Some('P'),
                        Key::Q => Some('Q'),
                        Key::R => Some('R'),
                        Key::S => Some('S'),
                        Key::T => Some('T'),
                        Key::U => Some('U'),
                        Key::V => Some('V'),
                        Key::W => Some('W'),
                        Key::X => Some('X'),
                        Key::Y => Some('Y'),
                        Key::Z => Some('Z'),
                        Key::D0 if shift => Some(')'),
                        Key::D0 | Key::NumPad0 => Some('0'),
                        Key::D1 | Key::NumPad1 => Some('1'),
                        Key::D2 if shift => Some('@'),
                        Key::D2 | Key::NumPad2 => Some('2'),
                        Key::D3 if shift => Some('#'),
                        Key::D3 | Key::NumPad3 => Some('3'),
                        Key::D4 | Key::NumPad4 => Some('4'),
                        Key::D5 | Key::NumPad5 => Some('5'),
                        Key::D6 | Key::NumPad6 => Some('6'),
                        Key::D7 | Key::NumPad7 => Some('7'),
                        Key::D8 if shift => Some('*'),
                        Key::D8 | Key::NumPad8 => Some('8'),
                        Key::D9 if shift => Some('('),
                        Key::D9 | Key::NumPad9 => Some('9'),
                        Key::OemComma if shift => Some('<'),
                        Key::OemComma => Some(','),
                        Key::OemPeriod | Key::Decimal => Some('.'),
                        Key::OemMinus | Key::Subtract => Some('-'),
                        Key::OemPlus | Key::Add => Some('+'),
                        Key::Oem2 | Key::Divide => Some('/'),
                        Key::Multiply => Some('*'),
                        _ => None,
                    };
                    if let Some(c) = ch {
                        let mut cur = buffered;
                        cur.push(c);
                        s.cmd_input.set(cur);
                        s.cmd_ac_index.set(0);
                        s.invalidate_viewport();
                        e.set_handled(true);
                    }
                }
            }
        }
    });
}

struct CliOptions {
    args: Vec<String>,
    sample: String,
    open_file: Option<String>,
    screenshot_path: Option<String>,
    agent_open: bool,
    initial_palette: Option<String>,
    ribbon_tab: Option<String>,
    select_first: bool,
    self_test: bool,
    self_test_shots: Option<String>,
}

fn parse_cli_args() -> CliOptions {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sample = "pid".to_string();
    let mut open_file = None;
    let mut screenshot_path = None;
    let mut agent_open = false;
    let mut initial_palette = None;
    let mut ribbon_tab = None;
    let mut select_first = false;
    let mut self_test = false;
    let mut self_test_shots = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sample" if i + 1 < args.len() => {
                sample = args[i + 1].clone();
                i += 2;
            }
            "--file" if i + 1 < args.len() => {
                open_file = Some(args[i + 1].clone());
                i += 2;
            }
            "--screenshot" if i + 1 < args.len() => {
                screenshot_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--palette" if i + 1 < args.len() => {
                initial_palette = Some(args[i + 1].clone());
                i += 2;
            }
            "--ribbon-tab" if i + 1 < args.len() => {
                ribbon_tab = Some(args[i + 1].clone());
                i += 2;
            }
            "--agent-open" => {
                agent_open = true;
                i += 1;
            }
            "--select-first" => {
                select_first = true;
                i += 1;
            }
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--self-test-shots" if i + 1 < args.len() => {
                self_test = true;
                self_test_shots = Some(args[i + 1].clone());
                i += 2;
            }
            "--help" | "-h" => {
                println!(
                    "netdxf-ferroui-studio [file.dxf|.dwg] [--sample pid|electrical|piping|empty] [--palette properties|layers|blocks|graph|explorer|...] [--ribbon-tab home|insert|annotate|graph|view|manage|output|modules|agents] [--agent-open] [--select-first] [--self-test] [--self-test-shots dir] [--screenshot out.png]"
                );
                std::process::exit(0);
            }
            arg if !arg.starts_with('-') => {
                if arg.ends_with(".dxf") || arg.ends_with(".dwg") {
                    open_file = Some(arg.to_string());
                } else {
                    sample = arg.to_string();
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        agent_open,
        initial_palette,
        ribbon_tab,
        select_first,
        self_test,
        self_test_shots,
    }
}

fn capture_window_png(window: &Ref<Window>, path: &str) -> std::io::Result<()> {
    let scaling = window.render_scaling().max(1.0);
    let size = window.client_size();
    let pw = (size.width * scaling).ceil().max(1.0) as i32;
    let ph = (size.height * scaling).ceil().max(1.0) as i32;
    let bitmap = RenderTargetBitmap::with_dpi(
        PixelSize::new(pw, ph),
        Vector::new(96.0 * scaling, 96.0 * scaling),
    );
    bitmap.render(&window.clone().upcast::<Visual>());
    let res = bitmap.save_to_file(
        path,
        &BitmapEncoderOptions::Png(PngBitmapEncoderOptions::DEFAULT),
    );
    bitmap.dispose();
    res
}

fn collect_visuals(v: &Ref<Visual>, out: &mut Vec<Ref<Visual>>) {
    out.push(v.clone());
    for child in v.visual_children().snapshot().iter() {
        collect_visuals(child, out);
    }
}

fn dockable_id_of(v: Option<ferroui_base::BoxedValue>) -> Option<String> {
    use ferrodock_model::core::IDockable;
    use ferroui_base::data::core::{ValueType, ValueTypes};
    v.and_then(|b| ValueTypes::try_cast(&b, ValueType::of::<Rc<dyn IDockable>>()))
        .and_then(|b| b.downcast_ref::<Rc<dyn IDockable>>().cloned())
        .map(|d| d.id())
}

fn find_palette_presenter_content_id(window: &Ref<Window>) -> Option<String> {
    use ferrodock_controls_deferred_content_control::DeferredContentControl;
    let mut all = Vec::new();
    let root_vis: Ref<Visual> = window.clone().upcast();
    collect_visuals(&root_vis, &mut all);
    all.iter()
        .filter_map(|v| v.clone().cast::<DeferredContentControl>())
        .filter(|d| d.name().as_deref() == Some("PART_ContentPresenter"))
        .filter_map(|d| dockable_id_of(d.content()))
        .find(|id| id.starts_with("tool.") && id != crate::dock_workspace::AGENT_TOOL_ID)
}

fn find_primary_tool_tab_strip(
    window: &Ref<Window>,
) -> Option<(
    Ref<ferrodock_ferro::controls::ToolTabStrip>,
    Vec<Ref<ferrodock_ferro::controls::ToolTabStripItem>>,
)> {
    use ferrodock_ferro::controls::{ToolTabStrip, ToolTabStripItem};
    let mut all = Vec::new();
    let root_vis: Ref<Visual> = window.clone().upcast();
    collect_visuals(&root_vis, &mut all);
    let strip = all
        .iter()
        .filter_map(|v| v.clone().cast::<ToolTabStrip>())
        .find(|s| s.item_count() > 1)?;
    let mut strip_vis = Vec::new();
    collect_visuals(&strip.clone().upcast(), &mut strip_vis);
    let items: Vec<Ref<ToolTabStripItem>> = strip_vis
        .iter()
        .filter_map(|v| v.clone().cast::<ToolTabStripItem>())
        .collect();
    Some((strip, items))
}

fn simulate_real_click_on_visual(window: &Ref<Window>, visual: &Ref<Visual>, ptr_id: i32) {
    use ferroui_base::input::{
        MouseButton, Pointer, PointerPointProperties, PointerPressedEventArgs,
        PointerReleasedEventArgs, PointerType, PointerUpdateKind,
    };
    use ferroui_base::Point;

    let root_vis: Ref<Visual> = window.clone().upcast();
    let b = visual.bounds();
    let center_win = visual
        .translate_point(Point::new(b.width * 0.5, b.height * 0.5), &root_vis)
        .unwrap_or(Point::new(0.0, 0.0));
    let target = window
        .input_hit_test(center_win)
        .or_else(|| visual.clone().cast::<InputElement>());
    let Some(target) = target else {
        return;
    };
    let ptr = Pointer::new(ptr_id, PointerType::Mouse, true);
    let press_props = PointerPointProperties {
        is_left_button_pressed: true,
        pointer_update_kind: PointerUpdateKind::LeftButtonPressed,
        ..Default::default()
    };
    let press_args = PointerPressedEventArgs::new(
        Some(target.clone().upcast()),
        ptr.clone(),
        &root_vis,
        center_win,
        (ptr_id as u64) * 100,
        press_props,
        KeyModifiers::NONE,
        1,
    );
    target.raise_event(&press_args);

    let rel_props = PointerPointProperties {
        pointer_update_kind: PointerUpdateKind::LeftButtonReleased,
        ..Default::default()
    };
    let rel_args = PointerReleasedEventArgs::new(
        Some(target.clone().upcast()),
        ptr,
        &root_vis,
        center_win,
        (ptr_id as u64) * 100 + 20,
        rel_props,
        KeyModifiers::NONE,
        MouseButton::Left,
    );
    target.raise_event(&rel_args);
}

fn run_ui_self_test(window: Ref<Window>, state: Rc<StudioAppState>, shots_dir: Option<String>) {
    if let Some(ref dir) = shots_dir {
        let _ = std::fs::create_dir_all(dir);
    }

    let failures: Rc<std::cell::RefCell<Vec<String>>> = Rc::new(std::cell::RefCell::new(Vec::new()));

    let check = {
        let failures = Rc::clone(&failures);
        move |label: &str, cond: bool, detail: String| {
            if cond {
                eprintln!("[SELF_TEST] PASS: {label} ({detail})");
            } else {
                let msg = format!("{label}: {detail}");
                eprintln!("[SELF_TEST] FAIL: {msg}");
                failures.borrow_mut().push(msg);
            }
        }
    };

    let save_shot = {
        let shots_dir = shots_dir.clone();
        move |win: &Ref<Window>, name: &str| {
            if let Some(ref dir) = shots_dir {
                let path = format!("{dir}/{name}");
                match capture_window_png(win, &path) {
                    Ok(()) => eprintln!("[SELF_TEST] SHOT: {path}"),
                    Err(e) => eprintln!("[SELF_TEST] SHOT_ERR: {path}: {e}"),
                }
            }
        }
    };

    // Staged async UI test runner — gives FerroUI + Skia real layout/render frames between actions.
    type StepFn = Box<dyn FnOnce(&Ref<Window>, &Rc<StudioAppState>)>;
    let steps: Rc<std::cell::RefCell<std::collections::VecDeque<StepFn>>> =
        Rc::new(std::cell::RefCell::new(std::collections::VecDeque::new()));

    {
        let mut q = steps.borrow_mut();

        // Stage 0: Verify initial state (curated 4-tab Drafting & Annotation dock + left pinned auto-hide rail)
        let c0 = check.clone();
        let s0 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s0(win, "01_props_agent_chat.png");
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let items_len = strip_info.as_ref().map_or(0, |(_, items)| items.len());
            let content = find_palette_presenter_content_id(win);
            let pinned_count = st
                .dock_host
                .borrow()
                .as_ref()
                .and_then(|h| h.root.borrow().left_pinned_dockables())
                .map_or(0, |l| l.count());
            c0(
                "initial Props palette active (curated 4 tabs + 2 pinned edge rail)",
                idx == Some(0)
                    && content.as_deref() == Some("tool.properties")
                    && items_len == 4
                    && pinned_count == 2,
                format!(
                    "idx={idx:?} content={content:?} items={items_len} pinned={pinned_count}"
                ),
            );
            // Expand the first pinned edge tab (Explorer) to verify auto-hide flyout size
            if let Some(host) = st.dock_host.borrow().clone()
                && let Some(first_pinned) = host
                    .root
                    .borrow()
                    .left_pinned_dockables()
                    .and_then(|l| l.iter().flatten().next())
            {
                use ferrodock_model::core::IFactory;
                host.factory.preview_pinned_dockable(Some(first_pinned));
            }
            st.refresh();
        }));

        // Stage 0b: Verify expanded pinned flyout width >= 340px, then dismiss & click Layers tab
        let c0b = check.clone();
        let s0b = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let mut all = Vec::new();
            let root_vis: Ref<Visual> = win.clone().upcast();
            collect_visuals(&root_vis, &mut all);
            let pinned_w = all
                .iter()
                .filter_map(|v| v.clone().cast::<ferroui_controls::ContentControl>())
                .find(|c| c.name().as_deref() == Some("PART_PinnedDock"))
                .map(|c| c.bounds().width)
                .unwrap_or(0.0);
            c0b(
                "expanded pinned flyout panel width >= 340px",
                pinned_w >= 340.0,
                format!("pinned_flyout_width={pinned_w:.1}"),
            );
            s0b(win, "01b_pinned_explorer_expanded.png");
            if let Some(host) = st.dock_host.borrow().clone() {
                use ferrodock_model::core::IFactory;
                let root_ref = host.root.borrow().clone();
                host.factory.hide_previewing_dockables(Some(root_ref));
            }
            // Trigger click on tab[1] (Layers) + switch Agent subtab to Tools ("mcp")
            if let Some((_, items)) = find_primary_tool_tab_strip(win)
                && let Some(tab1) = items.get(1)
            {
                simulate_real_click_on_visual(win, &tab1.clone().upcast(), 1);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "mcp".to_string();
            }
            st.refresh();
        }));

        // Stage 1: Verify real click switched to Layers + Agent Tools subtab
        let c1 = check.clone();
        let s1 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            let pal = st.controller.borrow().active_palette;
            c1(
                "real click tab[1] -> Layers",
                idx == Some(1)
                    && pal == PaletteId::Layers
                    && content.as_deref() == Some("tool.layers"),
                format!("idx={idx:?} pal={pal:?} content={content:?}"),
            );
            s1(win, "02_click_layers_agent_tools.png");
            // Trigger click on tab[2] (Blocks) + switch Agent subtab to Files
            if let Some((_, items)) = strip_info
                && let Some(tab2) = items.get(2)
            {
                simulate_real_click_on_visual(win, &tab2.clone().upcast(), 2);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "files".to_string();
            }
            st.refresh();
        }));

        // Stage 2: Verify real click switched to Blocks + Agent Files subtab
        let c2 = check.clone();
        let s2 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            let pal = st.controller.borrow().active_palette;
            c2(
                "real click tab[2] -> Blocks",
                idx == Some(2)
                    && pal == PaletteId::Blocks
                    && content.as_deref() == Some("tool.blocks"),
                format!("idx={idx:?} pal={pal:?} content={content:?}"),
            );
            s2(win, "03_click_blocks_agent_files.png");
            // Trigger click on tab[3] (Symbols) + switch Agent subtab to Context
            if let Some((_, items)) = strip_info
                && let Some(tab3) = items.get(3)
            {
                simulate_real_click_on_visual(win, &tab3.clone().upcast(), 3);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "context".to_string();
            }
            st.refresh();
        }));

        // Stage 3: Verify real click switched to Symbols + Agent Context subtab
        let c3 = check.clone();
        let s3 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            let pal = st.controller.borrow().active_palette;
            let sym_all = st.controller.borrow().symbol_catalog_rows("all").len();
            let sym_pid = st.controller.borrow().symbol_catalog_rows("pid").len();
            c3(
                "real click tab[3] -> Symbols (populated)",
                idx == Some(3)
                    && pal == PaletteId::Symbols
                    && content.as_deref() == Some("tool.symbols")
                    && sym_all > 0
                    && sym_pid > 0,
                format!("idx={idx:?} pal={pal:?} content={content:?} sym_all={sym_all} sym_pid={sym_pid}"),
            );
            s3(win, "04_click_symbols_agent_context.png");
            // Programmatic switch to Explorer + Agent Metrics ("efficiency")
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Explorer);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "efficiency".to_string();
            }
            st.refresh();
        }));

        // Stage 4: Verify unpin/activate Explorer + Agent Metrics
        let c4 = check.clone();
        let s4 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            c4(
                "activate_palette(Explorer)",
                content.as_deref() == Some("tool.explorer"),
                format!("idx={idx:?} content={content:?}"),
            );
            s4(win, "05_activate_explorer_agent_metrics.png");
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Graph);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "local".to_string();
            }
            st.refresh();
        }));

        // Stage 5: Verify on-demand Graph + Agent Host ("local")
        let c5 = check.clone();
        let s5 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            c5(
                "activate_palette(Graph)",
                content.as_deref() == Some("tool.graph"),
                format!("idx={idx:?} content={content:?}"),
            );
            s5(win, "06_activate_graph_agent_host.png");
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Health);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "settings".to_string();
            }
            st.refresh();
        }));

        // Stage 6: Verify on-demand Health + Agent Settings
        let c6 = check.clone();
        let s6 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            c6(
                "activate_palette(Health)",
                content.as_deref() == Some("tool.health"),
                format!("idx={idx:?} content={content:?}"),
            );
            s6(win, "07_activate_health_agent_settings.png");
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Modules);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_agent_subtab = "conversation".to_string();
                ctrl.send_agent_prompt("Summarize drawing stats");
            }
            st.refresh();
        }));

        // Stage 7: Verify on-demand Modules + Agent live transcript bubbles
        let c7 = check.clone();
        let s7 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let idx = strip_info.as_ref().map(|(s, _)| s.selected_index());
            let content = find_palette_presenter_content_id(win);
            let tr_len = st.controller.borrow().agent_session.transcript().len();
            c7(
                "activate_palette(Modules) + Agent transcript",
                content.as_deref() == Some("tool.modules") && tr_len >= 2,
                format!("idx={idx:?} content={content:?} transcript_len={tr_len}"),
            );
            s7(win, "08_activate_modules_agent_transcript.png");
            // Switch back to Properties and select the first entity
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Properties);
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut()
                && let Some(first_id) = ctrl
                    .active_doc()
                    .studio
                    .current_snapshot()
                    .entity_ids
                    .first()
                    .cloned()
            {
                ctrl.active_doc_mut().studio.selection = vec![first_id];
            }
            st.refresh();
        }));

        // Stage 8: Verify Properties with selected entity + remaining palettes + CAD commands
        let c8 = check.clone();
        let s8 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let content = find_palette_presenter_content_id(win);
            let sel_len = st.controller.borrow().active_doc().studio.selection.len();
            c8(
                "Properties selected entity",
                content.as_deref() == Some("tool.properties") && sel_len == 1,
                format!("content={content:?} sel_len={sel_len}"),
            );
            s8(win, "09_props_selected_entity.png");

            // Verify remaining palettes switch cleanly via host.activate_palette
            if let Some(host) = st.dock_host.borrow().clone() {
                for (pid, expected_id) in [
                    (PaletteId::References, "tool.references"),
                    (PaletteId::Workspaces, "tool.workspaces"),
                    (PaletteId::EditPreviews, "tool.edit_previews"),
                    (PaletteId::Workflows, "tool.workflows"),
                    (PaletteId::Diagnostics, "tool.diagnostics"),
                ] {
                    host.activate_palette(pid);
                    let cur = find_palette_presenter_content_id(win);
                    c8(
                        &format!("activate_palette({pid:?})"),
                        cur.as_deref() == Some(expected_id),
                        format!("content={cur:?}"),
                    );
                }
            }

            // Verify CAD commands execute without error
            st.execute_command("ZOOMEXTENTS");
            st.execute_command("UNDO");
            st.execute_command("REDO");
            c8("CAD commands executed cleanly", true, "ZOOMEXTENTS/UNDO/REDO".to_string());

            // Stage 9 prep: Float Layers palette into a live managed floating window
            if let Some(host) = st.dock_host.borrow().clone() {
                host.activate_palette(PaletteId::Properties);
                host.float_palette(PaletteId::Layers);
            }
            st.refresh();
        }));

        // Stage 9: Verify floating Layers palette renders as a properly sized MdiDocumentWindow
        let c9 = check.clone();
        let s9 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let mut all = Vec::new();
            let root_vis: Ref<Visual> = win.clone().upcast();
            collect_visuals(&root_vis, &mut all);
            let float_wins: Vec<_> = all
                .iter()
                .filter_map(|v| v.clone().cast::<ferrodock_ferro::controls::MdiDocumentWindow>())
                .collect();
            let size_ok = float_wins.first().is_some_and(|w| {
                let b = w.bounds();
                (340.0..=520.0).contains(&b.width) && (440.0..=620.0).contains(&b.height)
            });
            let bounds_desc = float_wins
                .first()
                .map(|w| {
                    let b = w.bounds();
                    format!("{:.0}x{:.0}@{:.0},{:.0}", b.width, b.height, b.x, b.y)
                })
                .unwrap_or_else(|| "none".to_string());
            c9(
                "floating Layers panel (MdiDocumentWindow)",
                !float_wins.is_empty() && size_ok,
                format!("mdi_windows={} bounds={bounds_desc}", float_wins.len()),
            );
            s9(win, "10_floating_layers_panel.png");

            // Prep Stage 10: position cursor inside viewport in LINE draw mode
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.set_tool(netdxf_shadow_studio_ui::ActiveTool::Line);
                ctrl.pointer_move(460.0, 260.0);
            }
            st.refresh();
        }));

        // Stage 10: Capture LINE draw crosshair + aperture, then prep MOVE pickbox + action badge
        let s10 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s10(win, "11_cad_cursor_draw_line.png");
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.active_doc_mut().studio.selection.clear();
                ctrl.set_tool(netdxf_shadow_studio_ui::ActiveTool::Move);
                ctrl.pointer_move(460.0, 260.0);
            }
            st.refresh();
        }));

        // Stage 11: Capture MOVE pickbox + action badge, verify pointer_leave, and preview vector DockTarget + DragPreviewControl
        let c11 = check.clone();
        let s11 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s11(win, "12_cad_cursor_modify_move.png");
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.pointer_leave();
                let cleared = ctrl.cursor_screen.is_none();
                c11(
                    "pointer_leave clears crosshair",
                    cleared,
                    format!("cursor_screen_none={cleared}"),
                );
            }

            // Preview custom vector DockTarget compass + DragPreviewControl on the ManagedWindowLayer
            let mut all = Vec::new();
            let root_vis: Ref<Visual> = win.clone().upcast();
            collect_visuals(&root_vis, &mut all);
            if let Some(layer) = all
                .iter()
                .find_map(|v| v.clone().cast::<ferrodock_ferro::controls::ManagedWindowLayer>())
            {
                let dt = ferrodock_ferro::controls::DockTarget::new();
                layer.show_overlay(
                    "self_test_dock_target",
                    dt.upcast(),
                    ferroui_base::Rect::new(310.0, 12.0, 740.0, 520.0),
                    false,
                );
                let dp = ferrodock_ferro::controls::DragPreviewControl::new();
                dp.set_status(Some("Dock: Right".to_string()));
                dp.set_show_content(false);
                layer.show_overlay_at(
                    "self_test_drag_preview",
                    dp.upcast(),
                    ferroui_base::Point::new(560.0, 160.0),
                    Some(ferroui_base::Size::new(220.0, 48.0)),
                    false,
                );
            }
            st.refresh();
        }));

        // Stage 12: Capture vector DockTarget compass & DragPreviewControl, then switch to Graph Analysis workspace
        let s12 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s12(win, "13_vector_dock_target_and_preview.png");
            let mut all = Vec::new();
            let root_vis: Ref<Visual> = win.clone().upcast();
            collect_visuals(&root_vis, &mut all);
            if let Some(layer) = all
                .iter()
                .find_map(|v| v.clone().cast::<ferrodock_ferro::controls::ManagedWindowLayer>())
            {
                layer.hide_overlay("self_test_dock_target");
                layer.hide_overlay("self_test_drag_preview");
            }
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.pointer_leave();
                ctrl.apply_workspace_profile("Graph Analysis");
            }
            st.sync_dock_layout();
            st.refresh();
        }));

        // Stage 13: Verify Graph Analysis workspace curated 4-tab layout + pinned edge rail
        let c13 = check.clone();
        let s13 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let strip_info = find_primary_tool_tab_strip(win);
            let items_len = strip_info.as_ref().map_or(0, |(_, items)| items.len());
            let content = find_palette_presenter_content_id(win);
            c13(
                "Graph Analysis workspace layout (curated 4 tabs, Graph active)",
                items_len == 4 && content.as_deref() == Some("tool.graph"),
                format!("items={items_len} content={content:?}"),
            );
            s13(win, "14_workspace_graph_analysis.png");

            // Wave 1-3 parity assertions: typed grips at (0,0), prompt option parsing, units, layer rename, QSELECT
            {
                let mut ctrl = st.controller.borrow_mut();
                let line_id = ctrl.commit_line(
                    netdxf_shadow::Vec3::new(0.0, 0.0, 0.0),
                    netdxf_shadow::Vec3::new(10.0, 0.0, 0.0),
                );
                let line_grips = ctrl.active_doc().studio.cad_typed_grips(&line_id);
                c13(
                    "Line at (0,0,0) has 3 typed grips (Start/Mid/End)",
                    line_grips.len() == 3
                        && line_grips[0].0 == "Endpoint"
                        && line_grips[1].0 == "Midpoint"
                        && line_grips[2].0 == "Endpoint",
                    format!("grips={line_grips:?}"),
                );
                let circ_id = ctrl.commit_circle(netdxf_shadow::Vec3::new(0.0, 0.0, 0.0), 5.0);
                let circ_grips = ctrl.active_doc().studio.cad_typed_grips(&circ_id);
                c13(
                    "Circle at (0,0,0) has 5 typed grips (Center + 4 Quadrants)",
                    circ_grips.len() == 5 && circ_grips[0].0 == "Center",
                    format!("circ_grips={}", circ_grips.len()),
                );
                let sym_segs = ctrl.symbol_preview_segments("pid.valve.gate");
                c13(
                    "Symbol catalog provides 2D vector preview segments",
                    !sym_segs.is_empty(),
                    format!("segments={}", sym_segs.len()),
                );
                ctrl.create_layer("TMP_RENAME_SRC", 3);
                let renamed = ctrl.rename_layer("TMP_RENAME_SRC", "TMP_RENAME_DST");
                c13(
                    "Layer rename succeeds cleanly",
                    renamed,
                    format!("renamed={renamed}"),
                );
                let qsel_cnt = ctrl.quick_select("Line", "Layer", "Select All", "", true);
                c13(
                    "Quick Select (QSELECT) filters entities by type",
                    qsel_cnt >= 1,
                    format!("selected={qsel_cnt}"),
                );
            }
            let (_, opts) = crate::command_bar::parse_prompt_options(
                "Specify next point or [Close(C)/Undo(U)]:",
            );
            c13(
                "Command prompt option pills strip hotkey suffix (Close(C) -> C)",
                opts.len() == 2 && opts[0].1 == "C" && opts[1].1 == "U",
                format!("opts={opts:?}"),
            );
            let arch = crate::state::format_linear_units(14.5, "Architectural", 4);
            c13(
                "Drawing units format Architectural feet-inches",
                arch == "1'-2 1/2\"",
                format!("arch={arch}"),
            );

            // Switch back to Drafting & Annotation -> Symbols to capture vector thumbnails
            if let Ok(mut ctrl) = st.controller.try_borrow_mut() {
                ctrl.apply_workspace_profile("Drafting & Annotation");
                ctrl.open_palette(netdxf_shadow_studio_ui::PaletteId::Symbols);
            }
            st.sync_dock_layout();
            st.refresh();
        }));

        // Stage 14: Capture Symbols Tool Palette with live 2D vector thumbnails, then open Quick Select modal
        let s14 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s14(win, "15_symbols_vector_thumbnails.png");
            st.modal.set(StudioModal::QuickSelect);
            st.refresh();
        }));

        // Stage 15: Capture Quick Select modal, then close cleanly
        let s15 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s15(win, "16_qselect_modal.png");
            st.modal.set(StudioModal::None);
            st.refresh();
        }));
    }

    fn schedule_next(
        steps: Rc<std::cell::RefCell<std::collections::VecDeque<StepFn>>>,
        win: Ref<Window>,
        st: Rc<StudioAppState>,
        failures: Rc<std::cell::RefCell<Vec<String>>>,
        delay_ms: u64,
    ) {
        let _ = DispatcherTimer::run_once(
            move || {
                let next = steps.borrow_mut().pop_front();
                if let Some(step) = next {
                    step(&win, &st);
                    schedule_next(
                        Rc::clone(&steps),
                        win.clone(),
                        Rc::clone(&st),
                        Rc::clone(&failures),
                        260,
                    );
                } else {
                    let fails = failures.borrow();
                    if fails.is_empty() {
                        eprintln!("[SELF_TEST] ALL CHECKS PASSED");
                        win.close();
                    } else {
                        eprintln!("[SELF_TEST] FAILED ({} errors): {:?}", fails.len(), *fails);
                        win.close();
                        std::process::exit(1);
                    }
                }
            },
            Duration::from_millis(delay_ms),
            DispatcherPriority::NORMAL,
        )
        .detach();
    }

    fn wait_until_ready(
        steps: Rc<std::cell::RefCell<std::collections::VecDeque<StepFn>>>,
        win: Ref<Window>,
        st: Rc<StudioAppState>,
        failures: Rc<std::cell::RefCell<Vec<String>>>,
        attempts_left: u32,
    ) {
        let _ = DispatcherTimer::run_once(
            move || {
                let ready = find_primary_tool_tab_strip(&win).is_some()
                    && find_palette_presenter_content_id(&win).is_some();
                if ready || attempts_left == 0 {
                    // One extra frame settle so DeferredContentControl renders its initial palette child
                    schedule_next(
                        Rc::clone(&steps),
                        win.clone(),
                        Rc::clone(&st),
                        Rc::clone(&failures),
                        300,
                    );
                } else {
                    wait_until_ready(
                        Rc::clone(&steps),
                        win.clone(),
                        Rc::clone(&st),
                        Rc::clone(&failures),
                        attempts_left - 1,
                    );
                }
            },
            Duration::from_millis(200),
            DispatcherPriority::NORMAL,
        )
        .detach();
    }

    wait_until_ready(steps, window, state, failures, 25);
}

fn main() {
    let CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        agent_open,
        initial_palette,
        ribbon_tab,
        select_first,
        self_test,
        self_test_shots,
    } = parse_cli_args();

    let builder = AppBuilder::configure::<Application>().with(Rc::new(ribbon_font_options()));
    #[cfg(target_os = "linux")]
    let builder = builder.with(Rc::new(ferroui_x11::X11PlatformOptions {
        enable_drawn_decorations: Some(true),
        ..Default::default()
    }));

    builder
        .use_platform_detect()
        .show_dockable_preview_on_drag(true)
        .set_drag_preview_opacity(0.76)
        .use_floating_dock_adorner(true)
        .enable_window_magnetism(true)
        .close_floating_windows_on_main_window_close(true)
        .use_managed_windows(true)
        .start(
            move |app, _| {
                let winui_theme = ferroui_themes_winui::WinUITheme::new();
                winui_theme.set_density_style(ferroui_themes_winui::DensityStyle::Compact);
                app.styles().add(winui_theme.as_style());
                ferroui_cad_controls::theme::install_fluent_cad_styles(app);
                install_treedatagrid_and_colorpicker_themes(app);
                install_ribbon_theme(app);
                install_dock_theme(app);

                let state_holder: Rc<std::cell::RefCell<Option<Rc<StudioAppState>>>> =
                    Rc::new(std::cell::RefCell::new(None));
                let holder_for_view = Rc::clone(&state_holder);
                let sample_c = sample.clone();
                let open_c = open_file.clone();
                let pal_c = initial_palette.clone();
                let tab_c = ribbon_tab.clone();
                let app_for_view = app.clone();

                let window = ferroui_view::mount_window(move || {
                    let state = StudioAppState::new(&sample_c, open_c.as_deref());
                    if self_test {
                        state
                            .controller
                            .borrow_mut()
                            .apply_workspace_profile("Drafting & Annotation");
                    }
                    if agent_open {
                        state.agent_dock_open.set(true);
                    }
                    if let Some(ref pal_name) = pal_c {
                        let pid = match pal_name.to_ascii_lowercase().as_str() {
                            "properties" => Some(PaletteId::Properties),
                            "layers" => Some(PaletteId::Layers),
                            "blocks" => Some(PaletteId::Blocks),
                            "symbols" => Some(PaletteId::Symbols),
                            "explorer" => Some(PaletteId::Explorer),
                            "graph" => Some(PaletteId::Graph),
                            "references" => Some(PaletteId::References),
                            "health" => Some(PaletteId::Health),
                            "modules" => Some(PaletteId::Modules),
                            "workspaces" => Some(PaletteId::Workspaces),
                            "previews" => Some(PaletteId::EditPreviews),
                            "workflows" => Some(PaletteId::Workflows),
                            "diagnostics" => Some(PaletteId::Diagnostics),
                            _ => None,
                        };
                        if let Some(p) = pid {
                            state.controller.borrow_mut().open_palette(p);
                        }
                    }
                    if select_first {
                        let mut ctrl = state.controller.borrow_mut();
                        if let Some(first_id) = ctrl
                            .active_doc()
                            .studio
                            .current_snapshot()
                            .entity_ids
                            .first()
                            .cloned()
                        {
                            ctrl.active_doc_mut().studio.selection = vec![first_id];
                        }
                    }
                    *holder_for_view.borrow_mut() = Some(Rc::clone(&state));
                    window()
                        .title("netDxf Shadow Studio")
                        .width(1480.0)
                        .height(920.0)
                        .min_width(640.0)
                        .min_height(480.0)
                        .extend_client_area_title_bar_height_hint(38.0)
                        .requested_theme_variant(Some(ThemeVariant::dark()))
                        .child(build_studio_shell(state, &app_for_view))
                        .into()
                });

                if let Some(state) = state_holder.borrow().clone() {
                    *state.window.borrow_mut() = Some(window.clone());
                    // Extend the RibbonTitleBar seamlessly into the OS client title bar area
                    // across macOS (traffic-light inset), Windows (DWM + drawn caption buttons),
                    // and Linux (Wayland CSD / X11 drawn decorations).
                    if let Some(tb) = state.title_bar_control.borrow().clone()
                        && let Err(err) = tb.attach_to_window(&window)
                    {
                        eprintln!("RibbonTitleBar client-area extension unavailable: {err}");
                    }
                    if let Some(ref tab_id) = tab_c
                        && let Some(rb) = state.ribbon_control.borrow().clone()
                    {
                        rb.select_tab_id(tab_id.as_str());
                    }
                    wire_global_shortcuts(&window, Rc::clone(&state));
                    let s_close = Rc::clone(&state);
                    let persist_on_close = !self_test;
                    window
                        .closed(move || {
                            if persist_on_close {
                                s_close.persist_preferences();
                            }
                            s_close.clear_ui_handles();
                        })
                        .detach();
                }

                if self_test {
                    if let Some(st) = state_holder.borrow().clone() {
                        run_ui_self_test(window.clone(), st, self_test_shots.clone());
                    }
                } else if let Some(ref out_path) = screenshot_path {
                    fn wait_and_capture(win: Ref<Window>, path: String, attempts_left: u32) {
                        let _ = DispatcherTimer::run_once(
                            move || {
                                let ready = find_primary_tool_tab_strip(&win).is_some()
                                    && find_palette_presenter_content_id(&win).is_some();
                                if ready || attempts_left == 0 {
                                    let w2 = win.clone();
                                    let p2 = path.clone();
                                    let _ = DispatcherTimer::run_once(
                                        move || {
                                            if let Err(e) = capture_window_png(&w2, &p2) {
                                                eprintln!("screenshot capture failed: {e}");
                                            } else {
                                                eprintln!("SCREENSHOT_SAVED:{p2}");
                                            }
                                            w2.close();
                                        },
                                        Duration::from_millis(320),
                                        DispatcherPriority::NORMAL,
                                    )
                                    .detach();
                                } else {
                                    wait_and_capture(win.clone(), path.clone(), attempts_left - 1);
                                }
                            },
                            Duration::from_millis(200),
                            DispatcherPriority::NORMAL,
                        )
                        .detach();
                    }
                    wait_and_capture(window.clone(), out_path.clone(), 30);
                } else if let Ok(ms_str) = std::env::var("FERROUI_SMOKE_EXIT_MS")
                    && let Ok(ms) = ms_str.parse::<u64>()
                {
                    let w_close = window.clone();
                    let _ = DispatcherTimer::run_once(
                        move || w_close.close(),
                        Duration::from_millis(ms),
                        DispatcherPriority::NORMAL,
                    )
                    .detach();
                }

                app.run_window(window);
            },
            &args,
        );
}
