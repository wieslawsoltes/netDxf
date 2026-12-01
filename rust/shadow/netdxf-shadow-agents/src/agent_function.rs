use netdxf_shadow_mcp::McpToolDefinition;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Wraps an [`McpToolDefinition`] as a model-callable function declaration (`AgentFunction.cs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentFunction {
    pub name: String,
    pub description: String,
    pub json_schema: Value,
    pub context_bytes: usize,
    pub additional_properties: BTreeMap<String, Value>,
}

impl AgentFunction {
    pub fn from_mcp_tool(definition: &McpToolDefinition) -> Self {
        let schema_bytes = definition.input_schema.to_string().len();
        let desc_bytes = definition.description.len();
        let mut additional = BTreeMap::new();
        additional.insert("strict".to_string(), Value::Bool(false));
        Self {
            name: definition.name.clone(),
            description: definition.description.clone(),
            json_schema: definition.input_schema.clone(),
            context_bytes: schema_bytes + desc_bytes + 128,
            additional_properties: additional,
        }
    }
}
