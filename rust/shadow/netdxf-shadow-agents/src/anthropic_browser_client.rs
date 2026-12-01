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

    /// Extracts all `tool_use` content blocks from a non-streaming Anthropic Messages payload.
    pub fn extract_tool_uses(response: &Value) -> Vec<AnthropicToolUse> {
        response
            .get("content")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                    .map(|b| AnthropicToolUse {
                        id: b
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: b
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        input: b.get("input").cloned().unwrap_or_else(|| json!({})),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Parses an Anthropic Messages Server-Sent Events (SSE) stream into typed events.
    pub fn parse_sse_stream(sse_payload: &str) -> Vec<AnthropicSseEvent> {
        let mut events = Vec::new();
        let mut current_event: Option<String> = None;
        let mut data_lines: Vec<&str> = Vec::new();

        let flush = |events: &mut Vec<AnthropicSseEvent>,
                     ev: &mut Option<String>,
                     lines: &mut Vec<&str>| {
            if lines.is_empty() && ev.is_none() {
                return;
            }
            let raw_data = lines.join("\n");
            let event_type = ev.take().unwrap_or_else(|| "message".to_string());
            lines.clear();
            if raw_data.is_empty() || raw_data == "[DONE]" {
                return;
            }
            let data = serde_json::from_str::<Value>(&raw_data)
                .unwrap_or_else(|_| Value::String(raw_data.clone()));
            events.push(AnthropicSseEvent {
                event_type,
                data,
                raw_data,
            });
        };

        for raw_line in sse_payload.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                flush(&mut events, &mut current_event, &mut data_lines);
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("event:") {
                current_event = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
            }
        }
        flush(&mut events, &mut current_event, &mut data_lines);
        events
    }

    /// Accumulates all `text_delta` chunks across a parsed SSE stream.
    pub fn accumulate_sse_text(events: &[AnthropicSseEvent]) -> String {
        let mut out = String::new();
        for ev in events {
            if ev.event_type == "content_block_delta"
                || ev.data.get("type").and_then(Value::as_str) == Some("content_block_delta")
            {
                if let Some(delta) = ev.data.get("delta") {
                    if delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                        if let Some(t) = delta.get("text").and_then(Value::as_str) {
                            out.push_str(t);
                        }
                    }
                }
            }
        }
        out
    }

    /// Reconstructs streamed `tool_use` blocks from `content_block_start` / `input_json_delta` SSE events.
    pub fn accumulate_sse_tool_uses(events: &[AnthropicSseEvent]) -> Vec<AnthropicToolUse> {
        let mut active: std::collections::BTreeMap<usize, (String, String, String)> =
            std::collections::BTreeMap::new();
        let mut completed = Vec::new();

        for ev in events {
            let kind = ev
                .data
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or(ev.event_type.as_str());
            let idx = ev
                .data
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            match kind {
                "content_block_start" => {
                    if let Some(block) = ev.data.get("content_block") {
                        if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let id = block
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string();
                            let name = block
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string();
                            active.insert(idx, (id, name, String::new()));
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(delta) = ev.data.get("delta") {
                        if delta.get("type").and_then(Value::as_str) == Some("input_json_delta") {
                            if let Some(partial) =
                                delta.get("partial_json").and_then(Value::as_str)
                            {
                                if let Some(entry) = active.get_mut(&idx) {
                                    entry.2.push_str(partial);
                                }
                            }
                        }
                    }
                }
                "content_block_stop" => {
                    if let Some((id, name, json_buf)) = active.remove(&idx) {
                        let input = if json_buf.trim().is_empty() {
                            json!({})
                        } else {
                            serde_json::from_str(&json_buf).unwrap_or_else(|_| json!({}))
                        };
                        completed.push(AnthropicToolUse { id, name, input });
                    }
                }
                _ => {}
            }
        }
        for (_, (id, name, json_buf)) in active {
            let input = if json_buf.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&json_buf).unwrap_or_else(|_| json!({}))
            };
            completed.push(AnthropicToolUse { id, name, input });
        }
        completed
    }
}

/// Single parsed Server-Sent Event from the Anthropic Messages streaming API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnthropicSseEvent {
    pub event_type: String,
    pub data: Value,
    pub raw_data: String,
}

/// Extracted `tool_use` request block from an Anthropic response or SSE stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnthropicToolUse {
    pub id: String,
    pub name: String,
    pub input: Value,
}
