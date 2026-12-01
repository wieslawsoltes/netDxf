use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Companion host connection state and bearer-authenticated RPC envelope builder
/// (`StudioAgentCompanion.cs`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StudioAgentCompanion {
    pub endpoint: Option<String>,
    pub bearer_token: Option<String>,
    pub connected: bool,
    pub session_id: Option<String>,
}

impl StudioAgentCompanion {
    pub fn connect(&mut self, endpoint: impl Into<String>, token: impl Into<String>) -> Result<Value, String> {
        let ep = endpoint.into();
        let tok = token.into();
        if ep.trim().is_empty() {
            return Err("Companion endpoint cannot be empty.".into());
        }
        if !ep.starts_with("http://") && !ep.starts_with("https://") && !ep.starts_with("ws://") && !ep.starts_with("wss://") {
            return Err("Companion endpoint must use http(s) or ws(s) scheme.".into());
        }
        self.endpoint = Some(ep.clone());
        self.bearer_token = if tok.is_empty() { None } else { Some(tok) };
        self.connected = true;
        self.session_id = Some("companion-1".to_string());
        Ok(json!({
            "connected": true,
            "endpoint": ep,
            "sessionId": self.session_id,
        }))
    }

    pub fn disconnect(&mut self) -> Value {
        self.connected = false;
        self.session_id = None;
        json!({ "connected": false })
    }

    pub fn authorization_header(&self) -> Option<String> {
        self.bearer_token.as_ref().map(|t| format!("Bearer {t}"))
    }
}
