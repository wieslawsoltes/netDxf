#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{ObjectId, ShadowSnapshot};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::{json, Value};
#[allow(unused_imports)]
use std::collections::BTreeMap;
#[allow(unused_imports)]
use std::sync::Arc;

/// Stateful Model Context Protocol JSON-RPC 2.0 session supporting tools, resources, prompts,
/// and live `ShadowMcpContext` tool execution (`McpJsonRpcSession.cs`).
pub struct McpJsonRpcSession {
    pub registry: McpToolRegistry,
    pub context: Option<ShadowMcpContext>,
    pub initialized: bool,
}

impl McpJsonRpcSession {
    pub fn new(registry: McpToolRegistry) -> Self {
        Self {
            registry,
            context: None,
            initialized: false,
        }
    }

    pub fn with_context(registry: McpToolRegistry, context: ShadowMcpContext) -> Self {
        Self {
            registry,
            context: Some(context),
            initialized: false,
        }
    }

    pub fn process_async(&self, request: &Value) -> Value {
        self.handle_request(request)
    }

    pub fn handle_request(&self, request: &Value) -> Value {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("");
        let params = request.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "serverInfo": ShadowMcpIdentity::default(),
                    "instructions": ShadowMcpServer::INSTRUCTIONS,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    }
                }
            }),
            "ping" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {}
            }),
            "tools/list" => {
                let mut tools = self.registry.list();
                if self.context.is_some() {
                    for &name in ShadowMcpTools::standard_tool_names() {
                        if !tools.iter().any(|t| t.name == name) {
                            tools.push(McpToolDefinition {
                                name: name.to_string(),
                                description: format!("Standard netDxf Shadow MCP tool '{name}'"),
                                input_schema: json!({ "type": "object" }),
                            });
                        }
                    }
                }
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "tools": tools }
                })
            }
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                if self.registry.list().iter().any(|t| t.name == name) {
                    let res = self.registry.call(name, &args);
                    return json!({ "jsonrpc": "2.0", "id": id, "result": res });
                }
                if let Some(ref ctx) = self.context {
                    return match ShadowMcpTools::invoke(ctx, name, &args) {
                        Ok(result) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": result.to_string() }],
                                "structuredContent": result
                            }
                        }),
                        Err(e) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": e }
                        }),
                    };
                }
                let res = self.registry.call(name, &args);
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": res
                })
            }
            "resources/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "resources": [
                        {
                            "uri": "shadow://document/summary",
                            "name": "Document Summary",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "shadow://document/layers",
                            "name": "Drawing Layers",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "shadow://dxf/types",
                            "name": "DXF Type Catalog",
                            "mimeType": "application/json"
                        }
                    ]
                }
            }),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                let content = match uri {
                    "shadow://document/summary" => self
                        .context
                        .as_ref()
                        .map(ShadowMcpContext::document_summary)
                        .unwrap_or_else(|| json!({ "error": "No document loaded" })),
                    "shadow://document/layers" => self
                        .context
                        .as_ref()
                        .map(ShadowMcpToolsDrawing::list_layers)
                        .unwrap_or_else(|| json!({ "layers": [] })),
                    "shadow://dxf/types" => {
                        let types: Vec<&str> =
                            DxfTypeCatalog::types().iter().map(|t| t.full_name).collect();
                        json!({ "types": types })
                    }
                    _ => {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": format!("Unknown resource URI: {uri}") }
                        });
                    }
                };
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "contents": [{
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": content.to_string()
                        }]
                    }
                })
            }
            "prompts/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "prompts": [
                        {
                            "name": "cad-audit",
                            "description": "Audit drawing layers, entity statistics, and orphan objects."
                        }
                    ]
                }
            }),
            "prompts/get" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                if name == "cad-audit" {
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "description": "Audit drawing health",
                            "messages": [{
                                "role": "user",
                                "content": {
                                    "type": "text",
                                    "text": "Call shadow.document.summary, shadow.drawing.stats, and shadow.graph.orphans and summarize any issues."
                                }
                            }]
                        }
                    })
                } else {
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32602, "message": format!("Unknown prompt: {name}") }
                    })
                }
            }
            "shutdown" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": Value::Null
            }),
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        }
    }
}
