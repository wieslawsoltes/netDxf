#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use netdxf::blocks::Block;
use netdxf::entities::{
    Arc, AttributeDefinition, Circle, Dimension, DxfTag, Ellipse, EntityObject, Hatch,
    HatchBoundaryPath, HatchBoundaryPathEdge, HatchGradientPattern, HatchGradientPatternType,
    HatchPattern, Insert, Line, MText, MTextBackgroundFill, MTextColumnStorage, MTextColumnType,
    MTextColumns, Polyline2D, Polyline2DVertex, Spline, Text,
};
use netdxf::header::DxfVersion;
use netdxf::objects::{DxfDatabaseObjectPayload, DxfWipeoutVariables, DxfXRecord};
use netdxf::tables::Layer;
use netdxf::{AciColor, DxfDocument, Vector2, Vector3};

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
                    "test-dxf-document — generates and verifies multi-version ASCII/Binary/R12 DXF samples\n\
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
    doc.build_dimension_blocks = true;

    let versions = [
        ("r12", DxfVersion::AutoCad12),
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
        let modes: &[(&str, bool)] = if version == DxfVersion::AutoCad12 {
            &[("ascii", false)]
        } else {
            &[("ascii", false), ("binary", true)]
        };
        for &(mode, is_binary) in modes {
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
            if version != DxfVersion::AutoCad12 {
                assert_eq!(
                    reloaded.entities.len(),
                    doc.entities.len(),
                    "entity count mismatch on {tag}/{mode}"
                );
            } else {
                assert!(
                    !reloaded.entities.is_empty(),
                    "R12 reload should retain entities"
                );
            }
            if let Some(ref dir) = out_dir {
                let path = dir.join(format!("sample_{tag}_{mode}.dxf"));
                if let Err(e) = fs::write(&path, &bytes) {
                    eprintln!("Failed to write {}: {e}", path.display());
                    process::exit(1);
                }
            }
            println!(
                "[OK] {tag}/{mode}: {} bytes, {} entities, {} blocks, {} layers",
                bytes.len(),
                reloaded.entities.len(),
                reloaded.blocks.len(),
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
    doc.entities.add(EntityObject::Polyline2D(Box::new(poly)));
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

    // MText with columns and background fill
    let mut mtext = MText::new("Column 1\\PColumn 2", Vector3::new(10.0, -30.0, 0.0), 4.0);
    mtext.columns = Some(MTextColumns {
        column_type: MTextColumnType::Static,
        storage: MTextColumnStorage::Direct,
        count: 2,
        flow_reversed: false,
        auto_height: false,
        width: 40.0,
        gutter: 5.0,
        defined_height: 20.0,
        stored_total_width: Some(85.0),
        heights: vec![20.0, 20.0],
        embedded_insertion_point: None,
        embedded_reference_width: None,
        embedded_text_direction: None,
        linked_columns: Vec::new(),
    });
    mtext.background_fill = Some(MTextBackgroundFill::from_color(
        AciColor::from_index(2).unwrap_or(AciColor::DEFAULT),
        1.5,
    ));
    doc.entities.add(EntityObject::MText(Box::new(mtext)));

    // Block + AttributeDefinition + Insert
    let mut blk = Block::new("VALVE_SYM").expect("block");
    blk.entities.push(EntityObject::Circle(Box::new(Circle::new(
        Vector3::ZERO,
        5.0,
    ))));
    let mut attdef = AttributeDefinition::new("TAG");
    attdef.value = "V-101".to_string();
    blk.attribute_definitions.insert("TAG".to_string(), attdef);
    doc.blocks.add(blk);

    let mut ins = Insert::new("VALVE_SYM");
    ins.position = Vector3::new(180.0, 20.0, 0.0);
    ins.attributes
        .push(netdxf::entities::Attribute::new("TAG", "V-202"));
    doc.entities.add(EntityObject::Insert(Box::new(ins)));

    // Solid + Pattern + Gradient Hatch
    let rect_edges = vec![
        HatchBoundaryPathEdge::Line {
            start: Vector2::new(0.0, 0.0),
            end: Vector2::new(20.0, 0.0),
        },
        HatchBoundaryPathEdge::Line {
            start: Vector2::new(20.0, 0.0),
            end: Vector2::new(20.0, 20.0),
        },
        HatchBoundaryPathEdge::Line {
            start: Vector2::new(20.0, 20.0),
            end: Vector2::new(0.0, 20.0),
        },
        HatchBoundaryPathEdge::Line {
            start: Vector2::new(0.0, 20.0),
            end: Vector2::new(0.0, 0.0),
        },
    ];
    doc.entities.add(EntityObject::Hatch(Box::new(Hatch::new(
        HatchPattern::solid(),
        vec![HatchBoundaryPath::new(rect_edges.clone())],
    ))));
    doc.entities.add(EntityObject::Hatch(Box::new(Hatch::new(
        HatchPattern::net(),
        vec![HatchBoundaryPath::new(rect_edges.clone())],
    ))));
    let mut grad_hatch = Hatch::new(
        HatchPattern::solid(),
        vec![HatchBoundaryPath::new(rect_edges)],
    );
    grad_hatch.gradient = Some(HatchGradientPattern::two_color_gradient(
        AciColor::from_index(1).unwrap_or(AciColor::DEFAULT),
        AciColor::from_index(5).unwrap_or(AciColor::DEFAULT),
        HatchGradientPatternType::Linear,
    ));
    doc.entities.add(EntityObject::Hatch(Box::new(grad_hatch)));

    // Linear Dimension (synthesized via DimensionBlock when build_dimension_blocks = true)
    doc.entities.add(EntityObject::Dimension(Box::new(
        Dimension::linear(
            Vector2::new(0.0, 0.0),
            Vector2::new(100.0, 0.0),
            15.0,
            0.0,
        ),
    )));

    // WipeoutVariables + XRecord
    let mut wv = DxfWipeoutVariables::new();
    wv.display_frame = 2;
    doc.wipeout_variables = Some(wv);
    let mut xr = DxfXRecord::new();
    xr.entries.push(DxfTag::new(1, "NETDXF_SAMPLE"));
    xr.entries.push(DxfTag::new(70, "42"));
    let root = doc.object_database.root_handle().to_string();
    let _ = doc
        .object_database
        .register(DxfDatabaseObjectPayload::XRecord(xr), Some(&root), None);

    doc
}
