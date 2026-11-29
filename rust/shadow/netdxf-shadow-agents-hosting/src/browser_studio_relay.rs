use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct BrowserStudioRelay {
    pub connected: bool,
    pub capacity: usize,
    pub names: Vec<String>,
    pub pending: BTreeMap<String, Value>,
    pub completed: BTreeMap<String, Value>,
}

impl BrowserStudioRelay {
    pub fn new(capacity: usize) -> Self {
        Self {
            connected: false,
            capacity: capacity.max(1),
            names: Vec::new(),
            pending: BTreeMap::new(),
            completed: BTreeMap::new(),
        }
    }

    pub fn route_prefix() -> &'static str {
        "/api/studio/relay"
    }

    #[inline]
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    #[inline]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn connect(&mut self) {
        self.connected = true;
    }

    pub fn stop(&mut self) {
        self.connected = false;
        self.pending.clear();
    }

    pub fn register_standard_tools(&mut self) {
        for &name in ShadowMcpTools::standard_tool_names() {
            if !self.names.iter().any(|n| n == name) {
                self.names.push(name.to_string());
            }
        }
    }

    pub fn enqueue(&mut self, request_id: impl Into<String>, payload: Value) -> Result<(), String> {
        if self.pending.len() >= self.capacity {
            return Err("Relay capacity exceeded".into());
        }
        self.pending.insert(request_id.into(), payload);
        Ok(())
    }

    pub fn complete(&mut self, request_id: &str, response: Value) -> bool {
        if self.pending.remove(request_id).is_some() {
            self.completed.insert(request_id.to_string(), response);
            true
        } else {
            false
        }
    }

    pub fn take_completed(&mut self, request_id: &str) -> Option<Value> {
        self.completed.remove(request_id)
    }

    pub fn cancel(&mut self, request_id: &str) -> bool {
        self.pending.remove(request_id).is_some()
    }

    pub fn tools(&self) -> &[String] {
        &self.names
    }

    pub fn execute(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        self.enqueue(tool, args.clone())?;
        Ok(serde_json::json!({ "tool": tool, "args": args }))
    }

    /// Executes an MCP tool live through the relay queue, recording request/response lifecycle.
    pub fn dispatch_mcp(
        &mut self,
        ctx: &ShadowMcpContext,
        request_id: &str,
        tool: &str,
        args: &Value,
    ) -> Result<Value, String> {
        if !self.connected {
            return Err("BrowserStudioRelay is not connected".into());
        }
        self.enqueue(request_id, serde_json::json!({ "tool": tool, "args": args }))?;
        match ShadowMcpTools::invoke(ctx, tool, args) {
            Ok(result) => {
                self.complete(request_id, result.clone());
                Ok(result)
            }
            Err(e) => {
                self.cancel(request_id);
                Err(e)
            }
        }
    }
}
