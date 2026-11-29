use crate::{BrowserRequest, BrowserRoutes};
use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_rendering::{RenderFrame, Viewport};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
use netdxf_shadow_studio_core::StudioDocumentHub;
use serde_json::{json, Value};

/// Browser / WebAssembly Studio runtime entry point.
///
/// When compiled with `--features wasm-bindgen-export`, this struct and its methods are exported
/// directly to JavaScript/TypeScript via `wasm-bindgen`. In standard Rust builds it can also be
/// driven directly in headless integration tests.
#[cfg_attr(
    feature = "wasm-bindgen-export",
    wasm_bindgen::prelude::wasm_bindgen
)]
pub struct WasmStudioRuntime {
    hub: StudioDocumentHub,
    active_doc: String,
    backend: SkiaRenderBackend,
}

impl Default for WasmStudioRuntime {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(
    feature = "wasm-bindgen-export",
    wasm_bindgen::prelude::wasm_bindgen
)]
impl WasmStudioRuntime {
    #[cfg_attr(feature = "wasm-bindgen-export", wasm_bindgen::prelude::wasm_bindgen(constructor))]
    pub fn new() -> Self {
        let mut hub = StudioDocumentHub::default();
        hub.open_sample("doc-1", "line");
        Self {
            hub,
            active_doc: "doc-1".to_string(),
            backend: SkiaRenderBackend::new(),
        }
    }

    /// Loads one of the built-in samples (`line`, `blocks`, `hatch`, `pid`, `electrical`, `piping`)
    /// and returns a JSON summary of the active document.
    pub fn open_sample(&mut self, sample: &str) -> String {
        let id = format!("sample-{sample}");
        self.hub.open_sample(id.clone(), sample);
        self.active_doc = id;
        self.summary_json()
    }

    /// Loads an ASCII or Binary DXF file from raw bytes into the WASM runtime.
    pub fn load_dxf(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.hub
            .load(name.to_string(), bytes)
            .map_err(|e| format!("Failed to load DXF '{name}': {e}"))?;
        self.active_doc = name.to_string();
        Ok(self.summary_json())
    }

    /// Dispatches a JSON-encoded [`BrowserRequest`] against [`BrowserRoutes`] and returns a JSON
    /// [`crate::BrowserReply`].
    pub fn dispatch_json(&mut self, request_json: &str) -> String {
        let req: BrowserRequest = match serde_json::from_str(request_json) {
            Ok(r) => r,
            Err(e) => {
                let err = BrowserRoutes::error_reply(400, format!("Invalid BrowserRequest JSON: {e}"));
                return serde_json::to_string(&err).unwrap_or_else(|_| "{}".to_string());
            }
        };
        let method = if req.method.is_empty() { "GET" } else { req.method.as_str() };
        let path = if !req.path.is_empty() {
            req.path.as_str()
        } else {
            req.route.as_str()
        };
        let body = if !req.payload.is_null() {
            Some(req.payload.clone())
        } else {
            req.body
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
        };
        let mut reply = BrowserRoutes::dispatch(&mut self.hub, method, path, body.as_ref());
        if !req.id.is_empty() {
            reply.id = req.id;
        }
        serde_json::to_string(&reply).unwrap_or_else(|_| "{}".to_string())
    }

    /// Compiles the active layout (`Model`) and renders an SVG string via `SkiaRenderBackend`.
    pub fn render_svg(&mut self, width: f64, height: f64) -> String {
        let Some(studio) = self.hub.studio_mut(&self.active_doc) else {
            return "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_string();
        };
        let scene = studio.compile_render_scene("Model");
        let mut viewport = Viewport {
            width: width.max(1.0),
            height: height.max(1.0),
            ..Viewport::default()
        };
        if !scene.bounds.is_empty() {
            viewport.center = scene.bounds.center();
            let bw = scene.bounds.width().max(1e-6);
            let bh = scene.bounds.height().max(1e-6);
            let zx = (viewport.width * 0.9) / bw;
            let zy = (viewport.height * 0.9) / bh;
            viewport.zoom = zx.min(zy).clamp(1e-4, 1e6);
        }
        let frame = RenderFrame {
            viewport,
            ..RenderFrame::default()
        };
        self.backend.render_svg(&scene, &frame)
    }

    /// Saves the active drawing to an ASCII DXF string.
    pub fn save_dxf_ascii(&mut self) -> Result<String, String> {
        let bytes = self.hub.save(&self.active_doc, false)?;
        String::from_utf8(bytes).map_err(|e| format!("Invalid UTF-8 in ASCII DXF output: {e}"))
    }

    /// Returns a JSON array listing all standard Shadow MCP tools available in-browser.
    pub fn list_tools(&self) -> String {
        serde_json::to_string(&ShadowMcpTools::standard_tool_names())
            .unwrap_or_else(|_| "[]".to_string())
    }

    /// Invokes a standard Shadow MCP tool against the active document snapshot.
    pub fn call_tool(&self, name: &str, args_json: &str) -> String {
        let Some(studio) = self.hub.studio(&self.active_doc) else {
            return json!({ "error": "No active document" }).to_string();
        };
        let args: Value = if args_json.trim().is_empty() {
            json!({})
        } else {
            match serde_json::from_str(args_json) {
                Ok(v) => v,
                Err(e) => return json!({ "error": format!("Invalid arguments JSON: {e}") }).to_string(),
            }
        };
        let ctx = ShadowMcpContext::new(studio.current_snapshot());
        match ShadowMcpTools::invoke(&ctx, name, &args) {
            Ok(v) => v.to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        }
    }

    /// Returns a JSON summary of the active document.
    pub fn summary_json(&self) -> String {
        let Some(studio) = self.hub.studio(&self.active_doc) else {
            return json!({ "error": "No active document" }).to_string();
        };
        let ctx = ShadowMcpContext::new(studio.current_snapshot());
        ctx.document_summary().to_string()
    }
}
