#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process;

use netdxf::entities::{Circle, EntityObject, Line, Text};
use netdxf::header::DxfVersion;
use netdxf::io::{DxfRawDocument, DxfRawHandleIndex, DxfRawHandleIndexOptions};
use netdxf::{DxfDocument, DxfVersionCompatibilityReport, Vector3};

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut files: Vec<String> = Vec::new();
    let mut demo = false;
    let mut target = DxfVersion::AutoCad2000;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => {
                demo = true;
                i += 1;
            }
            "--target" if i + 1 < args.len() => {
                target = match args[i + 1].to_ascii_uppercase().as_str() {
                    "R2000" | "AC1015" => DxfVersion::AutoCad2000,
                    "R2004" | "AC1018" => DxfVersion::AutoCad2004,
                    "R2007" | "AC1021" => DxfVersion::AutoCad2007,
                    "R2010" | "AC1024" => DxfVersion::AutoCad2010,
                    "R2013" | "AC1027" => DxfVersion::AutoCad2013,
                    "R2018" | "AC1032" => DxfVersion::AutoCad2018,
                    other => {
                        eprintln!("Unsupported target version '{other}'");
                        process::exit(2);
                    }
                };
                i += 2;
            }
            "--help" | "-h" => {
                println!(
                    "netdxf-field-audit — DXF raw handle, field, and version compatibility auditor\n\
                     Usage: netdxf-field-audit [--demo] [--target R2000|R2004|R2007|R2010|R2013|R2018] <file.dxf ...>"
                );
                return;
            }
            path => {
                files.push(path.to_string());
                i += 1;
            }
        }
    }

    if demo || files.is_empty() {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        doc.entities.add(EntityObject::Line(Box::new(Line::new(
            Vector3::ZERO,
            Vector3::new(100.0, 50.0, 0.0),
        ))));
        doc.entities.add(EntityObject::Circle(Box::new(Circle::new(
            Vector3::new(50.0, 25.0, 0.0),
            20.0,
        ))));
        doc.entities.add(EntityObject::Text(Box::new(Text::new(
            "Audit Sample",
            Vector3::new(10.0, 10.0, 0.0),
            3.5,
        ))));
        let bytes = doc.save_to_bytes(false).expect("serialize demo DXF");
        audit_bytes("<demo>", &bytes, target);
        if files.is_empty() {
            return;
        }
    }

    let mut had_error = false;
    for file in &files {
        let path = Path::new(file);
        match fs::read(path) {
            Ok(bytes) => {
                if !audit_bytes(file, &bytes, target) {
                    had_error = true;
                }
            }
            Err(e) => {
                eprintln!("[ERROR] {file}: {e}");
                had_error = true;
            }
        }
    }
    if had_error {
        process::exit(1);
    }
}

fn audit_bytes(label: &str, bytes: &[u8], target: DxfVersion) -> bool {
    let raw = match DxfRawDocument::load_from_bytes(bytes) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[ERROR] {label}: raw load failed: {e}");
            return false;
        }
    };
    let handle_index = match DxfRawHandleIndex::create(&raw, DxfRawHandleIndexOptions::default()) {
        Ok(idx) => idx,
        Err(e) => {
            eprintln!("[ERROR] {label}: handle index failed: {e}");
            return false;
        }
    };
    let doc = match DxfDocument::load_from_bytes(bytes) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[ERROR] {label}: semantic load failed: {e}");
            return false;
        }
    };
    let compat = DxfVersionCompatibilityReport::analyze(&doc, target);
    let field_records = raw
        .sections
        .iter()
        .filter(|s| s.name.eq_ignore_ascii_case("OBJECTS"))
        .flat_map(|s| s.records.iter())
        .filter(|r| r.name.eq_ignore_ascii_case("FIELD"))
        .count();

    println!(
        "{label}: version={:?} binary={} sections={} tags={} entities={} layers={} blocks={} fields={} handle_occurrences={} handle_diagnostics={} compat_issues={}",
        doc.drawing_variables.acad_ver,
        raw.is_binary,
        raw.sections.len(),
        raw.tags.len(),
        doc.entities.len(),
        doc.layers.len(),
        doc.blocks.len(),
        field_records,
        handle_index.occurrences().len(),
        handle_index.diagnostics().len(),
        compat.issues.len(),
    );
    true
}
