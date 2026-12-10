#![forbid(unsafe_code)]
#![cfg_attr(target_os = "emscripten", no_main)]

//! Native FerroUI WebAssembly browser host for `netDxf Shadow Studio`.
//!
//! Runs the exact same Rust CAD Studio shell (`netdxf-ferroui-studio`), Ribbon,
//! FerroDock workspace, CAD Viewport, Command Bar, SysVars, `.scr` Script Runner,
//! and Shadow Agents directly inside the browser via `ferroui-browser` + Skia
//! (WebGL2 / Software2D). No server process is required.

use ferrodock_settings::AppBuilderExtensions as DockAppBuilderExtensions;
use ferroui_base::logging::LogEventLevel;
use ferroui_base::media::fonts::{EmbeddedFontCollection, IFontCollection};
use ferroui_base::media::FontManager;
use ferroui_base::platform::{register_assets, IAssetLoader};
use ferroui_base::utilities::UriRef;
use ferroui_base::{
    ferro_class, ferro_impl_classes, instantiate, FerroLocator, FerroObjectImpl, LocatorExtensions,
    Ref,
};
use ferroui_browser::interop::canvas_helper::{
    RENDER_TARGET_KIND_SOFTWARE, RENDER_TARGET_KIND_WEB_GL, RENDER_TARGET_KIND_WEB_GPU,
};
use ferroui_browser::rendering::RenderStatistics;
use ferroui_browser::{
    BrowserAppBuilder, BrowserPlatformOptions, BrowserRenderer, BrowserRenderingMode,
};
use ferroui_controls::{
    AppBuilder, Application, ApplicationImpl, ApplicationImplExt, NewApplication, TopLevel,
};
use ferroui_view::Owner;
use netdxf_ferroui_studio::state::StudioAppState;
use netdxf_ferroui_studio::{
    browser_font_options, build_studio_shell, install_studio_themes, wire_global_shortcuts,
};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

ferroui_base::ferro_thread_local! {
    static INITIAL_SAMPLE: RefCell<String> = RefCell::new("pid".to_string());
    static INITIAL_WORKSPACE: RefCell<Option<String>> = const { RefCell::new(None) };
    static STUDIO_STATE: RefCell<Option<Rc<StudioAppState>>> = const { RefCell::new(None) };
    static STUDIO_OWNER: RefCell<Option<Owner>> = const { RefCell::new(None) };
}

#[repr(C)]
struct BrowserStudioApp {
    base: Application,
}
ferro_class!(BrowserStudioApp: Application);
ferro_impl_classes!(BrowserStudioApp: FerroObjectImpl);

impl NewApplication for BrowserStudioApp {
    fn new_application() -> Ref<Self> {
        instantiate(Self {
            base: Application::construct(),
        })
    }
}

impl ApplicationImpl for BrowserStudioApp {
    fn initialize(this: &Self) {
        Self::parent_initialize(this);
        let app_ref: Ref<Application> = this.to_ref().upcast();
        install_studio_themes(&app_ref);
    }

    fn on_framework_initialization_completed(this: &Self) {
        let app_ref: Ref<Application> = this.to_ref().upcast();
        let sample = INITIAL_SAMPLE.with(|s| s.borrow().clone());
        let workspace = INITIAL_WORKSPACE.with(|w| w.borrow().clone());

        if let Some(lifetime) = this.application_lifetime() {
            let state = StudioAppState::new(&sample, None);
            if let Some(ws) = workspace {
                state.controller.borrow_mut().apply_workspace_profile(&ws);
            }
            let (root_control, owner) = build_studio_shell(Rc::clone(&state), &app_ref).mount_root();

            if let Some(single_view) = lifetime.as_single_view_application_lifetime() {
                single_view.set_main_view(Some(root_control));
            }
            if let Some(top_level) = lifetime
                .as_single_top_level_application_lifetime()
                .and_then(|tl| tl.top_level())
            {
                *state.top_level.borrow_mut() = Some(top_level.clone());
                wire_global_shortcuts(&top_level, Rc::clone(&state));
            }

            STUDIO_OWNER.with(|slot| *slot.borrow_mut() = Some(owner));
            STUDIO_STATE.with(|slot| *slot.borrow_mut() = Some(state));
        }
        Self::parent_on_framework_initialization_completed(this);
    }
}

fn query_param<'a>(href: &'a str, key: &str) -> Option<&'a str> {
    let query = href.split_once('?')?.1.split('#').next()?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k.eq_ignore_ascii_case(key) && !v.is_empty() {
            return Some(v);
        }
    }
    None
}

fn parse_browser_options(href: &str) -> BrowserPlatformOptions {
    let mut options = BrowserPlatformOptions {
        renderer: BrowserRenderer::ProGpu,
        rendering_mode: vec![
            BrowserRenderingMode::WebGPU,
            BrowserRenderingMode::Software2D,
        ],
        ..Default::default()
    };
    if let Some(raw_modes) = query_param(href, "RenderingMode") {
        let modes: Vec<BrowserRenderingMode> = raw_modes
            .split(';')
            .filter_map(BrowserRenderingMode::parse)
            .collect();
        if !modes.is_empty() {
            options.rendering_mode = modes;
        }
    }
    if let Some(flag) = query_param(href, "PreferFileDialogPolyfill") {
        options.prefer_file_dialog_polyfill = flag.eq_ignore_ascii_case("true") || flag == "1";
    }
    if let Some(flag) = query_param(href, "RenderThread") {
        options.render_thread = !(flag.eq_ignore_ascii_case("false") || flag == "0");
    }
    options
}

fn active_top_level() -> Option<Ref<TopLevel>> {
    Application::current()?
        .application_lifetime()?
        .as_single_top_level_application_lifetime()?
        .top_level()
}

const INTER_ASSEMBLY: &str = "FerroUI.Fonts.Inter";

/// Registers an externally fetched Inter font file under `ferres://FerroUI.Fonts.Inter/Assets/...`
/// before `runMain` starts the FerroUI application, keeping font binaries out of the `.wasm` module.
#[wasm_bindgen(js_name = registerFontAsset)]
pub fn register_font_asset(asset_path: &str, bytes: Vec<u8>) {
    let leaked_path: &'static str = Box::leak(asset_path.to_owned().into_boxed_str());
    let leaked_bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    register_assets(INTER_ASSEMBLY, &[(leaked_path, leaked_bytes)]);
    if let Some(loader) = FerroLocator::current().get_service::<dyn IAssetLoader>() {
        loader.invalidate_assembly_cache(INTER_ASSEMBLY);
    }
}

/// Entry point invoked by `wwwroot/main.js` after the WebAssembly module and font assets are loaded.
#[wasm_bindgen(js_name = runMain)]
pub fn run_main(href: &str) {
    if STUDIO_STATE.with(|slot| slot.borrow().is_some()) {
        return;
    }

    if let Some(sample) = query_param(href, "Sample") {
        INITIAL_SAMPLE.with(|slot| *slot.borrow_mut() = sample.to_string());
    }
    if let Some(ws) = query_param(href, "Workspace") {
        INITIAL_WORKSPACE.with(|slot| *slot.borrow_mut() = Some(ws.replace("%20", " ")));
    }

    use ferroui_progpu::ProGpuApplicationExtensions;
    ferroui_browser::register_progpu_renderer(|builder| builder.use_progpu());
    let options = parse_browser_options(href);
    AppBuilder::configure::<BrowserStudioApp>()
        .configure_fonts(|fm: &Rc<FontManager>| {
            let collection: Rc<dyn IFontCollection> = Rc::new(EmbeddedFontCollection::new(
                UriRef::parse_absolute("fonts:Inter").expect("valid font collection key"),
                UriRef::parse_absolute("ferres://FerroUI.Fonts.Inter/Assets")
                    .expect("valid font source URI"),
            ));
            fm.add_font_collection(collection);
        })
        .with(Rc::new(browser_font_options()))
        .show_dockable_preview_on_drag(true)
        .set_drag_preview_opacity(0.76)
        .use_floating_dock_adorner(true)
        .enable_window_magnetism(true)
        .close_floating_windows_on_main_window_close(true)
        .use_managed_windows(true)
        .log_to_text_writer(std::io::stdout(), LogEventLevel::Warning, &[])
        .start_browser_app("out", Some(options));
}

/// Returns a JSON snapshot of the live Shadow CAD Studio state for browser verification and diagnostics.
#[wasm_bindgen(js_name = studioState)]
pub fn studio_state() -> String {
    let stats = RenderStatistics::current();
    let render_kind = match stats.frame_kind {
        RENDER_TARGET_KIND_WEB_GPU => "webgpu",
        RENDER_TARGET_KIND_WEB_GL => "webgl",
        RENDER_TARGET_KIND_SOFTWARE => "software",
        _ => "none",
    };
    let bounds = active_top_level().map(|tl| tl.bounds());
    STUDIO_STATE.with(|slot| {
        let Some(state) = slot.borrow().clone() else {
            return json!({ "ready": false }).to_string();
        };
        let ctrl = state.controller.borrow();
        let doc = ctrl.active_doc();
        let entity_count = doc.studio.current_snapshot().entity_ids.len();
        json!({
            "ready": true,
            "runtime": "ferroui-webassembly",
            "document": doc.title,
            "documents": ctrl.documents.len(),
            "entities": entity_count,
            "selection": doc.studio.selection.len(),
            "activeTool": format!("{:?}", ctrl.active_tool),
            "activePalette": format!("{:?}", ctrl.active_palette),
            "activeWorkspace": ctrl.active_workspace_name,
            "filletRadius": ctrl.aids.fillet_radius,
            "grid": ctrl.aids.grid,
            "commandLogCount": ctrl.command_log.len(),
            "renderFrames": stats.frames,
            "renderKind": render_kind,
            "viewportWidth": bounds.map(|b| b.width).unwrap_or(0.0),
            "viewportHeight": bounds.map(|b| b.height).unwrap_or(0.0),
        })
        .to_string()
    })
}

/// Executes a CAD command line in the live browser studio and returns the updated state JSON.
#[wasm_bindgen(js_name = studioExecuteCommand)]
pub fn studio_execute_command(cmd: &str) -> String {
    let state = STUDIO_STATE.with(|slot| slot.borrow().clone());
    if let Some(state) = state {
        state.execute_command(cmd);
    }
    studio_state()
}

/// Runs a multi-line `.scr` CAD script in the live browser studio and returns execution summary JSON.
#[wasm_bindgen(js_name = studioRunScript)]
pub fn studio_run_script(source: &str) -> String {
    let state = STUDIO_STATE.with(|slot| slot.borrow().clone());
    let Some(state) = state else {
        return json!({ "completed": false, "error": "Studio not initialized" }).to_string();
    };
    let res = state
        .controller
        .borrow_mut()
        .run_script_source("browser.scr", source);
    state.drain_pending_ui_actions();
    state.refresh();
    let entities = state
        .controller
        .borrow()
        .active_doc()
        .studio
        .current_snapshot()
        .entity_ids
        .len();
    json!({
        "completed": res.completed,
        "linesExecuted": res.lines_executed,
        "commandsExecuted": res.commands_executed,
        "errorCount": res.errors.len(),
        "entities": entities,
    })
    .to_string()
}

#[cfg(not(target_os = "emscripten"))]
fn main() {}
