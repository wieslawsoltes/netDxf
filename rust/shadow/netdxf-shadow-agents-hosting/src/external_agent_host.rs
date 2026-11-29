use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExternalAgentEvent {
    pub seq: u64,
    pub kind: String,
    pub data: Value,
}

impl ExternalAgentEvent {
    pub fn sequence(&self) -> u64 {
        self.seq
    }

    pub fn method(&self) -> &str {
        &self.kind
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExternalAgentCall {
    pub id: String,
    pub method: String,
    pub params: Value,
    pub parameters: Value,
    pub references: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExternalAgentReply {
    pub id: String,
    pub ok: bool,
    pub result: Value,
}

impl ExternalAgentReply {
    pub fn request_id(&self) -> &str {
        &self.id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExternalAgentHostSettings {
    pub provider: String,
    pub working_directory: String,
    pub request_timeout: u64,
    pub approval_timeout: u64,
    pub maximum_request_bytes: usize,
    pub maximum_event_bytes: usize,
    pub maximum_buffered_event_bytes: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ExternalAgentHost {
    pub settings: ExternalAgentHostSettings,
    pub running: bool,
    pub events: Vec<ExternalAgentEvent>,
    buffered_event_bytes: usize,
}

impl ExternalAgentHost {
    pub fn new(settings: ExternalAgentHostSettings) -> Self {
        Self {
            settings,
            running: false,
            events: Vec::new(),
            buffered_event_bytes: 0,
        }
    }

    pub fn profiles() -> Vec<&'static str> {
        vec!["codex", "acp", "claude", "gemini"]
    }

    pub fn start(&mut self) {
        self.running = true;
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    pub fn call(&mut self, request: ExternalAgentCall) -> ExternalAgentReply {
        let serialized_len = serde_json::to_vec(&request.params)
            .map(|v| v.len())
            .unwrap_or(0);
        if self.settings.maximum_request_bytes > 0
            && serialized_len > self.settings.maximum_request_bytes
        {
            return Self::reply(
                request.id,
                false,
                json!({
                    "error": format!(
                        "Request payload ({serialized_len} bytes) exceeds maximum_request_bytes ({})",
                        self.settings.maximum_request_bytes
                    )
                }),
            );
        }

        let seq = self.events.last().map(|e| e.seq + 1).unwrap_or(1);
        self.events.push(ExternalAgentEvent {
            seq,
            kind: request.method.clone(),
            data: request.params.clone(),
        });
        self.buffered_event_bytes += serialized_len + request.method.len();
        if self.settings.maximum_buffered_event_bytes > 0 {
            while self.buffered_event_bytes > self.settings.maximum_buffered_event_bytes
                && self.events.len() > 1
            {
                let evicted = self.events.remove(0);
                let ev_bytes = serde_json::to_vec(&evicted.data)
                    .map(|v| v.len())
                    .unwrap_or(0)
                    + evicted.kind.len();
                self.buffered_event_bytes = self.buffered_event_bytes.saturating_sub(ev_bytes);
            }
        }
        Self::reply(request.id, self.running, json!({ "method": request.method }))
    }

    pub fn poll(&self, after_seq: u64) -> Vec<ExternalAgentEvent> {
        self.events
            .iter()
            .filter(|e| e.seq > after_seq)
            .cloned()
            .collect()
    }

    pub fn reply(id: impl Into<String>, ok: bool, result: Value) -> ExternalAgentReply {
        ExternalAgentReply {
            id: id.into(),
            ok,
            result,
        }
    }

    pub fn ok_reply(id: impl Into<String>, result: Value) -> ExternalAgentReply {
        Self::reply(id, true, result)
    }
}

/// Real child-process newline-framed JSON-RPC 2.0 client over OS stdio pipes.
pub struct ExternalAgentProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    max_message_bytes: usize,
}

impl ExternalAgentProcess {
    /// Spawns an external agent/MCP child process with piped stdin and stdout.
    pub fn spawn(
        program: &str,
        args: &[&str],
        working_dir: Option<&str>,
    ) -> Result<Self, String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(dir) = working_dir.filter(|d| !d.trim().is_empty()) {
            cmd.current_dir(dir);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn external agent process '{program}': {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Child process stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Child process stdout unavailable".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
            max_message_bytes: 8 * 1024 * 1024,
        })
    }

    pub fn with_max_message_bytes(mut self, max_bytes: usize) -> Self {
        self.max_message_bytes = max_bytes.max(1024);
        self
    }

    /// Sends a JSON-RPC 2.0 request and reads the matching newline-delimited response.
    pub fn call_json_rpc(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let encoded =
            serde_json::to_string(&payload).map_err(|e| format!("JSON encode error: {e}"))?;
        if encoded.len() > self.max_message_bytes {
            return Err(format!(
                "Outbound JSON-RPC payload ({} bytes) exceeds limit ({})",
                encoded.len(),
                self.max_message_bytes
            ));
        }
        writeln!(self.stdin, "{encoded}")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("Failed writing to child stdin: {e}"))?;

        let mut line = String::new();
        let bytes = self
            .stdout
            .read_line(&mut line)
            .map_err(|e| format!("Failed reading from child stdout: {e}"))?;
        if bytes == 0 {
            return Err("External agent process closed stdout unexpectedly".to_string());
        }
        if line.len() > self.max_message_bytes {
            return Err(format!(
                "Inbound JSON-RPC payload ({} bytes) exceeds limit ({})",
                line.len(),
                self.max_message_bytes
            ));
        }
        serde_json::from_str::<Value>(line.trim())
            .map_err(|e| format!("Invalid JSON-RPC response from child: {e}"))
    }

    /// Sends a JSON-RPC 2.0 notification (no response expected).
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let encoded =
            serde_json::to_string(&payload).map_err(|e| format!("JSON encode error: {e}"))?;
        writeln!(self.stdin, "{encoded}")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("Failed writing notification to child stdin: {e}"))
    }

    /// Requests graceful shutdown and waits for the child process to exit.
    pub fn shutdown(&mut self) -> Result<(), String> {
        let _ = self.call_json_rpc("shutdown", Value::Null);
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for ExternalAgentProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

