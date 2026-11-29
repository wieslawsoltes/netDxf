use crate::{AgentFunction, AgentMessageRecord};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Browser-compatible Anthropic Messages API request/response codec (`AnthropicBrowserClient.cs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnthropicBrowserClient {
    pub endpoint: String,
    pub api_version: String,
    pub model: String,
    pub max_tokens: u32,
}

impl Default for AnthropicBrowserClient {
    fn default() -> Self {
        Self {
            endpoint: "https://api.anthropic.com/v1/messages".to_string(),
            api_version: "2023-06-01".to_string(),
            model: "claude-sonnet-4-20250514".to_string(),
            max_tokens: 4096,
        }
    }
}

impl AnthropicBrowserClient {
    pub fn build_headers(&self, api_key: &str) -> Vec<(&'static str, String)> {
        vec![
            ("x-api-key", api_key.to_string()),
            ("anthropic-version", self.api_version.clone()),
            ("anthropic-dangerous-direct-browser-access", "true".to_string()),
            ("content-type", "application/json".to_string()),
        ]
    }

    pub fn build_request_body(
        &self,
        system: Option<&str>,
        messages: &[AgentMessageRecord],
        tools: &[AgentFunction],
        stream: bool,
    ) -> Value {
        let wire_messages: Vec<Value> = messages
            .iter()
            .filter(|m| m.role != "system")
            .map(|m| {
                let text: String = m
                    .content
                    .iter()
                    .map(|c| c.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                json!({ "role": m.role, "content": text })
            })
            .collect();
        let wire_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.json_schema,
                })
            })
            .collect();

        let mut body = json!({
            "model": self.model,
            "max_tokens": self.max_tokens,
            "stream": stream,
            "messages": wire_messages,
        });
        if let Some(sys) = system.filter(|s| !s.trim().is_empty()) {
            body["system"] = Value::String(sys.to_string());
        }
        if !wire_tools.is_empty() {
            body["tools"] = Value::Array(wire_tools);
        }
        body
    }

    /// Extracts concatenated assistant text blocks from an Anthropic Messages JSON payload.
    pub fn extract_text(response: &Value) -> String {
        response
            .get("content")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default()
    }
}
