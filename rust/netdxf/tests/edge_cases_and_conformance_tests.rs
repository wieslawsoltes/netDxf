use netdxf::entities::*;
use netdxf::tables::{is_valid_name, Layer, Linetype, TextStyle};
use netdxf::{
    BezierCurveCubic, DxfDocument, DxfError, MathHelper, Vector2, Vector3,
};

#[test]
fn table_name_validation_and_reserved_protection() {
    assert!(is_valid_name("MyLayer_1"));
    assert!(!is_valid_name(""));
    assert!(!is_valid_name("   "));
    for bad in ["a/b", "a\\b", "a:b", "a*b", "a?b", "a<b", "a>b", "a|b", "a;b", "a,b", "a=b"] {
        assert!(!is_valid_name(bad), "should reject {bad}");
        assert!(Layer::new(bad).is_err());
    }

    let mut doc = DxfDocument::new();
    // Reserved table objects cannot be removed
    assert!(matches!(
        doc.layers.remove(Layer::DEFAULT_NAME),
        Err(DxfError::CannotRemove { .. })
    ));
    assert!(matches!(
        doc.linetypes.remove(Linetype::CONTINUOUS_NAME),
        Err(DxfError::CannotRemove { .. })
    ));
    assert!(matches!(
        doc.text_styles.remove(TextStyle::DEFAULT_NAME),
        Err(DxfError::CannotRemove { .. })
    ));

    // User layer can be added and removed case-insensitively
    doc.layers.add(Layer::new("TempLayer").unwrap());
    assert!(doc.layers.contains("templayer"));
    assert!(doc.layers.remove("TEMPLAYER").is_ok());
    assert!(!doc.layers.contains("TempLayer"));
}

#[test]
fn spline_matches_cubic_bezier_exactly() {
    let p0 = Vector3::new(0.0, 0.0, 0.0);
    let p1 = Vector3::new(2.0, 8.0, 1.0);
    let p2 = Vector3::new(8.0, 8.0, -1.0);
    let p3 = Vector3::new(10.0, 0.0, 0.0);

    let bezier = BezierCurveCubic::new(p0, p1, p2, p3);
    let spline = Spline::from_control_points(vec![p0, p1, p2, p3], 3, false);

    for i in 0..=20 {
        let t = i as f64 / 20.0;
        let b = bezier.calculate_point(t);
        let s = spline.evaluate(t).expect("spline evaluate failed");
        assert!(
            b.equals_with(s, 1e-10),
            "mismatch at t={t}: bezier={b}, spline={s}"
        );
    }
}

#[test]
fn polyline2d_reverse_negates_bulges_and_swaps_widths() {
    let mut v0 = Polyline2DVertex::with_bulge(0.0, 0.0, 0.5);
    v0.start_width = 1.0;
    v0.end_width = 2.0;
    let v1 = Polyline2DVertex::with_bulge(10.0, 0.0, -0.25);
    let v2 = Polyline2DVertex::new(10.0, 10.0);

    let mut pl = Polyline2D::new(vec![v0, v1, v2], false);
    pl.reverse();

    assert_eq!(pl.vertexes[0].position, Vector2::new(10.0, 10.0));
    assert!(MathHelper::is_equal(pl.vertexes[0].bulge, 0.25));
    assert_eq!(pl.vertexes[1].position, Vector2::new(10.0, 0.0));
    assert!(MathHelper::is_equal(pl.vertexes[1].bulge, -0.5));
    // Segment widths follow the outgoing edge (matching C# netDxf Polyline2D.Reverse)
    assert!(MathHelper::is_equal(pl.vertexes[1].start_width, 2.0));
    assert!(MathHelper::is_equal(pl.vertexes[1].end_width, 1.0));
    assert_eq!(pl.vertexes[2].position, Vector2::new(0.0, 0.0));
    assert!(MathHelper::is_equal(pl.vertexes[2].start_width, 0.0));
    assert!(MathHelper::is_equal(pl.vertexes[2].end_width, 0.0));
}

#[test]
fn core_netdxf_p0_p1_regression_roundtrip_and_geometry() {
    use netdxf::entities::{
        Arc, Dimension, Ellipse, EntityObject, Hatch, HatchBoundaryPath, HatchBoundaryPathEdge,
        HatchFillType, HatchPattern, HatchPatternLineDefinition, Helix, MText, Spline,
    };
    use netdxf::header::DxfVersion;
    use netdxf::objects::Group;
    use netdxf::tables::{ApplicationRegistry, Layer};
    use netdxf::{DxfDocument, Matrix3, Transparency, Vector3};

    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

    // 1. Multiple APPIDs (even-numbered entries must not be skipped)
    for app_name in ["APP_A", "APP_B", "APP_C", "APP_D"] {
        doc.application_registries
            .insert(ApplicationRegistry::new(app_name).unwrap());
    }

    // 2. Layer transparency via AcCmTransparency XData
    let mut tr_layer = Layer::new("TRANS_LAYER").unwrap();
    tr_layer.transparency = Transparency::from_cad_index(50);
    doc.layers.insert(tr_layer);

    // 3. Elliptical arc polar <-> eccentric roundtrip (ratio = 0.2, 45..135 deg)
    let mut ell = Ellipse::new(Vector3::new(10.0, 20.0, 0.0), 20.0, 4.0);
    ell.rotation = 30.0;
    ell.start_angle = 45.0;
    ell.end_angle = 135.0;
    doc.add_entity(ell);

    // 4. Rotated MText + plain_text edge cases
    let mut mt = MText::new(
        r"\pxql;Diameter %%c10 \S1/2; \U+00B0C",
        Vector3::new(5.0, 6.0, 0.0),
        2.5,
    );
    mt.rotation = 42.5;
    assert_eq!(mt.plain_text(), "Diameter Ø10 1/2 °C");
    doc.add_entity(mt);

    // 5. Patterned Hatch with line definitions + Ellipse edge + seed point
    let mut pat = HatchPattern::line();
    pat.fill = HatchFillType::PatternFill;
    pat.line_definitions = vec![HatchPatternLineDefinition {
        angle: 45.0,
        origin: Vector2::ZERO,
        delta: Vector2::new(0.0, 3.175),
        dash_pattern: vec![5.0, -2.5],
    }];
    let bp = HatchBoundaryPath::new(vec![HatchBoundaryPathEdge::Ellipse {
        center: Vector2::new(0.0, 0.0),
        end_major_axis: Vector2::new(10.0, 0.0),
        minor_ratio: 0.5,
        start_angle: 0.0,
        end_angle: 360.0,
        is_counter_clockwise: true,
    }]);
    let mut hatch = Hatch::new(pat, vec![bp]);
    hatch.seed_points.push(Vector2::new(1.0, 1.0));
    doc.add_entity(hatch);

    // 6. Helix & Diametric Dimension
    doc.add_entity(Helix::new(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0), 3.0, 2.0));
    doc.add_entity(Dimension::diametric(
        Vector2::new(0.0, 0.0),
        Vector2::new(10.0, 0.0),
    ));

    // 7. Named Group
    doc.groups.insert(Group::new("MY_CUSTOM_GROUP").unwrap());

    // Roundtrip ASCII and Binary
    for is_binary in [false, true] {
        let mut buf = Vec::new();
        doc.save_to_writer(&mut buf, is_binary).unwrap();
        let loaded = DxfDocument::load_from_reader(std::io::Cursor::new(&buf)).unwrap();

        for app_name in ["APP_A", "APP_B", "APP_C", "APP_D"] {
            assert!(
                loaded.application_registries.contains(app_name),
                "missing APPID {app_name} (binary={is_binary})"
            );
        }
        let l = loaded.layers.get("TRANS_LAYER").unwrap();
        assert_eq!(l.transparency.value(), 50);

        let loaded_ell = loaded
            .entities
            .iter()
            .find_map(|e| match e {
                EntityObject::Ellipse(el) => Some(el),
                _ => None,
            })
            .unwrap();
        assert!(
            (loaded_ell.start_angle - 45.0).abs() < 1e-4,
            "start_angle={}",
            loaded_ell.start_angle
        );
        assert!(
            (loaded_ell.end_angle - 135.0).abs() < 1e-4,
            "end_angle={}",
            loaded_ell.end_angle
        );

        let loaded_mt = loaded
            .entities
            .iter()
            .find_map(|e| match e {
                EntityObject::MText(m) => Some(m),
                _ => None,
            })
            .unwrap();
        assert!((loaded_mt.rotation - 42.5).abs() < 1e-4);

        let loaded_h = loaded
            .entities
            .iter()
            .find_map(|e| match e {
                EntityObject::Hatch(h) => Some(h),
                _ => None,
            })
            .unwrap();
        assert_eq!(loaded_h.pattern.line_definitions.len(), 1);
        assert_eq!(loaded_h.seed_points.len(), 1);
        assert_eq!(loaded_h.boundary_paths.len(), 1);

        assert!(loaded
            .entities
            .iter()
            .any(|e| matches!(e, EntityObject::Helix(_))));
        assert!(loaded.groups.contains("MY_CUSTOM_GROUP"));
    }

    // 8. Arc reflection preserves 90 deg sweep (does not invert to 270 deg)
    let mut arc = Arc::new(Vector3::ZERO, 10.0, 0.0, 90.0);
    arc.transform_by(Matrix3::scale(-1.0, 1.0, 1.0), Vector3::ZERO);
    let sweep = MathHelper::normalize_angle(arc.end_angle - arc.start_angle);
    assert!((sweep - 90.0).abs() < 1e-6, "reflected arc sweep={sweep}");

    // 9. Spline::split with empty weights must not panic
    let mut sp = Spline::from_control_points(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 10.0, 0.0),
            Vector3::new(10.0, 10.0, 0.0),
            Vector3::new(15.0, 0.0, 0.0),
        ],
        3,
        false,
    );
    sp.weights.clear();
    let (l_sp, r_sp) = sp.split(0.5).expect("split should succeed");
    assert!(!l_sp.control_points.is_empty() && !r_sp.control_points.is_empty());

    // 10. Point-line distance with non-unit direction
    let d2 = MathHelper::point_line_distance_2d(
        Vector2::new(0.0, 5.0),
        Vector2::ZERO,
        Vector2::new(10.0, 0.0),
    );
    assert!((d2 - 5.0).abs() < 1e-9);
}

#[test]
fn text_alignment_all_variants_roundtrip() {
    let all = [
        TextAlignment::TopLeft,
        TextAlignment::TopCenter,
        TextAlignment::TopRight,
        TextAlignment::MiddleLeft,
        TextAlignment::MiddleCenter,
        TextAlignment::MiddleRight,
        TextAlignment::BottomLeft,
        TextAlignment::BottomCenter,
        TextAlignment::BottomRight,
        TextAlignment::BaselineLeft,
        TextAlignment::BaselineCenter,
        TextAlignment::BaselineRight,
        TextAlignment::Aligned,
        TextAlignment::Middle,
        TextAlignment::Fit,
    ];
    for a in all {
        let (h, v) = a.to_dxf_codes();
        assert_eq!(TextAlignment::from_dxf_codes(h, v), a);
    }
}

#[test]
fn malformed_and_truncated_inputs_return_err_without_panic() {
    assert!(DxfDocument::load_from_bytes(b"").is_err());
    assert!(DxfDocument::load_from_bytes(b"NOT_A_CODE\nVALUE\n").is_err());
    assert!(DxfDocument::load_from_bytes(b"0\n").is_err());
    assert!(DxfDocument::load_from_bytes(b"AutoCAD Binary DXF\r\n\x1a\0\xFF").is_err());
}
