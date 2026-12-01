use netdxf_shadow_mcp::{McpToolDefinition, ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_studio_core::{Studio, StudioAgentRouteTools};
use serde_json::{json, Value};

/// Bridges browser/in-process MCP tool catalog discovery and execution against a live [`Studio`]
/// (`StudioAgentBrowserMcp.cs`).
pub struct StudioAgentBrowserMcp;

impl StudioAgentBrowserMcp {
    pub fn catalog() -> Vec<McpToolDefinition> {
        let mut defs: Vec<McpToolDefinition> = ShadowMcpTools::standard_tool_names()
            .iter()
            .map(|&name| McpToolDefinition {
                name: name.to_string(),
                description: format!("Shadow Studio MCP tool '{name}'."),
                input_schema: json!({ "type": "object" }),
            })
            .collect();
        defs.push(McpToolDefinition {
            name: "studio_routes".to_string(),
            description: "List available Studio API routes.".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        });
        defs.push(McpToolDefinition {
            name: "studio_state".to_string(),
            description: "Read current Studio document state and revision.".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        });
        defs
    }

    pub fn invoke(studio: &Studio, name: &str, arguments: &Value) -> Result<Value, String> {
        match name {
            "studio_routes" => Ok(json!({
                "routes": [
                    "/api/health",
                    "/api/state",
                    "/api/graph",
                    "/api/cad/documents",
                    "/api/cad/{id}/state",
                    "/api/cad/{id}/command",
                    "/api/cad/{id}/health",
                ]
            })),
            "studio_state" => Ok(studio.cad_state()),
            "studio_request" => {
                let path = arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "Missing path".to_string())?;
                if !StudioAgentRouteTools::is_studio_path(path) {
                    return Err("Use a path from studio_routes.".into());
                }
                Ok(json!({ "ok": true, "path": path, "revision": studio.cad_revision() }))
            }
            other => {
                let ctx = ShadowMcpContext::new(studio.current_snapshot());
                ShadowMcpTools::invoke(&ctx, other, arguments)
            }
        }
    }
}
