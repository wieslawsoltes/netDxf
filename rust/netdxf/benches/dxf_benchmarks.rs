#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Instant;

use netdxf::entities::{
    Arc, Circle, Dimension, DimensionBlock, EntityObject, Line, PeriodicSplineExactEvaluation,
    Polyline2D, Polyline2DVertex,
};
use netdxf::header::DxfVersion;
use netdxf::io::{DxfRawDocument, DxfRawHandleIndex, DxfRawHandleIndexOptions};
use netdxf::tables::DimensionStyle;
use netdxf::{DxfDocument, Vector2, Vector3};

fn bench(name: &str, iterations: u32, mut f: impl FnMut()) {
    // Warmup
    f();
    let start = Instant::now();
    for _ in 0..iterations {
        f();
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_secs_f64() * 1e6 / (iterations as f64);
    println!("{name:<42} {iterations:>5} iters | {per_iter_us:>9.1} us/iter");
}

fn build_benchmark_document(entity_groups: usize) -> DxfDocument {
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    for i in 0..entity_groups {
        let base = (i as f64) * 20.0;
        doc.entities.add(EntityObject::Line(Box::new(Line::new(
            Vector3::new(base, 0.0, 0.0),
            Vector3::new(base + 15.0, 10.0, 0.0),
        ))));
        doc.entities.add(EntityObject::Circle(Box::new(Circle::new(
            Vector3::new(base + 7.5, 5.0, 0.0),
            4.0,
        ))));
        doc.entities.add(EntityObject::Arc(Box::new(Arc::new(
            Vector3::new(base + 7.5, 5.0, 0.0),
            6.0,
            15.0,
            165.0,
        ))));
        doc.entities
            .add(EntityObject::Polyline2D(Box::new(Polyline2D::new(
                vec![
                    Polyline2DVertex::new(base, 12.0),
                    Polyline2DVertex::new(base + 12.0, 12.0),
                    Polyline2DVertex::new(base + 12.0, 22.0),
                    Polyline2DVertex::new(base, 22.0),
                ],
                true,
            ))));
    }
    doc
}

fn main() {
    let mut doc = build_benchmark_document(50); // 200 entities
    let ascii_bytes = doc.save_to_bytes(false).expect("ascii save");
    let binary_bytes = doc.save_to_bytes(true).expect("binary save");

    println!(
        "netdxf benchmarks (200 entities: ASCII {} B, Binary {} B)",
        ascii_bytes.len(),
        binary_bytes.len()
    );

    bench("dxf_save_ascii_200", 20, || {
        let b = doc.save_to_bytes(false).expect("save");
        black_box(b);
    });
    bench("dxf_load_ascii_200", 20, || {
        let d = DxfDocument::load_from_bytes(&ascii_bytes).expect("load");
        black_box(d.entities.len());
    });
    bench("dxf_save_binary_200", 20, || {
        let b = doc.save_to_bytes(true).expect("save");
        black_box(b);
    });
    bench("dxf_load_binary_200", 20, || {
        let d = DxfDocument::load_from_bytes(&binary_bytes).expect("load");
        black_box(d.entities.len());
    });
    let raw_doc = DxfRawDocument::load_from_bytes(&ascii_bytes).expect("raw doc");
    bench("raw_handle_index_create", 30, || {
        let idx = DxfRawHandleIndex::create(&raw_doc, DxfRawHandleIndexOptions::default())
            .expect("index");
        black_box(idx.occurrences().len());
    });

    let ctrl = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(20.0, 30.0, 0.0),
        Vector3::new(50.0, 20.0, 0.0),
        Vector3::new(60.0, -10.0, 0.0),
        Vector3::new(30.0, -25.0, 0.0),
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(20.0, 30.0, 0.0),
        Vector3::new(50.0, 20.0, 0.0),
    ];
    let weights = vec![1.0; ctrl.len()];
    let knots: Vec<f64> = (0..12).map(|i| i as f64).collect();
    bench("periodic_spline_exact_eval_32", 50, || {
        let mut sum = 0.0;
        for i in 0..32 {
            let t = 3.0 + (i as f64) / 32.0;
            let p = PeriodicSplineExactEvaluation::evaluate(&ctrl, &weights, &knots, 3, t, 0, false)
                .expect("eval");
            sum += p.x + p.y;
        }
        black_box(sum);
    });

    let dim = Dimension::linear(
        Vector2::new(0.0, 0.0),
        Vector2::new(100.0, 0.0),
        20.0,
        0.0,
    );
    let style = DimensionStyle::default();
    bench("dimension_block_build_linear", 200, || {
        let blk = DimensionBlock::build(&dim, &style, "*D1");
        black_box(blk.entities.len());
    });
}
