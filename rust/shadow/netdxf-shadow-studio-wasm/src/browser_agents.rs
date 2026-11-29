use netdxf_shadow_studio_agents::{
    StudioAgentBrowserMcp, StudioAgentCompanion, StudioAgentController,
};
use netdxf_shadow_studio_core::StudioDocumentHub;
use serde_json::Value;

/// Browser/WASM agent runtime bridge (`BrowserAgents.cs`).
pub struct BrowserAgents {
    pub controller: StudioAgentController,
    pub companion: StudioAgentCompanion,
    pub active_document_id: Option<String>,
}

impl Default for BrowserAgents {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserAgents {
    pub fn new() -> Self {
        Self {
            controller: StudioAgentController::new(Default::default()),
            companion: StudioAgentCompanion::default(),
            active_document_id: None,
        }
    }

    pub fn set_document(&mut self, document_id: impl Into<String>) {
        self.active_document_id = Some(document_id.into());
    }

    pub fn call_mcp_tool(
        &self,
        hub: &StudioDocumentHub,
        name: &str,
        arguments: &Value,
    ) -> Result<Value, String> {
        let studio = if let Some(ref id) = self.active_document_id {
            hub.studio(id)
        } else {
            hub.documents()
                .into_iter()
                .next()
                .and_then(|id| hub.studio(&id))
        }
        .ok_or_else(|| "No active document for MCP tool call.".to_string())?;
        StudioAgentBrowserMcp::invoke(studio, name, arguments)
    }
}
