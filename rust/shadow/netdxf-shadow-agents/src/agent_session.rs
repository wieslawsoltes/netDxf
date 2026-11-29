use crate::{
    AgentApproval, AgentCallReceipt, AgentCheckpoint, AgentContentRecord, AgentEvent,
    AgentMessageRecord, AgentOptions, AgentPinnedContext, AgentPlanStep, AgentPollResult,
    AgentPrompt, AgentRunState, MemoryAgentWorkspace,
};
use serde_json::Value;

/// Stateful CAD agent session managing transcript, pinned context, workspace, tool execution,
/// receipts, approvals, token budgeting, and checkpoints (`AgentSession.*.cs`).
#[derive(Debug, Default)]
pub struct AgentSession {
    pub session_id: String,
    pub options: AgentOptions,
    pub state: AgentRunState,
    pub messages: Vec<AgentMessageRecord>,
    pub pins: Vec<AgentPinnedContext>,
    pub approvals: Vec<AgentApproval>,
    pub events: Vec<AgentEvent>,
    pub receipts: Vec<AgentCallReceipt>,
    pub workspace: MemoryAgentWorkspace,
}

impl AgentSession {
    pub fn new(options: AgentOptions) -> Self {
        Self {
            session_id: "session-1".to_string(),
            options,
            state: AgentRunState::default(),
            messages: Vec::new(),
            pins: Vec::new(),
            approvals: Vec::new(),
            events: Vec::new(),
            receipts: Vec::new(),
            workspace: MemoryAgentWorkspace::default(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.state.running
    }

    pub fn run_state(&self) -> &AgentRunState {
        &self.state
    }

    pub fn plan(&self) -> &[AgentPlanStep] {
        &self.state.plan
    }

    pub fn transcript(&self) -> &[AgentMessageRecord] {
        &self.messages
    }

    pub fn set_plan(&mut self, plan: Vec<AgentPlanStep>) {
        self.state.plan = plan;
    }

    pub fn reset(&mut self) {
        self.state = AgentRunState::default();
        self.messages.clear();
        self.events.clear();
        self.approvals.clear();
        self.receipts.clear();
    }

    pub fn tool_definitions(&self) -> Vec<&'static str> {
        vec![
            "workspace.list",
            "workspace.read",
            "workspace.write",
            "workspace.delete",
            "workspace.search",
        ]
    }

    pub fn execute_tool(&mut self, tool: &str, args: &Value) -> Value {
        self.state.usage.tool_calls += 1;
        let (result, is_error) = match tool {
            "workspace.list" => (serde_json::json!({ "files": self.workspace.list() }), false),
            "workspace.read" => {
                let path = args.get("path").and_then(Value::as_str).unwrap_or("");
                (serde_json::json!({ "content": self.workspace.read(path) }), false)
            }
            "workspace.write" => {
                let path = args.get("path").and_then(Value::as_str).unwrap_or("");
                let content = args.get("content").and_then(Value::as_str).unwrap_or("");
                self.workspace.write(path, content);
                (serde_json::json!({ "ok": true }), false)
            }
            "workspace.delete" => {
                let path = args.get("path").and_then(Value::as_str).unwrap_or("");
                (serde_json::json!({ "deleted": self.workspace.delete(path) }), false)
            }
            "workspace.search" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                (serde_json::json!({ "matches": self.workspace.search(query) }), false)
            }
            _ => (serde_json::json!({ "error": format!("Unknown tool '{tool}'") }), true),
        };
        let call_id = format!("call-{}", self.state.usage.tool_calls);
        self.receipts.push(AgentCallReceipt {
            call_id,
            tool: tool.to_string(),
            signature: format!("{tool}({})", args),
            is_error,
            arguments: args.clone(),
            result: result.clone(),
        });
        result
    }

    pub fn run(&mut self, prompt: AgentPrompt) -> AgentRunState {
        self.state.running = true;
        self.state.turn += 1;
        for p in prompt.pinned {
            self.pin(p.key, p.content);
        }
        let seq = self.events.last().map(|e| e.seq + 1).unwrap_or(1);
        self.events.push(AgentEvent {
            seq,
            kind: "turn.started".to_string(),
            payload: serde_json::json!({ "turn": self.state.turn }),
            ..Default::default()
        });
        self.messages.push(AgentMessageRecord {
            role: "user".to_string(),
            content: vec![AgentContentRecord {
                kind: "text".to_string(),
                text: prompt.text,
                ..Default::default()
            }],
            ..Default::default()
        });
        self.state.usage.input_tokens = self.context_tokens();
        self.state.running = false;
        self.events.push(AgentEvent {
            seq: seq + 1,
            kind: "turn.completed".to_string(),
            payload: serde_json::json!({ "turn": self.state.turn }),
            ..Default::default()
        });
        self.state.clone()
    }

    pub fn resume(&mut self) -> AgentRunState {
        self.state.continuation_count += 1;
        self.state.clone()
    }

    pub fn context_tokens(&self) -> u64 {
        let msg_chars: usize = self
            .messages
            .iter()
            .flat_map(|m| m.content.iter())
            .map(|c| c.text.len())
            .sum();
        let pin_chars: usize = self
            .pins
            .iter()
            .map(|p| p.key.len() + p.content.len())
            .sum();
        ((msg_chars + pin_chars) / 4) as u64
    }

    pub fn context_budget_remaining(&self) -> u64 {
        (self.options.context_window_tokens as u64).saturating_sub(self.context_tokens())
    }

    pub fn pin(&mut self, key: impl Into<String>, content: impl Into<String>) {
        let key = key.into();
        let content = content.into();
        if let Some(existing) = self.pins.iter_mut().find(|p| p.key == key) {
            existing.content = content;
        } else {
            self.pins.push(AgentPinnedContext { key, content });
        }
    }

    pub fn unpin(&mut self, key: &str) -> bool {
        let before = self.pins.len();
        self.pins.retain(|p| p.key != key);
        self.pins.len() != before
    }

    pub fn approve(&mut self, approval_id: &str, approved: bool) -> bool {
        if let Some(item) = self.approvals.iter_mut().find(|a| a.id == approval_id) {
            item.approved = Some(approved);
            true
        } else {
            false
        }
    }

    pub fn cancel(&mut self, reason: Option<String>) {
        self.state.running = false;
        self.state.stop_reason = Some(reason.unwrap_or_else(|| "cancelled".to_string()));
    }

    pub fn compact(&mut self, summary: impl Into<String>) {
        let summary_text = summary.into();
        self.messages.clear();
        self.messages.push(AgentMessageRecord {
            role: "system".to_string(),
            content: vec![AgentContentRecord {
                kind: "summary".to_string(),
                text: summary_text,
                ..Default::default()
            }],
            ..Default::default()
        });
    }

    pub fn export(&self) -> AgentCheckpoint {
        AgentCheckpoint {
            schema_version: 1,
            session_id: self.session_id.clone(),
            id: format!("{}-cp-{}", self.session_id, self.state.turn),
            turn: self.state.turn,
            active_task: None,
            summary: self.state.completion_summary.clone(),
            run: self.state.clone(),
            plan: self.state.plan.clone(),
            pins: self.pins.clone(),
            messages: self.messages.clone(),
            receipts: self.receipts.clone(),
            files: self.workspace.export(),
            archived_references: Vec::new(),
        }
    }

    pub fn import(&mut self, checkpoint: AgentCheckpoint) {
        self.session_id = checkpoint.session_id;
        self.state = checkpoint.run;
        self.pins = checkpoint.pins;
        self.messages = checkpoint.messages;
        self.workspace.import(checkpoint.files);
    }

    pub fn poll(&self, after_seq: u64) -> AgentPollResult {
        let events: Vec<AgentEvent> = self
            .events
            .iter()
            .filter(|e| e.seq > after_seq)
            .cloned()
            .collect();
        let earliest = self.events.first().map(|e| e.seq).unwrap_or(0);
        let latest = self.events.last().map(|e| e.seq).unwrap_or(0);
        AgentPollResult {
            session_id: self.session_id.clone(),
            status: if self.state.running { "running" } else { "idle" }.to_string(),
            running: self.state.running,
            events,
            earliest_sequence: earliest,
            latest_sequence: latest,
            next_seq: latest + 1,
            context_tokens: self.context_tokens(),
            context_limit: self.options.context_window_tokens as u64,
            usage: self.state.usage,
            run: self.state.clone(),
        }
    }
}
