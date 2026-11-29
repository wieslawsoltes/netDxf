#![forbid(unsafe_code)]

use netdxf_shadow_agents_hosting::{
    BrowserStudioRelay, ExternalAgentCall, ExternalAgentHost, ExternalAgentHostSettings,
    ExternalAgentProcess,
};
use netdxf_shadow_mcp::ShadowMcpContext;
use netdxf_shadow_studio_core::Studio;
use serde_json::{json, Value};

#[test]
fn live_child_process_stdio_json_rpc_against_shadow_agent_host() {
    let exe = env!("CARGO_BIN_EXE_shadow-agent-host");
    let mut proc = ExternalAgentProcess::spawn(exe, &["--sample", "pid"], None)
        .expect("spawn shadow-agent-host");

    // 1. initialize
    let init = proc
        .call_json_rpc("initialize", json!({}))
        .expect("initialize rpc");
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(init["result"]["capabilities"]["resources"].is_object());
    assert!(init["result"]["capabilities"]["prompts"].is_object());

    // 2. ping
    let ping = proc.call_json_rpc("ping", json!({})).expect("ping rpc");
    assert!(ping["result"].is_object());

    // 3. tools/list
    let tools_resp = proc
        .call_json_rpc("tools/list", json!({}))
        .expect("tools/list rpc");
    let tool_names: Vec<&str> = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert!(tool_names.contains(&"shadow.document.summary"));
    assert!(tool_names.contains(&"shadow.drawing.stats"));
    assert!(tool_names.contains(&"shadow.drawing.layers"));
    assert!(tool_names.contains(&"shadow.graph.neighborhood"));
    assert!(tool_names.contains(&"shadow.edit.preview_property"));

    // 4. tools/call -> shadow.drawing.stats
    let stats_resp = proc
        .call_json_rpc(
            "tools/call",
            json!({
                "name": "shadow.drawing.stats",
                "arguments": {}
            }),
        )
        .expect("tools/call stats");
    let total_entities = stats_resp["result"]["structuredContent"]["totalEntities"]
        .as_u64()
        .expect("totalEntities");
    assert!(total_entities > 0);

    // 5. resources/list + resources/read
    let res_list = proc
        .call_json_rpc("resources/list", json!({}))
        .expect("resources/list");
    assert_eq!(
        res_list["result"]["resources"]
            .as_array()
            .expect("resources")
            .len(),
        3
    );
    let res_read = proc
        .call_json_rpc(
            "resources/read",
            json!({ "uri": "shadow://document/summary" }),
        )
        .expect("resources/read");
    assert!(res_read["result"]["contents"][0]["text"]
        .as_str()
        .unwrap_or("")
        .contains("objectCount"));

    // 6. prompts/list + prompts/get
    let prompts_list = proc
        .call_json_rpc("prompts/list", json!({}))
        .expect("prompts/list");
    assert!(prompts_list["result"]["prompts"]
        .as_array()
        .expect("prompts")
        .iter()
        .any(|p| p["name"] == "cad-audit"));
    let prompt = proc
        .call_json_rpc("prompts/get", json!({ "name": "cad-audit" }))
        .expect("prompts/get");
    assert!(!prompt["result"]["messages"].as_array().unwrap().is_empty());

    // 7. graceful shutdown
    proc.shutdown().expect("shutdown shadow-agent-host");
}

#[test]
fn external_agent_host_enforces_request_size_and_event_buffer_budgets() {
    let settings = ExternalAgentHostSettings {
        provider: "acp".to_string(),
        working_directory: ".".to_string(),
        request_timeout: 30,
        approval_timeout: 30,
        maximum_request_bytes: 64,
        maximum_event_bytes: 64,
        maximum_buffered_event_bytes: 40,
    };
    let mut host = ExternalAgentHost::new(settings);
    host.start();

    // Oversized request is rejected
    let big = host.call(ExternalAgentCall {
        id: "req-big".to_string(),
        method: "tools/call".to_string(),
        params: json!({ "payload": "x".repeat(200) }),
        ..Default::default()
    });
    assert!(!big.ok);

    // Small requests succeed and evict oldest events when exceeding buffered byte cap
    for i in 1..=5 {
        let reply = host.call(ExternalAgentCall {
            id: format!("req-{i}"),
            method: "ping".to_string(),
            params: json!({ "n": i }),
            ..Default::default()
        });
        assert!(reply.ok);
    }
    assert!(host.events.len() < 5);
    assert!(host.poll(0).last().unwrap().seq == 5);
}

#[test]
fn browser_studio_relay_live_mcp_dispatch_and_lifecycle() {
    let studio = Studio::from_sample("relay-doc", "blocks");
    let ctx = ShadowMcpContext::new(studio.current_snapshot());

    let mut relay = BrowserStudioRelay::new(4);
    relay.register_standard_tools();
    assert!(relay.tools().iter().any(|t| t == "shadow.drawing.blocks"));

    // Rejects dispatch when disconnected
    assert!(relay
        .dispatch_mcp(&ctx, "r-0", "shadow.drawing.blocks", &json!({}))
        .is_err());

    relay.connect();
    let res = relay
        .dispatch_mcp(&ctx, "r-1", "shadow.drawing.blocks", &json!({}))
        .expect("relay dispatch");
    assert!(res.get("blocks").is_some());
    assert_eq!(relay.pending_count(), 0);
    assert!(relay.take_completed("r-1").is_some());
}
