use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::net::TcpStream;

use netdxf_shadow::{
    Bounds2, ObjectId, Sequence, ShadowChangeJournal, ShadowObject, ShadowObjectKind,
    ShadowSnapshot, ShadowValue, Structure, Vec3,
};
use netdxf_shadow_agents::{AgentFunction, AgentOptions, AgentSession, AnthropicBrowserClient};
use netdxf_shadow_agents_acp::{AcpConnectionOptions, AcpJsonRpcConnection};
use netdxf_shadow_disciplines::{DomainCadModule, DomainValidation};
use netdxf_shadow_drafting::{
    BlockCreation, DraftingAttributeDefinitions, DraftingLayerIsolation, DraftingLayers,
    DraftingPlanner,
};
use netdxf_shadow_geometry::{CadFillRule, CadLinetype, CadTextProjection};
use netdxf_shadow_mcp::{
    DxfTypeCatalog, McpSchemaValidator, McpToolDefinition, ShadowMcpContext, ShadowMcpTools,
};
use netdxf_shadow_netdxf::{
    AttributeTextValues, CustomHeaderAccessors, OleRasterPreview, SourceCollectionPlan,
    SourceValueConversion,
};
use netdxf_shadow_rendering::{
    IRenderBackend, PaperItemProjection, PaperSpaceCompiler, RenderContour, RenderFrame,
    RenderItem, RenderPaint, RenderRegion, RenderScene, StrokePattern, Viewport, ViewportClipping,
};
use netdxf_shadow_rendering_shx::ShxBigFontMap;
use netdxf_shadow_rendering_skia::{ISkiaImageResolver, SkiaRenderBackend};
use netdxf_shadow_studio_agents::{StudioAgentBrowserMcp, StudioAgentCompanion};
use netdxf_shadow_studio_core::{
    CadHealthSelectRequest, CadLayerStateImportRequest, Studio, StudioAssets, StudioDocumentHub,
};
use netdxf_shadow_studio_hosting::StudioHttpServer;
use netdxf_shadow_studio_ui::{
    FerroStudioApp, FerroStudioCommand, FerroStudioPanel, StudioWebAssets,
};
use netdxf_shadow_studio_wasm::{BrowserAgents, BrowserRoutes};
use serde_json::json;

#[test]
fn shadow_change_journal_delta_recording_and_lookup() {
    let root = ObjectId::new("ROOT");
    let before = ShadowSnapshot::new(
        "journal-doc",
        1,
        root.clone(),
        BTreeMap::new(),
        BTreeSet::new(),
        Vec::new(),
    );
    let id = ObjectId::new("E1");
    let mut objects = BTreeMap::new();
    let mut obj = ShadowObject::new(id.clone(), "Line");
    obj.kind = ShadowObjectKind::ENTITY;
    objects.insert(id.clone(), std::sync::Arc::new(obj));
    let after = ShadowSnapshot::new(
        "journal-doc",
        2,
        root,
        objects,
        BTreeSet::new(),
        Vec::new(),
    );

    ShadowChangeJournal::record(&before, &after, vec![id.clone()], Vec::new(), Vec::new());

    let fetched = ShadowChangeJournal::try_get(&before, &after).expect("delta cached");
    assert_eq!(fetched.from_revision, 1);
    assert_eq!(fetched.to_revision, 2);
    assert!(fetched.added.contains(&id));
}

#[test]
fn viewport_clipping_paper_item_projection_and_paper_space_compiler() {
    let seg = RenderContour {
        points: vec![Vec3::new(0.0, 0.0, -5.0), Vec3::new(10.0, 0.0, 5.0)],
        closed: false,
    };
    let clipped = ViewportClipping::clip_lines(&[seg], -2.0, 2.0);
    assert_eq!(clipped.len(), 1);
    assert!((clipped[0].points[0].z - (-2.0)).abs() < 1e-9);
    assert!((clipped[0].points[1].z - 2.0).abs() < 1e-9);

    let poly = vec![
        Vec3::new(0.0, 0.0, -4.0),
        Vec3::new(4.0, 0.0, -4.0),
        Vec3::new(4.0, 4.0, 4.0),
        Vec3::new(0.0, 4.0, 4.0),
    ];
    let clipped_poly = ViewportClipping::clip_polygon(&poly, -1.0, 1.0);
    assert!(clipped_poly.len() >= 3);
    assert!(clipped_poly
        .iter()
        .all(|p| p.z >= -1.0 - 1e-9 && p.z <= 1.0 + 1e-9));

    let isect = PaperItemProjection::intersection(
        Bounds2::new(0.0, 0.0, 10.0, 10.0),
        Bounds2::new(5.0, 5.0, 15.0, 15.0),
    );
    assert_eq!(isect, Bounds2::new(5.0, 5.0, 10.0, 10.0));

    let studio = Studio::from_sample("vp-doc", "line");
    let snap = studio.current_snapshot();
    let compiler = PaperSpaceCompiler::new();
    let viewports = compiler.read_viewports(&snap, 32);
    assert!(viewports.len() <= 32);
}

#[test]
fn mcp_schema_validator_and_dxf_type_catalog_tools() {
    let schema = json!({
        "type": "object",
        "required": ["name", "radius"],
        "properties": {
            "name": { "type": "string" },
            "radius": { "type": "number" }
        }
    });
    assert!(McpSchemaValidator::validate(&schema, &json!({"name": "C1", "radius": 5.0})).is_ok());
    assert!(McpSchemaValidator::validate(&schema, &json!({"name": 42})).is_err());

    assert!(!DxfTypeCatalog::types().is_empty());
    let line_desc = DxfTypeCatalog::resolve("Line").expect("Line descriptor");
    let described = DxfTypeCatalog::describe(line_desc, 0, 50);
    assert!(described.get("name").is_some());

    let studio = Studio::from_sample("mcp-doc", "line");
    let ctx = ShadowMcpContext::new(studio.current_snapshot());
    let listed = ShadowMcpTools::invoke(&ctx, "dxf.types.list", &json!({})).unwrap();
    assert!(listed.get("types").and_then(|v| v.as_array()).is_some());
    let desc = ShadowMcpTools::invoke(&ctx, "dxf.types.describe", &json!({"type": "Circle"}))
        .unwrap();
    assert_eq!(
        desc.get("name").and_then(|v| v.as_str()),
        Some("netDxf.Entities.Circle")
    );
}

#[test]
fn ole_raster_preview_and_source_sync_plans() {
    // Minimal valid 1x1 24-bit BMP (14-byte file header + 40-byte DIB header + 4-byte padded pixel)
    let mut bmp = vec![0u8; 58];
    bmp[0] = b'B';
    bmp[1] = b'M';
    bmp[2..6].copy_from_slice(&58u32.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&1i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&1i32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    assert!(OleRasterPreview::validate_bitmap(&bmp).is_ok());

    // Non-OLE payload safely returns ShadowValue::null(); valid OLE CFB container with BMP decodes
    let short_frame = netdxf::entities::Ole2Frame::new(
        netdxf::Vector3::new(0.0, 10.0, 0.0),
        netdxf::Vector3::new(10.0, 0.0, 0.0),
        bmp.clone(),
    );
    assert!(matches!(OleRasterPreview::read(&short_frame), ShadowValue::Null(_)));

    let mut cfb = vec![0u8; 600];
    cfb[0..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    cfb[512..512 + bmp.len()].copy_from_slice(&bmp);
    let cfb_frame = netdxf::entities::Ole2Frame::new(
        netdxf::Vector3::new(0.0, 10.0, 0.0),
        netdxf::Vector3::new(10.0, 0.0, 0.0),
        cfb,
    );
    let preview_val = OleRasterPreview::read(&cfb_frame);
    assert!(!matches!(preview_val, ShadowValue::Null(_)));

    let mut doc = netdxf::DxfDocument::new();
    let mut vars = BTreeMap::new();
    vars.insert("$CUSTOM_STR".to_string(), ShadowValue::from_string("hello"));
    CustomHeaderAccessors::write_back(&mut doc, &vars);
    let captured = CustomHeaderAccessors::capture(&doc);
    assert_eq!(
        captured.get("$CUSTOM_STR"),
        Some(&ShadowValue::from_string("hello"))
    );

    let actions = SourceCollectionPlan::diff(
        &[ObjectId::new("A"), ObjectId::new("B")],
        &[ObjectId::new("B"), ObjectId::new("C")],
    );
    assert!(!actions.is_empty());

    let mut pt_fields = BTreeMap::new();
    pt_fields.insert("X".to_string(), ShadowValue::from_f64(1.0));
    pt_fields.insert("Y".to_string(), ShadowValue::from_f64(2.0));
    pt_fields.insert("Z".to_string(), ShadowValue::from_f64(3.0));
    let v3 = SourceValueConversion::to_vector3(&ShadowValue::Structure(Structure {
        type_name: "Vector3".into(),
        fields: pt_fields,
    }))
    .expect("vec3");
    assert_eq!(v3, netdxf::Vector3::new(1.0, 2.0, 3.0));

    let studio = Studio::from_sample("attr-doc", "line");
    let snap = studio.current_snapshot();
    let _text = AttributeTextValues::read_text(&snap, &ObjectId::new("NONEXISTENT"));
}

#[test]
fn studio_assets_and_phase25_studio_state_operations() {
    let mut assets = StudioAssets::new();
    let initial_rev = assets.revision();
    assert!(assets.register_preview("img-1", 2, 2, vec![255; 16]));
    assert!(assets.revision() > initial_rev);
    let (w, h, rgba) = assets.resolve_rgba("img-1").expect("cached preview");
    assert_eq!((w, h, rgba.len()), (2, 2, 16));
    assets.clear();

    let mut studio = Studio::from_sample("st-doc", "line");
    assert!(studio.load_font("Simplex", &[1, 2, 3]));
    let _bf = ShxBigFontMap::from_encoding("gbk");
    assert!(studio.load_big_font_map("gbcbig", "gbk"));
    let _font_count = studio.configure_browser_fonts();
    assert!(!studio.cad_has_branches());

    let imported = studio.cad_import_layer_state(&CadLayerStateImportRequest {
        payload: "1\nImportedState\n8\n0\n62\n7\n".into(),
        token: None,
        revision: None,
    });
    assert!(imported);

    let previews = studio.cad_edit_previews();
    assert!(previews.is_empty());
    let _ = studio.cad_health_select(&CadHealthSelectRequest::default());
}

#[test]
fn cad_text_linetype_drafting_and_disciplines_verification() {
    let t_id = ObjectId::new("T1");
    let mut obj = ShadowObject::new(t_id.clone(), "MText");
    obj.kind = ShadowObjectKind::ENTITY;
    obj.properties.insert(
        "Value".to_string(),
        ShadowValue::from_string("{\\fArial;Hello\\PWorld}"),
    );

    let mut seg_fields = BTreeMap::new();
    seg_fields.insert("Length".to_string(), ShadowValue::from_f64(5.0));
    let lt_id = ObjectId::new("LT1");
    let mut lt_obj = ShadowObject::new(lt_id.clone(), "Linetype");
    lt_obj.kind = ShadowObjectKind::OBJECT;
    lt_obj
        .properties
        .insert("Name".to_string(), ShadowValue::from_string("DASHED"));
    lt_obj.properties.insert(
        "Segments".to_string(),
        ShadowValue::Sequence(Sequence {
            items: vec![ShadowValue::Structure(Structure {
                type_name: "LinetypeSimpleSegment".into(),
                fields: seg_fields,
            })],
        }),
    );

    let mut objects = BTreeMap::new();
    objects.insert(t_id.clone(), std::sync::Arc::new(obj));
    objects.insert(lt_id, std::sync::Arc::new(lt_obj));
    let custom_snap = ShadowSnapshot::new(
        "custom-doc",
        1,
        ObjectId::new("ROOT"),
        objects,
        BTreeSet::new(),
        Vec::new(),
    );

    let read_text = CadTextProjection::read(&custom_snap, &t_id).expect("text projection");
    assert!(!read_text.text.content.is_empty());
    let disp = CadTextProjection::read_display(&custom_snap, &t_id).expect("display text");
    assert!(disp.contains("Hello") && disp.contains("World"));

    let lt = CadLinetype::read(&custom_snap, "DASHED");
    assert_eq!(lt.elements.len(), 1);

    let studio = Studio::from_sample("draft-doc", "line");
    let snap = studio.current_snapshot();
    let layers = DraftingLayers::read(&snap);
    assert!(!layers.is_empty());
    let iso = DraftingLayerIsolation::read(&snap);
    assert!(!iso.active);
    let attdefs = DraftingAttributeDefinitions::read(&snap);
    assert!(attdefs.is_empty());

    let creation = BlockCreation {
        name: "SUB_BLK".into(),
        description: "Test block".into(),
        ..Default::default()
    };
    let block_plan = DraftingPlanner::create_block_in_definition(&snap, "*Model_Space", &creation);
    assert!(!block_plan.command.name.is_empty());

    let module = DomainCadModule {
        descriptor: Default::default(),
        catalog: Default::default(),
    };
    let _plan = module.plan(&snap);
    let mut dv = DomainValidation::new();
    assert!(dv.positive(5.0, "width"));
    assert!(dv.value());
}

#[test]
fn agent_session_acp_json_rpc_browser_mcp_and_wasm_routes() {
    let def = McpToolDefinition {
        name: "ping".into(),
        description: "Ping tool".into(),
        input_schema: json!({"type": "object"}),
    };
    let func = AgentFunction::from_mcp_tool(&def);
    assert_eq!(func.name, "ping");

    let mut session = AgentSession::new(AgentOptions::default());
    let _res = session.execute_tool("shadow.document.summary", &json!({}));
    let cp = session.export();
    assert_eq!(cp.receipts.len(), 1);

    let client = AnthropicBrowserClient::default();
    let headers = client.build_headers("test-key");
    assert!(headers.iter().any(|(k, _)| *k == "x-api-key"));
    let req_body = client.build_request_body(Some("You are a CAD assistant."), &[], &[], false);
    assert!(req_body.get("model").is_some());
    let text = AnthropicBrowserClient::extract_text(&json!({
        "content": [{ "type": "text", "text": "2 entities on layer 0." }]
    }));
    assert_eq!(text, "2 entities on layer 0.");

    // Real newline-framed JSON-RPC 2.0 roundtrip via AcpJsonRpcConnection
    let incoming = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n";
    let mut output = Vec::new();
    let mut conn = AcpJsonRpcConnection::new(
        Cursor::new(incoming.as_slice()),
        &mut output,
        AcpConnectionOptions::default(),
    );
    let rpc_res = conn.request("initialize", json!({})).unwrap();
    assert_eq!(rpc_res.get("ok").and_then(|v| v.as_bool()), Some(true));
    conn.notify("progress", json!({"pct": 50})).unwrap();
    let wire = String::from_utf8(output).unwrap();
    assert!(wire.contains("\"initialize\""));
    assert!(wire.contains("\"progress\""));

    // Browser MCP & Companion & WASM routes
    let studio = Studio::from_sample("wasm-doc", "line");
    assert!(!StudioAgentBrowserMcp::catalog().is_empty());
    let summary = StudioAgentBrowserMcp::invoke(&studio, "shadow.document.summary", &json!({}))
        .unwrap();
    assert!(summary.get("entityCount").is_some());

    let mut companion = StudioAgentCompanion::default();
    assert!(companion.connect("http://127.0.0.1:8080", "tok-123").is_ok());
    assert_eq!(
        companion.authorization_header().as_deref(),
        Some("Bearer tok-123")
    );
    let _ = companion.disconnect();

    let mut hub = StudioDocumentHub::new();
    hub.open_sample("doc-1", "line");
    let health = BrowserRoutes::dispatch(&mut hub, "GET", "/api/health", None);
    assert!(health.ok);
    let state = BrowserRoutes::dispatch(&mut hub, "GET", "/api/state", None);
    assert!(state.ok);

    let mut agents = BrowserAgents::new();
    agents.set_document("doc-1");
    let mcp_reply = agents.call_mcp_tool(&hub, "shadow.document.summary", &json!({}));
    assert!(mcp_reply.is_ok());
}

struct TestImageResolver;

impl ISkiaImageResolver for TestImageResolver {
    fn resolve_rgba(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
        if file_name == "logo.png" {
            Some((2, 2, [255, 0, 0, 255].repeat(4)))
        } else {
            None
        }
    }
}

#[test]
fn skia_render_backend_regions_dashes_text_images_and_ferro_studio_commands() {
    let scene = RenderScene {
        document_id: "skia-doc".into(),
        revision: 1,
        layout: "Model".into(),
        items: vec![RenderItem {
            key: "poly-1".into(),
            layer: "WALLS".into(),
            paint: RenderPaint {
                argb: 0xFF00_FF00,
                lineweight: 1.5,
                pattern: Some(StrokePattern {
                    dashes: vec![4.0, -2.0],
                    phase: 0.0,
                }),
                gradient: None,
            },
            contours: vec![RenderContour {
                points: vec![Vec3::xy(0.0, 0.0), Vec3::xy(20.0, 0.0), Vec3::xy(20.0, 20.0)],
                closed: true,
            }],
            regions: vec![RenderRegion {
                contours: vec![RenderContour {
                    points: vec![
                        Vec3::xy(2.0, 2.0),
                        Vec3::xy(18.0, 2.0),
                        Vec3::xy(18.0, 18.0),
                        Vec3::xy(2.0, 18.0),
                    ],
                    closed: true,
                }],
                fill_rule: CadFillRule::EvenOdd,
                argb: Some(0xFF00_00FF),
                gradient: None,
                is_background_mask: false,
            }],
            bounds: Bounds2::new(0.0, 0.0, 20.0, 20.0),
            image: Some("logo.png".into()),
            text: Some("ROOM 101".into()),
            ..Default::default()
        }],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 20.0, 20.0),
        scene_generation: 0,
    };

    let frame = RenderFrame {
        viewport: Viewport {
            width: 64.0,
            height: 64.0,
            center: Vec3::xy(10.0, 10.0),
            zoom: 2.0,
            ..Default::default()
        },
        background_argb: 0xFF10_1010,
        device_pixel_ratio: 1.0,
        ..Default::default()
    };

    let backend = SkiaRenderBackend::new().with_image_resolver(Box::new(TestImageResolver));
    let svg = backend.render_svg(&scene, &frame);
    assert!(svg.contains("data-layer=\"WALLS\""));
    assert!(svg.contains("stroke-dasharray="));
    assert!(svg.contains("<path d="));
    assert!(svg.contains("ROOM 101"));

    let img = backend.render(&scene, &frame).unwrap();
    assert_eq!(img.width, 64);
    assert_eq!(img.height, 64);
    assert_eq!(img.bytes.len(), 64 * 64 * 4);
    assert!(img
        .bytes
        .chunks_exact(4)
        .any(|px| px != [0x10, 0x10, 0x10, 0xFF]));

    assert!(StudioWebAssets::ferro_xaml().contains("<Window"));
    assert!(StudioWebAssets::index_html().contains("/api/cad/render"));

    let mut app = FerroStudioApp::new("line");
    let st = app
        .dispatch(FerroStudioCommand::ZoomToFit {
            layout: "Model".into(),
            margin_ratio: 0.1,
        })
        .unwrap();
    assert_eq!(st.active_layout, "Model");
    let st2 = app
        .dispatch(FerroStudioCommand::TogglePanel {
            panel: FerroStudioPanel::AgentChat,
        })
        .unwrap();
    assert!(!st2.active_panels.contains(&FerroStudioPanel::AgentChat));
}

#[test]
fn studio_http_server_live_loopback_tcp_requests() {
    let mut hub = StudioDocumentHub::new();
    hub.open_sample("doc-1", "line");
    let server = StudioHttpServer::bind("127.0.0.1:0", hub).expect("bind loopback");
    let mut handle = server.spawn().expect("spawn server");
    let addr = handle.local_addr();

    let send_raw = |req: &str| -> String {
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream.write_all(req.as_bytes()).expect("write");
        let mut buf = String::new();
        stream.read_to_string(&mut buf).expect("read");
        buf
    };

    let resp_root = send_raw("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp_root.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_root.contains("netDxf Shadow Studio"));

    let resp_docs = send_raw("GET /api/documents HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp_docs.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_docs.contains("\"doc-1\""));

    let resp_svg = send_raw("GET /api/cad/render?doc=doc-1 HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp_svg.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_svg.contains("<svg"));

    let resp_dxf = send_raw("GET /api/save?doc=doc-1 HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp_dxf.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_dxf.contains("SECTION") && resp_dxf.contains("EOF"));

    let tool_body = r#"{"tool":"dxf.types.describe","arguments":{"type":"Line"}}"#;
    let resp_tool = send_raw(&format!(
        "POST /api/studio/agents/call HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
        tool_body.len(),
        tool_body
    ));
    assert!(resp_tool.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_tool.contains("\"Line\""));

    handle.shutdown();
}
