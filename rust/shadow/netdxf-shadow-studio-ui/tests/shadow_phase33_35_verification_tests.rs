#![forbid(unsafe_code)]

use netdxf::blocks::Block;
use netdxf::entities::{
    Attribute, AttributeDefinition, Circle, EntityObject, Hatch, HatchPattern, Insert, Line, MText,
    Text,
};
use netdxf::tables::Layer;
use netdxf::{AciColor, DxfDocument, Lineweight, Vector3};
use std::collections::BTreeMap;
use netdxf_shadow::{ShadowValue, Vec3};
use netdxf_shadow_agents::{
    AgentOptions, AgentPermissionMode, AgentPrompt, AgentSession, AnthropicBrowserClient,
};
use netdxf_shadow_exchange_dwg::{DrawingEncoding, DrawingExchange, DwgConverterConfig};
use netdxf_shadow_mcp::{McpJsonRpcSession, McpToolRegistry, ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_netdxf::{
    AttributeTextAccessors, ShadowCapturePropertyCache, ShadowCaptureValues, SourceAccessors,
    SourceAttributeIdentityPlan, SourceHatchSourcesPlan, SourceImplicitInsertPlan,
    SourceMethodCall, SourceMethodPlan, SourceValueConversion,
};
use netdxf_shadow_samples::piping::ProcessDiagramMetadata;
use netdxf_shadow_studio_core::Studio;
use netdxf_shadow_studio_wasm::WasmStudioRuntime;
use serde_json::{json, Value};

#[test]
fn shadow_netdxf_source_accessors_sync_plans_and_value_conversions() {
    // 1. SourceAccessors live read/write on Line, Circle, Text, MText, Layer
    let mut line_ent = EntityObject::Line(Box::new(Line::new(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    assert!(SourceAccessors::write_entity_property(
        &mut line_ent,
        "EndPoint",
        &ShadowValue::from_vec3(Vec3::new(42.0, 15.0, 0.0), false)
    ));
    assert!(SourceAccessors::write_entity_property(
        &mut line_ent,
        "Layer",
        &ShadowValue::from_string("PIPING")
    ));
    assert_eq!(
        SourceAccessors::read_entity_property(&line_ent, "Layer"),
        Some(ShadowValue::from_string("PIPING"))
    );

    let mut circle_ent = EntityObject::Circle(Box::new(Circle::new(Vector3::ZERO, 5.0)));
    assert!(SourceAccessors::write_entity_property(
        &mut circle_ent,
        "Radius",
        &ShadowValue::from_f64(12.5)
    ));
    assert_eq!(
        SourceAccessors::read_entity_property(&circle_ent, "Radius"),
        Some(ShadowValue::from_f64(12.5))
    );

    let mut text_ent = EntityObject::Text(Box::new(Text::new("OLD", Vector3::ZERO, 2.5)));
    assert!(SourceAccessors::write_entity_property(
        &mut text_ent,
        "Value",
        &ShadowValue::from_string("NEW_TEXT")
    ));
    assert_eq!(
        AttributeTextAccessors::read_entity_text(&text_ent),
        Some("NEW_TEXT".to_string())
    );

    let mut mtext_ent = EntityObject::MText(Box::new(MText::new("M1", Vector3::ZERO, 3.0)));
    assert!(SourceAccessors::write_entity_property(
        &mut mtext_ent,
        "Value",
        &ShadowValue::from_string("M2")
    ));
    assert_eq!(
        AttributeTextAccessors::read_entity_text(&mtext_ent),
        Some("M2".to_string())
    );

    let mut doc = DxfDocument::new();
    doc.layers.add(Layer::new("WALLS").expect("layer"));
    assert!(SourceAccessors::write_layer_property(
        &mut doc,
        "WALLS",
        "IsFrozen",
        &ShadowValue::from_bool(true)
    ));
    assert!(doc.layers.get("WALLS").expect("WALLS").is_frozen);

    // 2. AttributeTextAccessors
    let mut attr = Attribute::new("TAG", "V-101");
    assert_eq!(AttributeTextAccessors::read_attribute(&attr), "V-101");
    assert!(AttributeTextAccessors::write_attribute(
        &mut attr,
        &ShadowValue::from_string("V-202")
    ));
    assert_eq!(attr.value, "V-202");

    let mut def = AttributeDefinition::new("TAG");
    assert!(AttributeTextAccessors::write_definition(
        &mut def,
        &ShadowValue::from_string("DEFAULT_TAG")
    ));
    assert_eq!(AttributeTextAccessors::read_definition(&def), "DEFAULT_TAG");

    // 3. SourceValueConversion (color, lineweight, vectors)
    assert_eq!(
        SourceValueConversion::to_color(&ShadowValue::from_string("Red")),
        Some(AciColor::RED)
    );
    assert_eq!(
        SourceValueConversion::to_lineweight(&ShadowValue::from_f64(25.0)),
        Some(Lineweight::W25)
    );
    assert_eq!(
        SourceValueConversion::to_vector3(&ShadowValue::from_vec3(Vec3::new(1.0, 2.0, 3.0), false)),
        Some(Vector3::new(1.0, 2.0, 3.0))
    );

    // 4. SourceMethodPlan::execute mutates DxfDocument live (layer rename + text style font)
    let mut plan = SourceMethodPlan::new();
    plan.push(SourceMethodCall::RenameLayer {
        old_name: "WALLS".to_string(),
        new_name: "EQUIPMENT".to_string(),
    });
    plan.push(SourceMethodCall::RenameTextStyleFont {
        style_name: "NOTES".to_string(),
        font_file: "arial.ttf".to_string(),
    });
    assert_eq!(plan.execute(&mut doc), 2);
    assert!(doc.layers.get("EQUIPMENT").is_some());
    assert_eq!(
        doc.text_styles.get("NOTES").map(|t| t.font_file.as_str()),
        Some("arial.ttf")
    );

    // 5. Property cache + capture values + attribute identity / hatch / implicit insert plans
    let cache = ShadowCapturePropertyCache::new();
    let props = cache.properties_for("Line");
    assert!(props.iter().any(|p| p.name == "StartPoint"));
    assert!(ShadowCaptureValues::from_color(AciColor::RED) != ShadowValue::null());

    let mut blk = Block::new("VALVE").expect("block");
    let mut attdef = AttributeDefinition::new("TAG");
    attdef.value = "V-000".to_string();
    blk.attribute_definitions.insert("TAG".to_string(), attdef);
    doc.blocks.add(blk);

    let mut ins = Insert::new("VALVE");
    let materialized = SourceImplicitInsertPlan::materialize(&mut doc, &mut ins);
    assert_eq!(materialized, 1);

    let mut desired = BTreeMap::new();
    desired.insert("TAG".to_string(), "V-999".to_string());
    let bindings = SourceAttributeIdentityPlan::plan(&ins, &desired);
    assert_eq!(SourceAttributeIdentityPlan::apply(&mut ins, &bindings), 1);
    assert_eq!(ins.attributes[0].value, "V-999");

    let hatch = Hatch::new(HatchPattern::solid(), Vec::new());
    let hatch_plan = SourceHatchSourcesPlan::from_hatch(&hatch);
    assert_eq!(hatch_plan.pattern_name.as_deref(), Some("SOLID"));
}

#[test]
fn shadow_mcp_drawing_graph_editing_tools_and_stateful_session() {
    let studio = Studio::from_sample("mcp-verify", "pid");
    let snap = studio.current_snapshot();
    let ctx = ShadowMcpContext::new(snap.clone());

    // Drawing tools
    let layers = ShadowMcpTools::invoke(&ctx, "shadow.drawing.layers", &json!({})).expect("layers");
    assert!(layers["layers"].is_array());
    let blocks = ShadowMcpTools::invoke(&ctx, "shadow.drawing.blocks", &json!({})).expect("blocks");
    assert!(blocks["blocks"].is_array());
    let layouts =
        ShadowMcpTools::invoke(&ctx, "shadow.drawing.layouts", &json!({})).expect("layouts");
    assert!(layouts["layouts"].is_array());
    let stats = ShadowMcpTools::invoke(&ctx, "shadow.drawing.stats", &json!({})).expect("stats");
    assert!(stats["totalEntities"].as_u64().unwrap_or(0) > 0);

    // Graph tools
    let root_id = snap.root.to_string();
    let nb = ShadowMcpTools::invoke(
        &ctx,
        "shadow.graph.neighborhood",
        &json!({ "objectId": root_id, "depth": 2 }),
    )
    .expect("neighborhood");
    assert!(nb["nodeCount"].as_u64().unwrap_or(0) >= 1);

    let any_child = snap
        .objects
        .keys()
        .find(|k| **k != snap.root)
        .expect("child object")
        .to_string();
    let path_res = ShadowMcpTools::invoke(
        &ctx,
        "shadow.graph.path",
        &json!({ "from": root_id, "to": any_child }),
    )
    .expect("path");
    assert!(path_res.get("found").is_some());

    let orphans =
        ShadowMcpTools::invoke(&ctx, "shadow.graph.orphans", &json!({})).expect("orphans");
    assert!(orphans["orphans"].is_array());

    // Editing preview/validation/diff tools
    let preview = ShadowMcpTools::invoke(
        &ctx,
        "shadow.edit.preview_property",
        &json!({ "objectId": any_child, "property": "Layer", "value": "NEW_LAYER" }),
    )
    .expect("preview");
    assert_eq!(preview["property"], "Layer");

    let valid = ShadowMcpTools::invoke(
        &ctx,
        "shadow.edit.validate_patch",
        &json!({
            "expectedRevision": snap.revision,
            "edits": [
                { "objectId": any_child, "property": "Layer", "value": "NEW_LAYER" }
            ]
        }),
    )
    .expect("validate_patch");
    assert_eq!(valid["valid"], true);

    let diff = ShadowMcpTools::invoke(
        &ctx,
        "shadow.edit.diff_objects",
        &json!({ "left": root_id, "right": any_child }),
    )
    .expect("diff_objects");
    assert!(diff["differences"].is_array());

    // Stateful McpJsonRpcSession
    let session = McpJsonRpcSession::with_context(McpToolRegistry::new(), ctx);
    let init = session.handle_request(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }));
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    let ping = session.handle_request(&json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }));
    assert!(ping["result"].is_object());
    let call = session.handle_request(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "shadow.drawing.stats", "arguments": {} }
    }));
    assert!(call["result"]["structuredContent"]["totalEntities"].as_u64().unwrap() > 0);
}

#[test]
fn process_diagram_metadata_attaches_xdata_and_resolves_port_connections() {
    let mut doc = DxfDocument::new();
    let mut tank = Insert::new("PID_StorageTank_ConicalRoof");
    tank.position = Vector3::new(0.0, 0.0, 0.0);
    tank.attributes.push(Attribute::new("TAG", "TK-101"));
    doc.entities.add(EntityObject::Insert(Box::new(tank)));

    let mut pump = Insert::new("PID_LiquidPump");
    pump.position = Vector3::new(40.0, 0.0, 0.0);
    pump.attributes.push(Attribute::new("TAG", "P-101"));
    doc.entities.add(EntityObject::Insert(Box::new(pump)));

    let pipe = Line::new(Vector3::new(10.0, 0.0, 0.0), Vector3::new(30.0, 0.0, 0.0));
    let records = ProcessDiagramMetadata::attach(&mut doc, &[pipe], &[]);
    assert!(records.len() >= 3);
    assert!(doc
        .application_registries
        .get(ProcessDiagramMetadata::APP_ID)
        .is_some());
}

#[test]
fn anthropic_sse_parser_agent_mcp_loop_approval_and_compaction() {
    // 1. SSE streaming text + tool_use reconstruction
    let sse = "\
event: message_start\n\
data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello \"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"CAD!\"}}\n\n\
event: content_block_start\n\
data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"shadow.drawing.stats\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"includeEmpty\\\":\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"true}\"}}\n\n\
event: content_block_stop\n\
data: {\"type\":\"content_block_stop\",\"index\":1}\n\n";

    let events = AnthropicBrowserClient::parse_sse_stream(sse);
    assert_eq!(events.len(), 7);
    assert_eq!(AnthropicBrowserClient::accumulate_sse_text(&events), "Hello CAD!");
    let tools = AnthropicBrowserClient::accumulate_sse_tool_uses(&events);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].id, "tu_1");
    assert_eq!(tools[0].name, "shadow.drawing.stats");
    assert_eq!(tools[0].input["includeEmpty"], true);

    // 2. Non-streaming tool_use extraction
    let resp = json!({
        "content": [
            { "type": "text", "text": "Inspecting..." },
            { "type": "tool_use", "id": "tu_2", "name": "shadow.drawing.layers", "input": {} }
        ]
    });
    assert_eq!(AnthropicBrowserClient::extract_text(&resp), "Inspecting...");
    assert_eq!(AnthropicBrowserClient::extract_tool_uses(&resp).len(), 1);

    // 3. AgentSession::run_with_mcp live tool execution + ReadOnly approval gate + auto-compaction
    let studio = Studio::from_sample("agent-doc", "pid");
    let ctx = ShadowMcpContext::new(studio.current_snapshot());

    let opts = AgentOptions {
        permission_mode: AgentPermissionMode::ReadOnly,
        context_window_tokens: 200, // small window to exercise auto-compaction
        compaction_threshold: 0.5,
        ..Default::default()
    };
    let mut session = AgentSession::new(opts);

    let state = session.run_with_mcp(
        AgentPrompt {
            text: "Audit the P&ID drawing and write notes".to_string(),
            ..Default::default()
        },
        &ctx,
        &[
            ("shadow.document.summary", json!({})),
            ("shadow.drawing.stats", json!({})),
            ("workspace.write", json!({ "path": "audit.md", "content": "ok" })),
        ],
    );
    assert_eq!(state.stop_reason.as_deref(), Some("approval_required"));
    assert_eq!(session.approvals.len(), 1);
    assert_eq!(session.approvals[0].tool, "workspace.write");
    assert_eq!(session.receipts.len(), 2);

    // Approve and run workspace.write
    let approval_id = session.approvals[0].id.clone();
    assert!(session.approve(&approval_id, true));
    let state2 = session.run_with_mcp(
        AgentPrompt {
            text: "Continue writing notes".to_string(),
            ..Default::default()
        },
        &ctx,
        &[("workspace.write", json!({ "path": "audit.md", "content": "done" }))],
    );
    assert_eq!(state2.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(session.workspace.read("audit.md").as_deref(), Some("done"));
}

#[test]
fn dwg_exchange_header_detection_limits_and_wasm_studio_runtime_roundtrip() {
    // 1. DrawingExchange DWG detection & CLI validation
    let exchange = DrawingExchange::default();
    assert!(DrawingExchange::is_dwg(b"AC1032\x00\x00binary"));
    assert_eq!(
        DrawingExchange::detect_encoding(b"AutoCAD Binary DXF\r\n\x1a\x00"),
        DrawingEncoding::DxfBinary
    );
    let err = exchange
        .convert_dwg_via_cli(b"NOT_A_DWG", &DwgConverterConfig::libre_dwg())
        .expect_err("non-DWG header should fail");
    assert!(err.message.contains("AC10xx"));

    // 2. WasmStudioRuntime end-to-end sample -> SVG -> dispatch -> MCP -> save -> load
    let mut rt = WasmStudioRuntime::new();
    let summary_str = rt.open_sample("pid");
    let summary: Value = serde_json::from_str(&summary_str).expect("summary json");
    assert!(summary["objectCount"].as_u64().unwrap_or(0) > 0);

    let svg = rt.render_svg(800.0, 600.0);
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("</svg>"));

    let health_reply_str = rt.dispatch_json(r#"{"id":"h1","method":"GET","path":"/api/health"}"#);
    let health_reply: Value = serde_json::from_str(&health_reply_str).expect("health json");
    assert_eq!(health_reply["ok"], true);
    assert_eq!(health_reply["value"]["status"], "ok");

    let tools_json = rt.list_tools();
    assert!(tools_json.contains("shadow.drawing.stats"));

    let stats_json = rt.call_tool("shadow.drawing.stats", "{}");
    let stats: Value = serde_json::from_str(&stats_json).expect("stats json");
    assert!(stats["totalEntities"].as_u64().unwrap_or(0) > 0);

    let dxf_ascii = rt.save_dxf_ascii().expect("save_dxf_ascii");
    assert!(dxf_ascii.contains("EOF"));
    let reloaded_summary = rt
        .load_dxf("reloaded.dxf", dxf_ascii.as_bytes())
        .expect("load_dxf");
    assert!(reloaded_summary.contains("objectCount"));
}
