#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::process;

use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpServer, ShadowMcpTools};
use netdxf_shadow_studio_core::Studio;
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut sample = "line".to_string();
    let mut file_path: Option<String> = None;
    let mut describe = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--sample" if i + 1 < args.len() => {
                sample = args[i + 1].clone();
                i += 2;
            }
            "--file" if i + 1 < args.len() => {
                file_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--describe" => {
                describe = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "shadow-agent-host — stdio JSON-RPC 2.0 MCP/ACP server for netDxf.Shadow\n\
                     Usage: shadow-agent-host [--sample line] [--file path.dxf] [--describe]"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                process::exit(2);
            }
        }
    }

    let studio = if let Some(ref path) = file_path {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("Failed to read DXF file '{path}': {e}");
                process::exit(1);
            }
        };
        match Studio::from_dxf_bytes(path.clone(), &bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to load DXF file '{path}': {e}");
                process::exit(1);
            }
        }
    } else {
        Studio::from_sample("agent-doc", &sample)
    };

    let ctx = ShadowMcpContext::new(studio.current_snapshot());
    if describe {
        let out = json!({
            "server": "netdxf-shadow-agent-host",
            "instructions": ShadowMcpServer::INSTRUCTIONS,
            "documentId": studio.document_id,
            "tools": ShadowMcpTools::standard_tool_names(),
            "summary": ctx.document_summary(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string())
        );
        return;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let Ok(raw) = line else {
            break;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                let _ = writeln!(out, "{err}");
                let _ = out.flush();
                continue;
            }
        };

        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "serverInfo": { "name": "netdxf-shadow-agent-host", "version": "0.1.0" },
                    "instructions": ShadowMcpServer::INSTRUCTIONS,
                    "capabilities": { "tools": {} }
                }
            }),
            "tools/list" => {
                let tools: Vec<Value> = ShadowMcpTools::standard_tool_names()
                    .iter()
                    .map(|name| json!({ "name": name, "inputSchema": { "type": "object" } }))
                    .collect();
                json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } })
            }
            "tools/call" => {
                let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let tool_args = params.get("arguments").cloned().unwrap_or(Value::Null);
                match ShadowMcpTools::invoke(&ctx, tool_name, &tool_args) {
                    Ok(result) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": result.to_string() }],
                            "structuredContent": result
                        }
                    }),
                    Err(e) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32602, "message": e }
                    }),
                }
            }
            "shutdown" => {
                let ack = json!({ "jsonrpc": "2.0", "id": id, "result": Value::Null });
                let _ = writeln!(out, "{ack}");
                let _ = out.flush();
                break;
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        if writeln!(out, "{response}").is_err() || out.flush().is_err() {
            break;
        }
    }
}
