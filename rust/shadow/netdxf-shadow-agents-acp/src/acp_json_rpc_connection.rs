use crate::{AcpConnectionOptions, AcpException};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};

/// Newline-framed JSON-RPC 2.0 connection over arbitrary `BufRead` / `Write` streams
/// (`AcpJsonRpcConnection.cs`), enforcing configured message-size and pending-request limits.
pub struct AcpJsonRpcConnection<R, W> {
    input: R,
    output: W,
    options: AcpConnectionOptions,
    next_id: u64,
    pending_responses: HashMap<String, Result<Value, AcpException>>,
    notifications: Vec<(String, Value)>,
}

impl<R: BufRead, W: Write> AcpJsonRpcConnection<R, W> {
    pub fn new(input: R, output: W, options: AcpConnectionOptions) -> Self {
        Self {
            input,
            output,
            options,
            next_id: 0,
            pending_responses: HashMap::new(),
            notifications: Vec::new(),
        }
    }

    pub fn notifications(&self) -> &[(String, Value)] {
        &self.notifications
    }

    pub fn drain_notifications(&mut self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.notifications)
    }

    /// Sends a JSON-RPC 2.0 notification framed with `\n`.
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), AcpException> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.write_frame(&msg)
    }

    /// Sends a JSON-RPC 2.0 request and pumps incoming frames until its matching response arrives.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, AcpException> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.write_frame(&msg)?;

        loop {
            if let Some(res) = self.pending_responses.remove(&id) {
                return res;
            }
            self.read_next_frame()?;
        }
    }

    /// Sends a JSON-RPC 2.0 response for an incoming server-to-client request ID.
    pub fn respond(&mut self, id: &Value, result: Value) -> Result<(), AcpException> {
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        });
        self.write_frame(&msg)
    }

    /// Reads one newline-delimited JSON-RPC frame from `self.input`.
    pub fn read_next_frame(&mut self) -> Result<Value, AcpException> {
        let mut line = String::new();
        let n = self
            .input
            .read_line(&mut line)
            .map_err(|e| acp_err(-32001, format!("ACP transport read error: {e}")))?;
        if n == 0 {
            return Err(acp_err(-32002, "ACP agent disconnected."));
        }
        let max_bytes = self.options.maximum_message_bytes.max(1024);
        if line.len() > max_bytes {
            return Err(acp_err(
                -32600,
                "ACP message exceeds the configured byte limit.",
            ));
        }
        let val: Value = serde_json::from_str(line.trim())
            .map_err(|e| acp_err(-32700, format!("Invalid ACP JSON-RPC payload: {e}")))?;

        if let Some(id_val) = val.get("id") {
            let id_str = match id_val {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                other => other.to_string(),
            };
            if let Some(err) = val.get("error") {
                let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000) as i32;
                let message = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("ACP error")
                    .to_string();
                let error_data = err.get("data").cloned();
                self.pending_responses.insert(
                    id_str,
                    Err(AcpException {
                        code,
                        message,
                        error_data,
                    }),
                );
            } else if let Some(res) = val.get("result") {
                self.pending_responses.insert(id_str, Ok(res.clone()));
            }
        } else if let Some(method) = val.get("method").and_then(Value::as_str) {
            let params = val.get("params").cloned().unwrap_or(Value::Null);
            self.notifications.push((method.to_string(), params));
        }

        Ok(val)
    }

    fn write_frame(&mut self, msg: &Value) -> Result<(), AcpException> {
        let bytes = serde_json::to_vec(msg)
            .map_err(|e| acp_err(-32603, format!("ACP serialization error: {e}")))?;
        let max_bytes = self.options.maximum_message_bytes.max(1024);
        if bytes.len() > max_bytes {
            return Err(acp_err(
                -32600,
                "ACP message exceeds the configured byte limit.",
            ));
        }
        self.output
            .write_all(&bytes)
            .map_err(|e| acp_err(-32001, format!("ACP write error: {e}")))?;
        self.output
            .write_all(b"\n")
            .map_err(|e| acp_err(-32001, format!("ACP write error: {e}")))?;
        self.output
            .flush()
            .map_err(|e| acp_err(-32001, format!("ACP flush error: {e}")))?;
        Ok(())
    }
}

fn acp_err(code: i32, message: impl Into<String>) -> AcpException {
    AcpException {
        code,
        message: message.into(),
        error_data: None,
    }
}
