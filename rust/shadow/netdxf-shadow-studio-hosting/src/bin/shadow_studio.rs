#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::process;

use netdxf_shadow_rendering::{RenderFrame, Viewport};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
use netdxf_shadow_studio_core::StudioDocumentHub;
use netdxf_shadow_studio_hosting::StudioHttpServer;

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut host = "127.0.0.1".to_string();
    let mut port = 8080u16;
    let mut sample = "line".to_string();
    let mut file_path: Option<String> = None;
    let mut render_svg_out: Option<String> = None;
    let mut once = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--host" if i + 1 < args.len() => {
                host = args[i + 1].clone();
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                port = args[i + 1].parse::<u16>().unwrap_or(8080);
                i += 2;
            }
            "--sample" if i + 1 < args.len() => {
                sample = args[i + 1].clone();
                i += 2;
            }
            "--file" if i + 1 < args.len() => {
                file_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--render-svg" if i + 1 < args.len() => {
                render_svg_out = Some(args[i + 1].clone());
                i += 2;
            }
            "--once" => {
                once = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "shadow-studio — netDxf Shadow Studio HTTP/Skia server\n\
                     Usage: shadow-studio [--host 127.0.0.1] [--port 8080] [--sample line] [--file path.dxf] [--render-svg out.svg] [--once]"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                process::exit(2);
            }
        }
    }

    let mut hub = StudioDocumentHub::new();
    let doc_id = if let Some(ref path) = file_path {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("Failed to read DXF file '{path}': {e}");
                process::exit(1);
            }
        };
        if let Err(e) = hub.load(path.clone(), &bytes) {
            eprintln!("Failed to load DXF file '{path}': {e}");
            process::exit(1);
        }
        path.clone()
    } else {
        hub.open_sample("doc-1", &sample);
        "doc-1".to_string()
    };

    if let Some(svg_path) = render_svg_out {
        let studio = hub.studio_mut(&doc_id).expect("document loaded");
        let scene = studio.compile_render_scene("Model");
        let mut viewport = Viewport::default();
        if !scene.bounds.is_empty() {
            viewport.center = scene.bounds.center();
            let zx = (viewport.width * 0.9) / scene.bounds.width().max(1e-6);
            let zy = (viewport.height * 0.9) / scene.bounds.height().max(1e-6);
            viewport.zoom = zx.min(zy).clamp(1e-4, 1e6);
        }
        let frame = RenderFrame {
            viewport,
            background_argb: 0xFF18_1A1F,
            device_pixel_ratio: 1.0,
            ..Default::default()
        };
        let svg = SkiaRenderBackend::new().render_svg(&scene, &frame);
        if let Err(e) = fs::write(&svg_path, svg) {
            eprintln!("Failed to write SVG '{svg_path}': {e}");
            process::exit(1);
        }
        println!(
            "Rendered {} items from '{doc_id}' to '{svg_path}'.",
            scene.items.len()
        );
        return;
    }

    let addr = format!("{host}:{port}");
    let server = match StudioHttpServer::bind(&addr, hub) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to bind Studio HTTP server on '{addr}': {e}");
            process::exit(1);
        }
    };
    let bound = server.local_addr().map(|a| a.to_string()).unwrap_or(addr);
    println!("netDxf Shadow Studio listening on http://{bound}/ (document: {doc_id})");

    if once {
        if let Err(e) = server.serve_one() {
            eprintln!("HTTP request error: {e}");
            process::exit(1);
        }
    } else {
        loop {
            if let Err(e) = server.serve_one() {
                eprintln!("HTTP connection error: {e}");
            }
        }
    }
}
