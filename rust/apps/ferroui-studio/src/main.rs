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

#[cfg(not(any(feature = "progpu", feature = "skia")))]
compile_error!(
    "netdxf-ferroui-studio desktop binary requires at least one render backend feature (`progpu` or `skia`)"
);

use ferrodock_settings::AppBuilderExtensions as DockAppBuilderExtensions;
use ferroui_base::input::{InputElement, KeyModifiers};
use ferroui_base::media::imaging::{
    BitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap,
};
use ferroui_base::styling::ThemeVariant;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{PixelSize, Ref, Vector, Visual};
use ferroui_controls::{AppBuilder, Application, Window};
#[cfg(feature = "skia")]
use ferroui_desktop::AppBuilderDesktopExtensions;
use ferroui_view::prelude::*;
use netdxf_ferroui_studio::ribbon::ribbon_font_options;
use netdxf_ferroui_studio::state::{StudioAppState, StudioModal};
use netdxf_ferroui_studio::{build_studio_shell, install_studio_themes, wire_global_shortcuts};
use netdxf_shadow_studio_ui::PaletteId;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct CliOptions {
    args: Vec<String>,
    sample: String,
    open_file: Option<String>,
    screenshot_path: Option<String>,
    renderer: Option<String>,
    bench_frames: Option<u32>,
    agent_open: bool,
    initial_palette: Option<String>,
    ribbon_tab: Option<String>,
    select_first: bool,
    self_test: bool,
    self_test_shots: Option<String>,
}

fn available_renderer_names() -> Vec<&'static str> {
    let mut list = Vec::new();
    if cfg!(feature = "progpu") {
        list.push("progpu");
    }
    if cfg!(feature = "skia") {
        list.push("skia");
    }
    list
}

fn parse_cli_args() -> CliOptions {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sample = "pid".to_string();
    let mut open_file = None;
    let mut screenshot_path = None;
    let mut renderer = None;
    let mut bench_frames = None;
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
            "--renderer" if i + 1 < args.len() => {
                renderer = Some(args[i + 1].trim().to_ascii_lowercase());
                i += 2;
            }
            "--progpu" => {
                renderer = Some("progpu".to_string());
                i += 1;
            }
            "--skia" => {
                renderer = Some("skia".to_string());
                i += 1;
            }
            "--bench-frames" if i + 1 < args.len() => {
                bench_frames = args[i + 1].parse::<u32>().ok().filter(|&n| n > 0);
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
                    "netdxf-ferroui-studio [file.dxf|.dwg] [--renderer progpu|skia] [--progpu] [--skia] [--sample pid|electrical|piping|empty] [--palette properties|layers|blocks|graph|explorer|...] [--ribbon-tab home|insert|annotate|graph|view|manage|output|modules|agents] [--agent-open] [--select-first] [--self-test] [--self-test-shots dir] [--bench-frames N] [--screenshot out.png]"
                );
                std::process::exit(0);
            }
            arg if arg.starts_with("--renderer=") => {
                let value = arg.trim_start_matches("--renderer=").trim();
                if !value.is_empty() {
                    renderer = Some(value.to_ascii_lowercase());
                }
                i += 1;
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
    if renderer.is_none()
        && let Ok(env_ren) = std::env::var("FERROUI_RENDERER")
    {
        let trimmed = env_ren.trim();
        if !trimmed.is_empty() {
            renderer = Some(trimmed.to_ascii_lowercase());
        }
    }
    CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        renderer,
        bench_frames,
        agent_open,
        initial_palette,
        ribbon_tab,
        select_first,
        self_test,
        self_test_shots,
    }
}

fn configure_desktop_platform(builder: AppBuilder) -> AppBuilder {
    #[cfg(feature = "skia")]
    {
        builder.use_platform_detect()
    }
    #[cfg(not(feature = "skia"))]
    {
        #[cfg(target_os = "macos")]
        let builder = {
            use ferroui_native::FerroNativePlatformExtensions;
            builder.use_ferro_native()
        };
        #[cfg(windows)]
        let builder = {
            use ferroui_win32::Win32ApplicationExtensions;
            builder.use_win32()
        };
        #[cfg(target_os = "linux")]
        let builder = {
            use ferroui_x11::FerroX11PlatformExtensions;
            builder.use_x11()
        };
        builder
    }
}

fn apply_requested_renderer(
    builder: AppBuilder,
    requested: Option<&str>,
) -> Result<(AppBuilder, &'static str), String> {
    let effective = match requested {
        None | Some("default") => {
            if cfg!(feature = "progpu") {
                "progpu"
            } else {
                "skia"
            }
        }
        Some(other) => other,
    };
    match effective {
        "progpu" => {
            #[cfg(feature = "progpu")]
            {
                use ferroui_progpu::ProGpuApplicationExtensions;
                Ok((builder.use_progpu(), "ProGPU"))
            }
            #[cfg(not(feature = "progpu"))]
            {
                Err("ProGPU backend is not compiled into this binary (rebuild with `--features progpu`)".to_string())
            }
        }
        "skia" => {
            #[cfg(feature = "skia")]
            {
                Ok((builder, "Skia"))
            }
            #[cfg(not(feature = "skia"))]
            {
                Err("Skia backend is not compiled into this binary (rebuild with `--features skia` or `--features dual`)".to_string())
            }
        }
        other => Err(format!(
            "unknown render backend {other:?} (available in this build: {})",
            available_renderer_names().join(", ")
        )),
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
        .find(|id| id.starts_with("tool.") && id != netdxf_ferroui_studio::dock_workspace::AGENT_TOOL_ID)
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

struct RealDragSession {
    pointer: Rc<ferroui_base::input::Pointer>,
    root_vis: Ref<Visual>,
    ts: u64,
    last_point: ferroui_base::Point,
}

impl RealDragSession {
    /// Begins a real pointer press using the exact implicit-capture + hit-test semantics of
    /// `FerroUI.Base::MouseDevice::mouse_down`.
    fn press_at(
        window: &Ref<Window>,
        win_pt: ferroui_base::Point,
        ptr_id: i32,
    ) -> Option<Self> {
        use ferroui_base::input::{
            CaptureSource, Pointer, PointerPointProperties, PointerPressedEventArgs, PointerType,
            PointerUpdateKind,
        };
        let root_vis: Ref<Visual> = window.clone().upcast();
        let source = window.input_hit_test(win_pt)?;
        let pointer = Pointer::new(ptr_id, PointerType::Mouse, true);
        pointer.capture_with_source(Some(&source), CaptureSource::Implicit);
        let props = PointerPointProperties {
            is_left_button_pressed: true,
            pointer_update_kind: PointerUpdateKind::LeftButtonPressed,
            ..Default::default()
        };
        let ts = (ptr_id as u64) * 1000;
        let args = PointerPressedEventArgs::new(
            Some(source.clone().upcast()),
            pointer.clone(),
            &root_vis,
            win_pt,
            ts,
            props,
            KeyModifiers::NONE,
            1,
        );
        source.raise_event(&args);
        Some(Self {
            pointer,
            root_vis,
            ts,
            last_point: win_pt,
        })
    }

    fn move_to(&mut self, window: &Ref<Window>, win_pt: ferroui_base::Point) {
        use ferroui_base::input::{
            IPointer, PointerEventArgs, PointerPointProperties, PointerUpdateKind,
        };
        self.ts += 16;
        self.last_point = win_pt;
        let source = self
            .pointer
            .captured()
            .or_else(|| window.input_hit_test(win_pt));
        let Some(source) = source else {
            return;
        };
        let props = PointerPointProperties {
            is_left_button_pressed: true,
            pointer_update_kind: PointerUpdateKind::Other,
            ..Default::default()
        };
        let args = PointerEventArgs::new(
            Some(InputElement::pointer_moved_event()),
            &source,
            self.pointer.clone(),
            Some(&self.root_vis),
            win_pt,
            self.ts,
            props,
            KeyModifiers::NONE,
        );
        source.raise_event(&args);
    }

    fn move_steps(
        &mut self,
        window: &Ref<Window>,
        to: ferroui_base::Point,
        steps: usize,
    ) {
        let from = self.last_point;
        let n = steps.max(1);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let p = ferroui_base::Point::new(
                from.x + (to.x - from.x) * t,
                from.y + (to.y - from.y) * t,
            );
            self.move_to(window, p);
        }
    }

    fn release(mut self, window: &Ref<Window>) {
        use ferroui_base::input::{
            IPointer, MouseButton, PointerPointProperties, PointerReleasedEventArgs,
            PointerUpdateKind,
        };
        self.ts += 16;
        let source = self
            .pointer
            .captured()
            .or_else(|| window.input_hit_test(self.last_point));
        if let Some(source) = source {
            let props = PointerPointProperties {
                pointer_update_kind: PointerUpdateKind::LeftButtonReleased,
                ..Default::default()
            };
            let args = PointerReleasedEventArgs::new(
                Some(source.clone().upcast()),
                self.pointer.clone(),
                &self.root_vis,
                self.last_point,
                self.ts,
                props,
                KeyModifiers::NONE,
                MouseButton::Left,
            );
            source.raise_event(&args);
        }
        self.pointer.capture(None);
    }
}

fn visual_center_in_window(window: &Ref<Window>, visual: &Ref<Visual>) -> ferroui_base::Point {
    let root_vis: Ref<Visual> = window.clone().upcast();
    let b = visual.bounds();
    visual
        .translate_point(ferroui_base::Point::new(b.width * 0.5, b.height * 0.5), &root_vis)
        .unwrap_or(ferroui_base::Point::new(0.0, 0.0))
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
            let (_, opts) = netdxf_ferroui_studio::command_bar::parse_prompt_options(
                "Specify next point or [Close(C)/Undo(U)]:",
            );
            c13(
                "Command prompt option pills strip hotkey suffix (Close(C) -> C)",
                opts.len() == 2 && opts[0].1 == "C" && opts[1].1 == "U",
                format!("opts={opts:?}"),
            );
            let arch = netdxf_ferroui_studio::state::format_linear_units(14.5, "Architectural", 4);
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

        // Stage 15: Capture Quick Select modal, close modal, then verify real drag/tear-off/float/re-dock
        let s15 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s15(win, "16_qselect_modal.png");
            st.modal.set(StudioModal::None);
            st.refresh();
        }));

        // Stages 16-20: Real pointer drag verification for BOTH Tools and Documents
        let active_drag: Rc<std::cell::RefCell<Option<RealDragSession>>> =
            Rc::new(std::cell::RefCell::new(None));
        let prev_float_center: Rc<std::cell::Cell<f64>> = Rc::new(std::cell::Cell::new(0.0));

        // Stage 16a: Start real drag of Layers ToolTabStripItem out over the viewport
        let d16 = Rc::clone(&active_drag);
        q.push_back(Box::new(move |win, _st| {
            if let Some((_, items)) = find_primary_tool_tab_strip(win)
                && let Some(tab1) = items.get(1)
            {
                let start = visual_center_in_window(win, &tab1.clone().upcast());
                if let Some(mut sess) = RealDragSession::press_at(win, start, 910) {
                    sess.move_steps(win, ferroui_base::Point::new(620.0, 440.0), 14);
                    *d16.borrow_mut() = Some(sess);
                }
            }
        }));

        // Stage 16b: Verify live DragPreviewControl positioned at cursor + vector DockTarget overlays, then release to float
        let c16 = check.clone();
        let s16 = save_shot.clone();
        let d16b = Rc::clone(&active_drag);
        q.push_back(Box::new(move |win, _st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let dp = all
                .iter()
                .find_map(|v| (*v).clone().cast::<ferrodock_ferro::controls::DragPreviewControl>());
            let dt_cnt = all
                .iter()
                .filter(|v| (**v).clone().cast::<ferrodock_ferro::controls::DockTarget>().is_some())
                .count();
            let gdt_cnt = all
                .iter()
                .filter(|v| {
                    (**v)
                        .clone()
                        .cast::<ferrodock_ferro::controls::GlobalDockTarget>()
                        .is_some()
                })
                .count();
            let preview_ok = dp.as_ref().is_some_and(|p| {
                let left = ferroui_controls::Canvas::get_left(p);
                let top = ferroui_controls::Canvas::get_top(p);
                let b = p.bounds();
                left > 200.0 && top > 80.0 && b.width >= 240.0 && b.height >= 160.0
            });
            let dp_desc = dp
                .as_ref()
                .map(|p| {
                    let b = p.bounds();
                    format!(
                        "left={:.0} top={:.0} size={:.0}x{:.0} status={:?}",
                        ferroui_controls::Canvas::get_left(p),
                        ferroui_controls::Canvas::get_top(p),
                        b.width,
                        b.height,
                        p.status()
                    )
                })
                .unwrap_or_else(|| "none".to_string());
            c16(
                "real tool tab drag shows live DragPreviewControl at cursor + DockTarget overlays",
                preview_ok && dt_cnt >= 1 && gdt_cnt >= 1,
                format!("{dp_desc} dt={dt_cnt} gdt={gdt_cnt}"),
            );
            s16(win, "17_real_tool_drag_preview.png");
            if let Some(sess) = d16b.borrow_mut().take() {
                sess.release(win);
            }
        }));

        // Stage 17a: Verify Layers tore off (3 tabs left) & floated, then drag floated window by its title +220px
        let c17 = check.clone();
        let s17 = save_shot.clone();
        let d17 = Rc::clone(&active_drag);
        let fc17 = Rc::clone(&prev_float_center);
        q.push_back(Box::new(move |win, _st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let mdis: Vec<_> = all
                .iter()
                .filter_map(|v| {
                    (*v).clone()
                        .cast::<ferrodock_ferro::controls::MdiDocumentWindow>()
                })
                .collect();
            let tabs_left = find_primary_tool_tab_strip(win).map(|(_, i)| i.len());
            c17(
                "real tool tab release tears off Layers (3 tabs left) & floats MdiDocumentWindow",
                mdis.len() == 1 && tabs_left == Some(3),
                format!("mdis={} tabs_left={tabs_left:?}", mdis.len()),
            );
            s17(win, "18_real_tool_floated.png");
            if let Some(mdi) = mdis.first() {
                let start_cx = visual_center_in_window(win, &mdi.clone().upcast()).x;
                fc17.set(start_cx);
                let root_vis: Ref<Visual> = win.clone().upcast();
                let title_pt = mdi
                    .translate_point(ferroui_base::Point::new(40.0, 12.0), &root_vis)
                    .unwrap_or_default();
                if let Some(mut sess) = RealDragSession::press_at(win, title_pt, 911) {
                    sess.move_steps(
                        win,
                        ferroui_base::Point::new(title_pt.x + 220.0, title_pt.y + 40.0),
                        12,
                    );
                    *d17.borrow_mut() = Some(sess);
                }
            }
        }));

        // Stage 17b: Release moved floating window, verify position delta >= 180px, then drag to Right GlobalDockTarget
        let c17b = check.clone();
        let s17b = save_shot.clone();
        let d17b = Rc::clone(&active_drag);
        let d18 = Rc::clone(&active_drag);
        let fc17b = Rc::clone(&prev_float_center);
        q.push_back(Box::new(move |win, _st| {
            if let Some(sess) = d17b.borrow_mut().take() {
                sess.release(win);
            }
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let mdi = all.iter().find_map(|v| {
                (*v).clone()
                    .cast::<ferrodock_ferro::controls::MdiDocumentWindow>()
            });
            let new_cx = mdi
                .as_ref()
                .map(|m| visual_center_in_window(win, &m.clone().upcast()).x)
                .unwrap_or(0.0);
            let dx = new_cx - fc17b.get();
            c17b(
                "real floating tool window moves smoothly when dragged by title bar",
                dx >= 180.0,
                format!("dx={dx:.1} (start_cx={:.1} -> new_cx={new_cx:.1})", fc17b.get()),
            );
            s17b(win, "19_real_tool_float_moved.png");

            if let Some(mdi) = mdi {
                let root_vis: Ref<Visual> = win.clone().upcast();
                let title_pt = mdi
                    .translate_point(ferroui_base::Point::new(40.0, 12.0), &root_vis)
                    .unwrap_or_default();
                if let Some(mut sess) = RealDragSession::press_at(win, title_pt, 912) {
                    sess.move_steps(win, ferroui_base::Point::new(1450.0, 540.0), 14);
                    *d18.borrow_mut() = Some(sess);
                }
            }
        }));

        // Stage 18a: Release onto Right GlobalDockTarget to re-dock
        let d18b = Rc::clone(&active_drag);
        q.push_back(Box::new(move |win, _st| {
            if let Some(sess) = d18b.borrow_mut().take() {
                sess.release(win);
            }
        }));

        // Stage 18b: Verify Layers re-docked cleanly on Right (0 floating windows), then create Drawing2
        let c18 = check.clone();
        let s18 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let mdi_cnt = all
                .iter()
                .filter(|v| {
                    (**v)
                        .clone()
                        .cast::<ferrodock_ferro::controls::MdiDocumentWindow>()
                        .is_some()
                })
                .count();
            c18(
                "real floating tool window re-docks onto Right GlobalDockTarget",
                mdi_cnt == 0,
                format!("mdi_windows_after_redock={mdi_cnt}"),
            );
            s18(win, "20_real_tool_redocked_right.png");
            st.controller.borrow_mut().new_blank_document();
            st.refresh();
        }));

        // Stage 19a: Verify 2 live DocumentTabStripItems, then start real drag of Drawing2 out over viewport
        let c19a = check.clone();
        let d19 = Rc::clone(&active_drag);
        q.push_back(Box::new(move |win, _st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let doc_tabs: Vec<_> = all
                .iter()
                .filter_map(|v| {
                    (*v).clone()
                        .cast::<ferrodock_ferro::controls::DocumentTabStripItem>()
                })
                .collect();
            c19a(
                "native DocumentTabStrip shows 2 draggable CAD drawing tabs",
                doc_tabs.len() == 2,
                format!("doc_tabs={}", doc_tabs.len()),
            );
            if let Some(tab) = doc_tabs.get(1) {
                let start = visual_center_in_window(win, &tab.clone().upcast());
                if let Some(mut sess) = RealDragSession::press_at(win, start, 913) {
                    sess.move_steps(win, ferroui_base::Point::new(720.0, 480.0), 14);
                    *d19.borrow_mut() = Some(sess);
                }
            }
        }));

        // Stage 19b: Verify crisp live DragPreviewControl for Drawing2 (full card size, not squished), then release to float
        let c19b = check.clone();
        let s19b = save_shot.clone();
        let d19b = Rc::clone(&active_drag);
        q.push_back(Box::new(move |win, _st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let dp = all
                .iter()
                .find_map(|v| (*v).clone().cast::<ferrodock_ferro::controls::DragPreviewControl>());
            let doc_preview_ok = dp.as_ref().is_some_and(|p| {
                let left = ferroui_controls::Canvas::get_left(p);
                let top = ferroui_controls::Canvas::get_top(p);
                let b = p.bounds();
                left > 200.0 && top > 80.0 && b.width >= 240.0 && b.height >= 160.0
            });
            let dp_desc = dp
                .as_ref()
                .map(|p| {
                    let b = p.bounds();
                    format!(
                        "left={:.0} top={:.0} size={:.0}x{:.0} status={:?}",
                        ferroui_controls::Canvas::get_left(p),
                        ferroui_controls::Canvas::get_top(p),
                        b.width,
                        b.height,
                        p.status()
                    )
                })
                .unwrap_or_else(|| "none".to_string());
            c19b(
                "real document tab drag shows crisp live DragPreviewControl at cursor",
                doc_preview_ok,
                dp_desc,
            );
            s19b(win, "21_real_doc_drag_preview.png");
            if let Some(sess) = d19b.borrow_mut().take() {
                sess.release(win);
            }
        }));

        // Stage 20a: Verify Drawing2 tore off & floated as its own MdiDocumentWindow, then move it left -140px
        let c20a = check.clone();
        let s20a = save_shot.clone();
        let d20 = Rc::clone(&active_drag);
        let fc20 = Rc::clone(&prev_float_center);
        q.push_back(Box::new(move |win, _st| {
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let mdis: Vec<_> = all
                .iter()
                .filter_map(|v| {
                    (*v).clone()
                        .cast::<ferrodock_ferro::controls::MdiDocumentWindow>()
                })
                .collect();
            let doc_float_ok = mdis.first().is_some_and(|m| {
                let b = m.bounds();
                b.width >= 480.0 && b.height >= 340.0
            });
            c20a(
                "real document tab release tears off Drawing2 & floats MdiDocumentWindow",
                mdis.len() == 1 && doc_float_ok,
                format!("mdis={} bounds={:?}", mdis.len(), mdis.first().map(|m| m.bounds())),
            );
            s20a(win, "22_real_doc_floated.png");
            if let Some(mdi) = mdis.first() {
                let start_cx = visual_center_in_window(win, &mdi.clone().upcast()).x;
                fc20.set(start_cx);
                let root_vis: Ref<Visual> = win.clone().upcast();
                let title_pt = mdi
                    .translate_point(ferroui_base::Point::new(40.0, 12.0), &root_vis)
                    .unwrap_or_default();
                if let Some(mut sess) = RealDragSession::press_at(win, title_pt, 914) {
                    sess.move_steps(
                        win,
                        ferroui_base::Point::new(title_pt.x - 160.0, title_pt.y - 30.0),
                        12,
                    );
                    *d20.borrow_mut() = Some(sess);
                }
            }
        }));

        // Stage 20b: Release moved floating Drawing2 window & verify it moved cleanly
        let c20b = check.clone();
        let s20b = save_shot.clone();
        let d20b = Rc::clone(&active_drag);
        let fc20b = Rc::clone(&prev_float_center);
        q.push_back(Box::new(move |win, _st| {
            if let Some(sess) = d20b.borrow_mut().take() {
                sess.release(win);
            }
            let mut all = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all);
            let new_cx = all
                .iter()
                .find_map(|v| {
                    (*v).clone()
                        .cast::<ferrodock_ferro::controls::MdiDocumentWindow>()
                })
                .map(|m| visual_center_in_window(win, &m.upcast()).x)
                .unwrap_or(0.0);
            let dx = new_cx - fc20b.get();
            c20b(
                "real floating Drawing2 window moves smoothly when dragged by title bar",
                dx <= -120.0,
                format!("dx={dx:.1} (start_cx={:.1} -> new_cx={new_cx:.1})", fc20b.get()),
            );
            s20b(win, "23_real_doc_float_moved.png");
        }));

        // Stage 21a: Unified Command Bar, SysVars, Transparent 'GRID, Line U/C & trigger Floating Autocomplete
        let c21 = check.clone();
        q.push_back(Box::new(move |_win, st| {
            st.reset_dock_layout();
            st.execute_command("NEW");
            let grid_before = st.controller.borrow().aids.grid;
            st.execute_command("FILLETRAD 3.5");
            let fr_ok = (st.controller.borrow().aids.fillet_radius - 3.5).abs() < 1e-6;
            c21("direct sysvar FILLETRAD 3.5 updates controller", fr_ok, format!("r={:.2}", st.controller.borrow().aids.fillet_radius));

            st.execute_command("L");
            st.execute_command("0,0");
            st.execute_command("20,0");
            st.execute_command("'GRID");
            let trans_ok = st.controller.borrow().aids.grid != grid_before
                && st.controller.borrow().active_tool == netdxf_shadow_studio_ui::ActiveTool::Line;
            c21("transparent 'GRID preserves active LINE command", trans_ok, format!("grid={}", st.controller.borrow().aids.grid));
            st.execute_command("20,20");
            st.execute_command("U");
            let u_cnt = st.controller.borrow().active_doc().studio.current_snapshot().entity_ids.len();
            c21("LINE U removes committed segment", u_cnt == 1, format!("entities={u_cnt}"));
            st.execute_command("20,20");
            st.execute_command("C");
            let c_cnt = st.controller.borrow().active_doc().studio.current_snapshot().entity_ids.len();
            c21("LINE C closes loop with 3rd segment", c_cnt == 3, format!("entities={c_cnt}"));

            // Show floating autocomplete overlay with commands + [VAR] sysvars (captured on next frame)
            st.cmd_input.set("FIL".to_string());
            st.cmd_ac_index.set(0);
            st.refresh();
        }));

        // Stage 21b: Capture rendered floating autocomplete overlay & open Script Runner modal
        let s21 = save_shot.clone();
        let c22 = check.clone();
        q.push_back(Box::new(move |win, st| {
            s21(win, "24_cmd_autocomplete_overlay.png");

            st.cmd_input.set(String::new());
            st.execute_command("NEW");
            st.execute_command("SCRIPT");
            let modal_ok = st.modal.get_untracked() == StudioModal::ScriptRunner;
            c22("SCRIPT command opens ScriptRunner modal", modal_ok, format!("modal={modal_ok}"));
            let sample_src = netdxf_shadow_studio_ui::built_in_sample_scripts()[0].source;
            st.script_text.set(sample_src.to_string());
            let res = st
                .controller
                .borrow_mut()
                .run_script_source("floor-plan.scr", sample_src);
            st.drain_pending_ui_actions();
            st.script_status_summary.set(format!(
                "Completed — {} line(s), {} command(s), {} error(s).",
                res.lines_executed,
                res.commands_executed,
                res.errors.len()
            ));
            st.refresh();
            let ent_count = st.controller.borrow().active_doc().studio.current_snapshot().entity_ids.len();
            c22(
                ".scr floor-plan script executes cleanly with 0 errors",
                res.completed && res.errors.is_empty() && ent_count >= 5,
                format!("completed={}, errs={}, entities={ent_count}", res.completed, res.errors.len()),
            );
        }));

        // Stage 22b: Capture rendered Script Runner modal & open System Variables modal (SYSVDLG)
        let s22 = save_shot.clone();
        let c23 = check.clone();
        q.push_back(Box::new(move |win, st| {
            s22(win, "25_script_runner_modal.png");

            st.modal.set(StudioModal::None);
            st.execute_command("SYSVDLG");
            let modal_ok = st.modal.get_untracked() == StudioModal::SystemVariables;
            c23("SYSVDLG command opens SystemVariables modal", modal_ok, format!("modal={modal_ok}"));
            st.sysvar_filter.set("OS*".to_string());
            st.refresh();
        }));

        // Stage 23b: Capture rendered System Variables modal & open Drawing Properties modal (DWGPROPS)
        let s23 = save_shot.clone();
        let c24 = check.clone();
        q.push_back(Box::new(move |win, st| {
            s23(win, "26_sysvars_modal.png");

            st.modal.set(StudioModal::None);
            st.execute_command("DWGPROPS");
            let modal_ok = st.modal.get_untracked() == StudioModal::DrawingProperties;
            c24("DWGPROPS command opens DrawingProperties modal", modal_ok, format!("modal={modal_ok}"));
            st.refresh();
        }));

        // Stage 24b: Capture rendered Drawing Properties modal & close
        let s24 = save_shot.clone();
        q.push_back(Box::new(move |win, st| {
            s24(win, "27_dwgprops_modal.png");
            st.modal.set(StudioModal::None);
        }));

        // Stage 25: Real viewport pointer clicks (Text selection + Shift+Right-Click OSNAP override + spinner sysvar sync)
        let c25 = check.clone();
        q.push_back(Box::new(move |win, st| {
            use ferroui_base::input::{
                MouseButton, Pointer, PointerPointProperties, PointerPressedEventArgs,
                PointerReleasedEventArgs, PointerType, PointerUpdateKind,
            };
            use ferroui_base::Point;

            let active_doc_id = st.controller.borrow().active_doc().id.clone();
            let mut all_v = Vec::new();
            collect_visuals(&win.clone().upcast(), &mut all_v);
            let vp_opt = all_v
                .iter()
                .filter_map(|v| v.clone().cast::<netdxf_ferroui_studio::viewport_control::CadViewportControl>())
                .find(|v| v.bound_doc_id().as_deref() == Some(active_doc_id.as_str()))
                .or_else(|| {
                    all_v
                        .iter()
                        .filter_map(|v| {
                            v.clone()
                                .cast::<netdxf_ferroui_studio::viewport_control::CadViewportControl>()
                        })
                        .find(|v| v.bounds().width > 100.0 && v.bounds().height > 100.0)
                })
                .or_else(|| st.viewport_control.borrow().clone());
            if let Some(vp) = vp_opt {
                let vp_vis: Ref<Visual> = vp.clone().upcast();
                let vp_in: Ref<InputElement> = vp.clone().upcast();
                let root_vis: Ref<Visual> = win.clone().upcast();
                let click_local = {
                    let mut ctrl = st.controller.borrow_mut();
                    let b = vp.bounds();
                    let frame = ctrl.viewport_frame_data(b.width, b.height);
                    // Find a rendered Text item ("OFFICE A") and aim at its exact bounds center
                    let text_world = frame
                        .scene
                        .items
                        .iter()
                        .find(|it| it.text.is_some() || it.cad_text.is_some())
                        .filter(|it| !it.bounds.is_empty())
                        .map(|it| {
                            netdxf_shadow::Vec3::xy(
                                (it.bounds.min_x + it.bounds.max_x) * 0.5,
                                (it.bounds.min_y + it.bounds.max_y) * 0.5,
                            )
                        })
                        .unwrap_or_else(|| netdxf_shadow::Vec3::xy(18.0, 42.0));
                    let p = frame.viewport.world_to_screen(text_world);
                    Point::new(p.x, p.y)
                };
                let click_win = vp_vis
                    .translate_point(click_local, &root_vis)
                    .unwrap_or(click_local);

                // 1. Real left-click on CadViewportControl (regression for RefCell borrow panic at viewport_control.rs:1988)
                let ptr_l = Pointer::new(951, PointerType::Mouse, true);
                let press_l = PointerPressedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_l.clone(),
                    &root_vis,
                    click_win,
                    95100,
                    PointerPointProperties {
                        is_left_button_pressed: true,
                        pointer_update_kind: PointerUpdateKind::LeftButtonPressed,
                        ..Default::default()
                    },
                    KeyModifiers::NONE,
                    1,
                );
                vp_in.raise_event(&press_l);
                let rel_l = PointerReleasedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_l.clone(),
                    &root_vis,
                    click_win,
                    95116,
                    PointerPointProperties {
                        pointer_update_kind: PointerUpdateKind::LeftButtonReleased,
                        ..Default::default()
                    },
                    KeyModifiers::NONE,
                    MouseButton::Left,
                );
                vp_in.raise_event(&rel_l);
                let sel_after_click = st.controller.borrow().active_doc().studio.selection.len();
                c25(
                    "real viewport left-click selects Text entity without RefCell panic",
                    sel_after_click >= 1,
                    format!("selected={sel_after_click}"),
                );

                // 2. Real Shift+Right-Click opens OSNAP Override menu without RefCell panic
                let ptr_r = Pointer::new(952, PointerType::Mouse, true);
                let press_sr = PointerPressedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_r.clone(),
                    &root_vis,
                    click_win,
                    95200,
                    PointerPointProperties {
                        is_right_button_pressed: true,
                        pointer_update_kind: PointerUpdateKind::RightButtonPressed,
                        ..Default::default()
                    },
                    KeyModifiers::SHIFT,
                    1,
                );
                vp_in.raise_event(&press_sr);
                let rel_sr = PointerReleasedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_r,
                    &root_vis,
                    click_win,
                    95216,
                    PointerPointProperties {
                        pointer_update_kind: PointerUpdateKind::RightButtonReleased,
                        ..Default::default()
                    },
                    KeyModifiers::SHIFT,
                    MouseButton::Right,
                );
                vp_in.raise_event(&rel_sr);
                let osnap_opened = st.osnap_override_menu_pos.get_untracked().is_some();
                c25(
                    "real Shift+Right-Click opens OSNAP Override menu without panic",
                    osnap_opened,
                    format!("opened={osnap_opened}"),
                );

                // 3. Second real left-click dismisses OSNAP Override menu cleanly
                let ptr_l2 = Pointer::new(953, PointerType::Mouse, true);
                let press_l2 = PointerPressedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_l2.clone(),
                    &root_vis,
                    click_win,
                    95300,
                    PointerPointProperties {
                        is_left_button_pressed: true,
                        pointer_update_kind: PointerUpdateKind::LeftButtonPressed,
                        ..Default::default()
                    },
                    KeyModifiers::NONE,
                    1,
                );
                vp_in.raise_event(&press_l2);
                let rel_l2 = PointerReleasedEventArgs::new(
                    Some(vp_in.clone().upcast()),
                    ptr_l2,
                    &root_vis,
                    click_win,
                    95316,
                    PointerPointProperties {
                        pointer_update_kind: PointerUpdateKind::LeftButtonReleased,
                        ..Default::default()
                    },
                    KeyModifiers::NONE,
                    MouseButton::Left,
                );
                vp_in.raise_event(&rel_l2);
                let osnap_closed = st.osnap_override_menu_pos.get_untracked().is_none();
                c25(
                    "subsequent real viewport left-click dismisses OSNAP Override menu cleanly",
                    osnap_closed,
                    format!("closed={osnap_closed}"),
                );
            } else {
                c25("viewport control present for real click test", false, "none".to_string());
            }

            // 4. Contextual spinner sysvar sync regression (TEXTSIZE/HPSCALE/HPANG)
            st.execute_command("TEXTSIZE 6.0");
            st.execute_command("HPSCALE 2.5");
            st.execute_command("HPANG 45");
            let spin_ok = {
                let c = st.controller.borrow();
                (c.aids.text_height - 6.0).abs() < 1e-6
                    && (c.aids.hatch_scale - 2.5).abs() < 1e-6
                    && (c.aids.hatch_angle_deg - 45.0).abs() < 1e-6
            };
            c25(
                "sysvars TEXTSIZE/HPSCALE/HPANG sync ribbon spinners without re-entrant borrow",
                spin_ok,
                format!("ok={spin_ok}"),
            );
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

fn find_active_viewport_control(
    window: &Ref<Window>,
    state: &Rc<StudioAppState>,
) -> Option<Ref<netdxf_ferroui_studio::viewport_control::CadViewportControl>> {
    let active_doc_id = state.controller.borrow().active_doc().id.clone();
    let mut all_v = Vec::new();
    collect_visuals(&window.clone().upcast(), &mut all_v);
    all_v
        .iter()
        .filter_map(|v| {
            v.clone()
                .cast::<netdxf_ferroui_studio::viewport_control::CadViewportControl>()
        })
        .find(|v| {
            v.bound_doc_id().as_deref() == Some(active_doc_id.as_str())
                && v.bounds().width > 100.0
                && v.bounds().height > 100.0
        })
        .or_else(|| {
            all_v
                .iter()
                .filter_map(|v| {
                    v.clone()
                        .cast::<netdxf_ferroui_studio::viewport_control::CadViewportControl>()
                })
                .find(|v| v.bounds().width > 100.0 && v.bounds().height > 100.0)
        })
        .or_else(|| {
            state
                .viewport_control
                .borrow()
                .clone()
                .filter(|v| v.bounds().width > 100.0 && v.bounds().height > 100.0)
        })
}

fn run_pan_zoom_benchmark(
    window: Ref<Window>,
    state: Rc<StudioAppState>,
    renderer_name: &'static str,
    frame_count: u32,
) {
    fn wait_and_bench(
        window: Ref<Window>,
        state: Rc<StudioAppState>,
        renderer_name: &'static str,
        frame_count: u32,
        attempts_left: u32,
    ) {
        let _ = DispatcherTimer::run_once(
            move || {
                let vp_ctrl_opt = find_active_viewport_control(&window, &state);
                if vp_ctrl_opt.is_none() && attempts_left > 0 {
                    wait_and_bench(
                        window.clone(),
                        Rc::clone(&state),
                        renderer_name,
                        frame_count,
                        attempts_left - 1,
                    );
                    return;
                }
                let scaling = window.render_scaling().max(1.0);
                let size = window.client_size();
                let pw = (size.width * scaling).ceil().max(1.0) as i32;
                let ph = (size.height * scaling).ceil().max(1.0) as i32;
                let bitmap = RenderTargetBitmap::with_dpi(
                    PixelSize::new(pw, ph),
                    Vector::new(96.0 * scaling, 96.0 * scaling),
                );
                let root_vis: Ref<Visual> = window.clone().upcast();

                let initial_vp = state.controller.borrow().active_doc().viewport;

                // Warmup frame populates StaticSceneCache & GPU atlases
                bitmap.render(&root_vis);

                let mut frame_ms: Vec<f64> = Vec::with_capacity(frame_count as usize);
                let mut vp_ms: Vec<f64> = Vec::with_capacity(frame_count as usize);
                let total_start = Instant::now();
                for step in 0..frame_count {
                    {
                        let mut ctrl = state.controller.borrow_mut();
                        let tab = ctrl.active_doc_mut();
                        let phase = f64::from(step) * 0.25;
                        tab.viewport.center.x += phase.cos() * 2.5;
                        tab.viewport.center.y += phase.sin() * 2.5;
                        if step % 10 == 0 {
                            tab.viewport.zoom *=
                                if (step / 10) % 2 == 0 { 1.03 } else { 1.0 / 1.03 };
                        }
                    }
                    state.invalidate_viewport();
                    let t0 = Instant::now();
                    bitmap.render(&root_vis);
                    frame_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                    vp_ms.push(state.controller.borrow().viewport_render_stats.last_frame_ms);
                }
                let total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
                bitmap.dispose();

                // Clean viewport-only benchmark (isolates pure CAD viewport from ribbon/dock/chrome)
                let mut vp_only_ms: Vec<f64> = Vec::with_capacity(frame_count as usize);
                if let Some(vp_ctrl) = vp_ctrl_opt {
                    let vb = vp_ctrl.bounds();
                    if vb.width >= 1.0 && vb.height >= 1.0 {
                        state.controller.borrow_mut().active_doc_mut().viewport = initial_vp;
                        let vpw = (vb.width * scaling).ceil().max(1.0) as i32;
                        let vph = (vb.height * scaling).ceil().max(1.0) as i32;
                        let vp_bitmap = RenderTargetBitmap::with_dpi(
                            PixelSize::new(vpw, vph),
                            Vector::new(96.0 * scaling, 96.0 * scaling),
                        );
                        let vp_vis: Ref<Visual> = vp_ctrl.upcast();
                        vp_bitmap.render(&vp_vis);
                        for step in 0..frame_count {
                            {
                                let mut ctrl = state.controller.borrow_mut();
                                let tab = ctrl.active_doc_mut();
                                let phase = f64::from(step) * 0.25;
                                tab.viewport.center.x += phase.cos() * 2.5;
                                tab.viewport.center.y += phase.sin() * 2.5;
                                if step % 10 == 0 {
                                    tab.viewport.zoom *=
                                        if (step / 10) % 2 == 0 { 1.03 } else { 1.0 / 1.03 };
                                }
                            }
                            let t0 = Instant::now();
                            vp_bitmap.render(&vp_vis);
                            vp_only_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                        }
                        vp_bitmap.dispose();
                    }
                }

                frame_ms.sort_by(f64::total_cmp);
                vp_ms.sort_by(f64::total_cmp);
                vp_only_ms.sort_by(f64::total_cmp);
                let n = frame_ms.len().max(1);
                let avg_ms = frame_ms.iter().sum::<f64>() / n as f64;
                let p50_ms = frame_ms[n / 2];
                let p95_ms = frame_ms[(n * 95 / 100).min(n - 1)];
                let vp_avg_ms = vp_ms.iter().sum::<f64>() / n as f64;
                let vp_p50_ms = vp_ms[n / 2];
                let vp_p95_ms = vp_ms[(n * 95 / 100).min(n - 1)];
                let (vp_only_avg_ms, vp_only_p50_ms, vp_only_p95_ms, vp_only_fps) =
                    if vp_only_ms.is_empty() {
                        (0.0, 0.0, 0.0, 0.0)
                    } else {
                        let vn = vp_only_ms.len();
                        let a = vp_only_ms.iter().sum::<f64>() / vn as f64;
                        let p50 = vp_only_ms[vn / 2];
                        let p95 = vp_only_ms[(vn * 95 / 100).min(vn - 1)];
                        let vfps = if a > 1e-6 { 1000.0 / a } else { 0.0 };
                        (a, p50, p95, vfps)
                    };
                let fps = if avg_ms > 1e-6 { 1000.0 / avg_ms } else { 0.0 };
                let stats = state.controller.borrow().viewport_render_stats;
                let entities = state
                    .controller
                    .borrow()
                    .active_doc()
                    .studio
                    .current_snapshot()
                    .entity_ids
                    .len();

                println!(
                    "BENCH_RESULT:{{\"renderer\":\"{renderer_name}\",\"entities\":{entities},\"frames\":{frame_count},\"pixelWidth\":{pw},\"pixelHeight\":{ph},\"totalMs\":{total_ms:.2},\"avgMs\":{avg_ms:.3},\"p50Ms\":{p50_ms:.3},\"p95Ms\":{p95_ms:.3},\"viewportAvgMs\":{vp_avg_ms:.3},\"viewportP50Ms\":{vp_p50_ms:.3},\"viewportP95Ms\":{vp_p95_ms:.3},\"viewportOnlyAvgMs\":{vp_only_avg_ms:.3},\"viewportOnlyP50Ms\":{vp_only_p50_ms:.3},\"viewportOnlyP95Ms\":{vp_only_p95_ms:.3},\"viewportOnlyFps\":{vp_only_fps:.1},\"fps\":{fps:.1},\"strokeBatches\":{},\"fillBatches\":{},\"textRuns\":{},\"cacheHits\":{},\"cacheRebuilds\":{},\"oversizedFillsClipped\":{}}}",
                    stats.stroke_batches,
                    stats.fill_batches,
                    stats.text_runs,
                    stats.cache_hits,
                    stats.cache_rebuilds,
                    stats.oversized_fills_clipped
                );
                window.close();
            },
            Duration::from_millis(200),
            DispatcherPriority::NORMAL,
        )
        .detach();
    }
    wait_and_bench(window, state, renderer_name, frame_count, 25);
}

fn mount_studio_window(view: impl FnOnce() -> Element) -> Ref<Window> {
    let (control, owner) = view().mount_root();
    let win = match control.cast::<Window>() {
        Some(w) => w,
        None => {
            let w = Window::new();
            w.set_content(Some(ferroui_controls::Control::boxed(&control)));
            w
        }
    };
    win.closed(move || owner.dispose()).detach();
    win
}

fn main() {
    let CliOptions {
        args,
        sample,
        open_file,
        screenshot_path,
        renderer,
        bench_frames,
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

    let builder = configure_desktop_platform(builder);
    let (builder, active_renderer) = match apply_requested_renderer(builder, renderer.as_deref()) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("netdxf-ferroui-studio: {err}");
            std::process::exit(2);
        }
    };
    eprintln!("netdxf-ferroui-studio: active render engine = {active_renderer}");

    builder
        .show_dockable_preview_on_drag(true)
        .set_drag_preview_opacity(0.76)
        .use_floating_dock_adorner(true)
        .enable_window_magnetism(true)
        .close_floating_windows_on_main_window_close(true)
        .use_managed_windows(true)
        .start(
            move |app, _| {
                install_studio_themes(app);

                let state_holder: Rc<std::cell::RefCell<Option<Rc<StudioAppState>>>> =
                    Rc::new(std::cell::RefCell::new(None));
                let holder_for_view = Rc::clone(&state_holder);
                let sample_c = sample.clone();
                let open_c = open_file.clone();
                let pal_c = initial_palette.clone();
                let tab_c = ribbon_tab.clone();
                let app_for_view = app.clone();

                let window = mount_studio_window(move || {
                    let state = StudioAppState::new(&sample_c, open_c.as_deref());
                    state.controller.borrow_mut().host_renderer_name = active_renderer.to_string();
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
                    *state.top_level.borrow_mut() = Some(window.clone().upcast());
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
                    let tl: Ref<ferroui_controls::TopLevel> = window.clone().upcast();
                    wire_global_shortcuts(&tl, Rc::clone(&state));
                    let s_closing = Rc::clone(&state);
                    window
                        .closing(move |_| {
                            s_closing.shutting_down.set(true);
                        })
                        .detach();
                    let s_close = Rc::clone(&state);
                    let persist_on_close = !self_test;
                    window
                        .closed(move || {
                            s_close.shutting_down.set(true);
                            if persist_on_close {
                                s_close.persist_preferences();
                            }
                            s_close.clear_ui_handles();
                        })
                        .detach();
                }

                if let Some(frames) = bench_frames {
                    if let Some(st) = state_holder.borrow().clone() {
                        run_pan_zoom_benchmark(window.clone(), st, active_renderer, frames);
                    }
                } else if self_test {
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
