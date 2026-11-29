#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use netdxf::entities::{
    Arc, Circle, Ellipse, EntityObject, Line, MText, Polyline2D, Polyline2DVertex, Spline, Text,
};
use netdxf::header::DxfVersion;
use netdxf::tables::Layer;
use netdxf::{AciColor, DxfDocument, Vector3};

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut out_dir: Option<PathBuf> = None;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" if i + 1 < args.len() => {
                out_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--help" | "-h" => {
                println!(
                    "test-dxf-document — generates and verifies multi-version ASCII/Binary DXF samples\n\
                     Usage: test-dxf-document [--out <directory>]"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                process::exit(2);
            }
        }
    }

    let mut doc = build_sample_document();
    let versions = [
        ("r2000", DxfVersion::AutoCad2000),
        ("r2007", DxfVersion::AutoCad2007),
        ("r2018", DxfVersion::AutoCad2018),
    ];

    if let Some(ref dir) = out_dir {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("Failed to create output directory: {e}");
            process::exit(1);
        }
    }

    for (tag, version) in versions {
        doc.drawing_variables.acad_ver = version;
        for (mode, is_binary) in [("ascii", false), ("binary", true)] {
            let bytes = match doc.save_to_bytes(is_binary) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Save failed ({tag}/{mode}): {e}");
                    process::exit(1);
                }
            };
            let reloaded = match DxfDocument::load_from_bytes(&bytes) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("Reload failed ({tag}/{mode}): {e}");
                    process::exit(1);
                }
            };
            assert_eq!(
                reloaded.entities.len(),
                doc.entities.len(),
                "entity count mismatch on {tag}/{mode}"
            );
            if let Some(ref dir) = out_dir {
                let path = dir.join(format!("sample_{tag}_{mode}.dxf"));
                if let Err(e) = fs::write(&path, &bytes) {
                    eprintln!("Failed to write {}: {e}", path.display());
                    process::exit(1);
                }
            }
            println!(
                "[OK] {tag}/{mode}: {} bytes, {} entities, {} layers",
                bytes.len(),
                reloaded.entities.len(),
                reloaded.layers.len()
            );
        }
    }
}

fn build_sample_document() -> DxfDocument {
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    if let Ok(mut layer) = Layer::new("GEOMETRY") {
        layer.color = AciColor::from_index(3).unwrap_or(AciColor::DEFAULT);
        doc.layers.add(layer);
    }

    doc.entities.add(EntityObject::Line(Box::new(Line::new(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(100.0, 0.0, 0.0),
    ))));
    doc.entities.add(EntityObject::Circle(Box::new(Circle::new(
        Vector3::new(50.0, 50.0, 0.0),
        25.0,
    ))));
    doc.entities.add(EntityObject::Arc(Box::new(Arc::new(
        Vector3::new(50.0, 50.0, 0.0),
        35.0,
        0.0,
        180.0,
    ))));
    doc.entities
        .add(EntityObject::Ellipse(Box::new(Ellipse::new(
            Vector3::new(140.0, 50.0, 0.0),
            40.0,
            20.0,
        ))));
    let poly = Polyline2D::new(
        vec![
            Polyline2DVertex::new(0.0, 0.0),
            Polyline2DVertex::new(100.0, 0.0),
            Polyline2DVertex::new(100.0, 80.0),
            Polyline2DVertex::new(0.0, 80.0),
        ],
        true,
    );
    doc.entities
        .add(EntityObject::Polyline2D(Box::new(poly)));
    let spline = Spline::from_control_points(
        vec![
            Vector3::new(0.0, 100.0, 0.0),
            Vector3::new(30.0, 130.0, 0.0),
            Vector3::new(70.0, 70.0, 0.0),
            Vector3::new(100.0, 100.0, 0.0),
        ],
        3,
        false,
    );
    doc.entities.add(EntityObject::Spline(Box::new(spline)));
    doc.entities.add(EntityObject::Text(Box::new(Text::new(
        "netDxf Rust Sample",
        Vector3::new(10.0, -15.0, 0.0),
        5.0,
    ))));
    doc.entities.add(EntityObject::MText(Box::new(MText::new(
        "Line 1\\PLine 2",
        Vector3::new(10.0, -30.0, 0.0),
        4.0,
    ))));
    doc
}
