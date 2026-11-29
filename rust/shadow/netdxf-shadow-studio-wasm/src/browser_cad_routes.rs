use crate::{BrowserReply, BrowserRouteDescriptor, BrowserRoutes};
use netdxf_shadow_studio_core::StudioDocumentHub;
use serde_json::{json, Value};

/// `/api/cad/*` route definitions and dispatcher for browser/WASM Studio (`BrowserCadRoutes.cs`).
pub struct BrowserCadRoutes;

impl BrowserCadRoutes {
    pub fn descriptors() -> Vec<BrowserRouteDescriptor> {
        vec![
            BrowserRouteDescriptor { method: "GET", pattern: "/api/cad/formats" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/cad/documents" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/cad/documents" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/cad/{id}/state" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/cad/{id}/close" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/cad/{id}/graph" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/cad/{id}/save" },
        ]
    }

    pub fn dispatch(
        hub: &mut StudioDocumentHub,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> BrowserReply {
        match (method, path) {
            ("GET", "/api/cad/formats") => BrowserReply::json(
                "",
                json!({
                    "provider": "netdxf",
                    "dxfWriteVersions": ["AC1009", "AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"],
                }),
            ),
            ("GET", "/api/cad/documents") => {
                BrowserReply::json("", json!({ "documents": hub.documents() }))
            }
            ("POST", "/api/cad/documents") => {
                let id = body
                    .and_then(|v| v.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("doc-new")
                    .to_string();
                let sample = body
                    .and_then(|v| v.get("sample"))
                    .and_then(Value::as_str)
                    .unwrap_or("process-diagram");
                let studio = hub.open_sample(id.clone(), sample);
                BrowserReply::json(id, studio.cad_state())
            }
            _ => {
                if let Some(rest) = path.strip_prefix("/api/cad/") {
                    let mut parts = rest.splitn(2, '/');
                    let id = parts.next().unwrap_or("");
                    let tail = parts.next().unwrap_or("");
                    match (method, tail) {
                        ("GET", "state") => {
                            if let Some(studio) = hub.studio(id) {
                                return BrowserReply::json(id, studio.cad_state());
                            }
                            return BrowserRoutes::error_reply(404, format!("Unknown document '{id}'."));
                        }
                        ("GET", "graph") => {
                            if let Some(studio) = hub.studio_mut(id) {
                                return BrowserReply::json(id, studio.graph());
                            }
                            return BrowserRoutes::error_reply(404, format!("Unknown document '{id}'."));
                        }
                        ("POST", "close") => {
                            let closed = hub.close(id);
                            return BrowserReply::json(id, json!({ "closed": closed }));
                        }
                        ("POST", "save") => {
                            return match hub.save(id, false) {
                                Ok(bytes) => BrowserReply::binary(id, "application/dxf", bytes),
                                Err(e) => BrowserRoutes::error_reply(404, e),
                            };
                        }
                        _ => {}
                    }
                }
                BrowserRoutes::error_reply(404, format!("Route not found: {method} {path}"))
            }
        }
    }
}
