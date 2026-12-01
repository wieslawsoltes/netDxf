use crate::{BrowserCadRoutes, BrowserReply};
use netdxf_shadow_studio_core::StudioDocumentHub;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserRouteDescriptor {
    pub method: &'static str,
    pub pattern: &'static str,
}

/// Core browser/WASM Studio route table and dispatcher (`BrowserRoutes.cs`).
pub struct BrowserRoutes;

impl BrowserRoutes {
    pub fn descriptors() -> Vec<BrowserRouteDescriptor> {
        let mut list = vec![
            BrowserRouteDescriptor { method: "GET", pattern: "/api/health" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/browser/environment" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/state" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/render" },
            BrowserRouteDescriptor { method: "GET", pattern: "/api/graph" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/pick" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/select" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/delete" },
            BrowserRouteDescriptor { method: "POST", pattern: "/api/save" },
        ];
        list.extend(BrowserCadRoutes::descriptors());
        list
    }

    pub fn error_reply(status: u16, message: impl Into<String>) -> BrowserReply {
        let msg = message.into();
        BrowserReply {
            id: String::new(),
            ok: false,
            status,
            content_type: "application/json".into(),
            payload: json!({ "error": msg }),
            value: Value::Null,
            bytes: Vec::new(),
            error: Some(msg),
        }
    }

    pub fn dispatch(
        hub: &mut StudioDocumentHub,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> BrowserReply {
        match (method, path) {
            ("GET", "/api/health") => BrowserReply::json("", json!({ "status": "ok" })),
            ("GET", "/api/browser/environment") => BrowserReply::json(
                "",
                json!({
                    "runtime": "ferroui-rust-wasm",
                    "serverRequired": false,
                    "routeCount": Self::descriptors().len(),
                }),
            ),
            ("GET", "/api/state") => {
                if let Some(doc_id) = hub.documents().into_iter().next() {
                    if let Some(studio) = hub.studio(&doc_id) {
                        return BrowserReply::json(&doc_id, studio.cad_state());
                    }
                }
                Self::error_reply(404, "No active document.")
            }
            ("GET", "/api/graph") => {
                if let Some(doc_id) = hub.documents().into_iter().next() {
                    if let Some(studio) = hub.studio_mut(&doc_id) {
                        return BrowserReply::json(&doc_id, studio.graph());
                    }
                }
                Self::error_reply(404, "No active document.")
            }
            ("POST", "/api/save") => {
                if let Some(doc_id) = hub.documents().into_iter().next() {
                    return match hub.save(&doc_id, false) {
                        Ok(bytes) => BrowserReply::binary(&doc_id, "application/dxf", bytes),
                        Err(e) => Self::error_reply(500, e),
                    };
                }
                Self::error_reply(404, "No active document.")
            }
            _ => BrowserCadRoutes::dispatch(hub, method, path, body),
        }
    }
}
