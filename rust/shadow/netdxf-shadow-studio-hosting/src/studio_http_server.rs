use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_rendering::{RenderFrame, Viewport};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
use netdxf_shadow_studio_core::{CadNewDocumentRequest, StudioDocumentHub};
use netdxf_shadow_studio_ui::StudioWebAssets;
use netdxf_shadow_studio_wasm::BrowserRoutes;
use serde_json::{json, Value};

/// Simple HTTP response produced by [`StudioHttpServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioHttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl StudioHttpResponse {
    pub fn json(status: u16, value: &Value) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            reason: status_reason(status),
            content_type: "application/json; charset=utf-8".to_string(),
            body,
        }
    }

    pub fn text(status: u16, content_type: &str, text: String) -> Self {
        Self {
            status,
            reason: status_reason(status),
            content_type: content_type.to_string(),
            body: text.into_bytes(),
        }
    }

    pub fn binary(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            reason: status_reason(status),
            content_type: content_type.to_string(),
            body,
        }
    }
}

/// Real multi-document HTTP/1.1 Studio server over `std::net::TcpListener`.
///
/// Serves the Studio web UI (`/`), CAD rendering (`/api/cad/render`), document hub APIs,
/// shadow graph/state inspection, DXF save/open, and MCP agent tool invocation.
pub struct StudioHttpServer {
    listener: TcpListener,
    hub: Arc<Mutex<StudioDocumentHub>>,
    backend: Arc<SkiaRenderBackend>,
}

/// Handle to a background [`StudioHttpServer`] thread that shuts down cleanly on [`shutdown`](Self::shutdown) or drop.
pub struct StudioHttpServerHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl StudioHttpServerHandle {
    /// Returns the bound local socket address.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Signals the server thread to stop and joins it.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for StudioHttpServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl StudioHttpServer {
    /// Binds a new HTTP server on `addr` (e.g. `"127.0.0.1:8080"` or `"127.0.0.1:0"`).
    pub fn bind(addr: &str, hub: StudioDocumentHub) -> std::io::Result<Self> {
        let listener = TcpListener::bind(addr)?;
        Ok(Self {
            listener,
            hub: Arc::new(Mutex::new(hub)),
            backend: Arc::new(SkiaRenderBackend::new()),
        })
    }

    /// Returns the bound local socket address.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Returns a shared handle to the underlying document hub.
    pub fn hub(&self) -> Arc<Mutex<StudioDocumentHub>> {
        Arc::clone(&self.hub)
    }

    /// Accepts and handles a single HTTP/1.1 connection synchronously.
    pub fn serve_one(&self) -> std::io::Result<()> {
        let (stream, _) = self.listener.accept()?;
        handle_connection(stream, &self.hub, &self.backend)
    }

    /// Runs the HTTP accept loop on a background thread and returns a stoppable handle.
    pub fn spawn(self) -> std::io::Result<StudioHttpServerHandle> {
        let addr = self.listener.local_addr()?;
        self.listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let hub = self.hub;
        let backend = self.backend;
        let listener = self.listener;

        let join = thread::spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if stop_flag.load(Ordering::SeqCst) {
                            break;
                        }
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = handle_connection(stream, &hub, &backend);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(StudioHttpServerHandle {
            addr,
            stop,
            join: Some(join),
        })
    }

    /// Dispatches an HTTP request directly against `hub` without opening a socket.
    pub fn dispatch_request(
        hub: &mut StudioDocumentHub,
        backend: &SkiaRenderBackend,
        method: &str,
        target: &str,
        body: &[u8],
    ) -> StudioHttpResponse {
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p, q),
            None => (target, ""),
        };
        let doc_param = query_param(query, "doc");
        let layout_param = query_param(query, "layout").unwrap_or_else(|| "Model".to_string());
        let json_body: Option<Value> = if body.is_empty() {
            None
        } else {
            serde_json::from_slice(body).ok()
        };

        match (method, path) {
            ("GET", "/") | ("GET", "/index.html") => StudioHttpResponse::text(
                200,
                "text/html; charset=utf-8",
                StudioWebAssets::index_html().to_string(),
            ),
            ("GET", "/studio.axaml") => StudioHttpResponse::text(
                200,
                "application/xml; charset=utf-8",
                StudioWebAssets::ferro_xaml().to_string(),
            ),
            ("GET", "/api/documents") => {
                StudioHttpResponse::json(200, &json!({ "documents": hub.documents() }))
            }
            ("POST", "/api/documents/new") => {
                let req: CadNewDocumentRequest = json_body
                    .as_ref()
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_else(|| CadNewDocumentRequest {
                        name: format!("doc-{}", hub.documents().len() + 1),
                        sample: Some("line".to_string()),
                        demo: true,
                    });
                let id = if req.name.is_empty() {
                    format!("doc-{}", hub.documents().len() + 1)
                } else {
                    req.name.clone()
                };
                let sample = req.sample.as_deref().unwrap_or("line");
                let studio = hub.open_sample(id.clone(), sample);
                StudioHttpResponse::json(
                    201,
                    &json!({
                        "documentId": id,
                        "revision": studio.current_snapshot().revision,
                        "layers": studio.layers(),
                    }),
                )
            }
            ("POST", "/api/documents/open") => {
                let id = doc_param.unwrap_or_else(|| format!("doc-{}", hub.documents().len() + 1));
                match hub.load(id.clone(), body) {
                    Ok(studio) => StudioHttpResponse::json(
                        201,
                        &json!({
                            "documentId": id,
                            "revision": studio.current_snapshot().revision,
                            "entityCount": studio.current_snapshot().objects.len(),
                        }),
                    ),
                    Err(e) => StudioHttpResponse::json(400, &json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/documents/close") => {
                let id = doc_param.or_else(|| {
                    json_body
                        .as_ref()
                        .and_then(|v| v.get("documentId"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                match id {
                    Some(doc_id) => StudioHttpResponse::json(
                        200,
                        &json!({ "documentId": doc_id, "closed": hub.close(&doc_id) }),
                    ),
                    None => StudioHttpResponse::json(
                        400,
                        &json!({ "error": "Missing documentId parameter." }),
                    ),
                }
            }
            ("GET", "/api/cad/render") => {
                let doc_id = doc_param.or_else(|| hub.documents().into_iter().next());
                let Some(id) = doc_id else {
                    return StudioHttpResponse::json(404, &json!({ "error": "No open document." }));
                };
                let Some(studio) = hub.studio_mut(&id) else {
                    return StudioHttpResponse::json(
                        404,
                        &json!({ "error": format!("Unknown document '{id}'.") }),
                    );
                };
                let scene = studio.compile_render_scene(&layout_param);
                let mut viewport = Viewport::default();
                if !scene.bounds.is_empty() {
                    viewport.center = scene.bounds.center();
                    let w = scene.bounds.width().max(1e-6);
                    let h = scene.bounds.height().max(1e-6);
                    let zx = (viewport.width * 0.9) / w;
                    let zy = (viewport.height * 0.9) / h;
                    viewport.zoom = zx.min(zy).clamp(1e-4, 1e6);
                }
                let frame = RenderFrame {
                    viewport,
                    background_argb: 0xFF18_1A1F,
                    device_pixel_ratio: 1.0,
                    ..Default::default()
                };
                let svg = backend.render_svg(&scene, &frame);
                StudioHttpResponse::text(200, "image/svg+xml; charset=utf-8", svg)
            }
            ("GET", "/api/save") => {
                let doc_id = doc_param.or_else(|| hub.documents().into_iter().next());
                let Some(id) = doc_id else {
                    return StudioHttpResponse::json(404, &json!({ "error": "No open document." }));
                };
                let is_binary = query_param(query, "binary")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                match hub.save(&id, is_binary) {
                    Ok(bytes) => StudioHttpResponse::binary(200, "application/dxf", bytes),
                    Err(e) => StudioHttpResponse::json(500, &json!({ "error": e })),
                }
            }
            ("GET", "/api/studio/agents") => StudioHttpResponse::json(
                200,
                &json!({
                    "tools": ShadowMcpTools::standard_tool_names(),
                    "documents": hub.documents(),
                }),
            ),
            ("POST", "/api/studio/agents/call") => {
                let Some(req) = json_body.as_ref() else {
                    return StudioHttpResponse::json(
                        400,
                        &json!({ "error": "Expected JSON body { tool, arguments }." }),
                    );
                };
                let Some(tool) = req.get("tool").and_then(Value::as_str) else {
                    return StudioHttpResponse::json(
                        400,
                        &json!({ "error": "Missing 'tool' string field." }),
                    );
                };
                let doc_id = req
                    .get("documentId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or(doc_param)
                    .or_else(|| hub.documents().into_iter().next());
                let Some(id) = doc_id else {
                    return StudioHttpResponse::json(404, &json!({ "error": "No open document." }));
                };
                let Some(studio) = hub.studio(&id) else {
                    return StudioHttpResponse::json(
                        404,
                        &json!({ "error": format!("Unknown document '{id}'.") }),
                    );
                };
                let ctx = ShadowMcpContext::new(studio.current_snapshot());
                let args = req.get("arguments").cloned().unwrap_or(Value::Null);
                match ShadowMcpTools::invoke(&ctx, tool, &args) {
                    Ok(result) => StudioHttpResponse::json(200, &json!({ "ok": true, "result": result })),
                    Err(e) => StudioHttpResponse::json(400, &json!({ "ok": false, "error": e })),
                }
            }
            _ => {
                let reply = BrowserRoutes::dispatch(hub, method, path, json_body.as_ref());
                if !reply.bytes.is_empty() {
                    StudioHttpResponse::binary(reply.status, &reply.content_type, reply.bytes)
                } else {
                    StudioHttpResponse::json(reply.status, &reply.payload)
                }
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    hub: &Arc<Mutex<StudioDocumentHub>>,
    backend: &SkiaRenderBackend,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return write_http_response(
            &mut stream,
            &StudioHttpResponse::json(400, &json!({ "error": "Malformed HTTP request line." })),
        );
    }
    let method = parts[0];
    let target = parts[1];

    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("Content-Length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0).min(16 * 1024 * 1024);
            }
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    let response = {
        let mut guard = hub
            .lock()
            .map_err(|_| std::io::Error::other("StudioDocumentHub mutex poisoned"))?;
        StudioHttpServer::dispatch_request(&mut guard, backend, method, target, &body)
    };
    write_http_response(&mut stream, &response)
}

fn write_http_response(stream: &mut TcpStream, resp: &StudioHttpResponse) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        resp.status,
        resp.reason,
        resp.content_type,
        resp.body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&resp.body)?;
    stream.flush()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    }
}
