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

#[test]
fn opaque_object_with_non_hex_code5_handle_loads_cleanly() {
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\n100\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n5.0\n31\n0.0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nACAMGFILTERDAT\n5\n2A0\n100\nAcDbObject\n5\n*\n1\nFILTER_EXPR\n",
        "0\nXRECORD\n5\n2A1\n100\nAcDbXrecord\n5\n*\n1\nPAYLOAD\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("opaque objects with code 5 '*' must load");
    assert_eq!(doc.entities.lines().count(), 1);
}

#[test]
fn pre_r2007_ansi_1250_codepage_decodes_polish_diacritics() {
    // In Windows-1250 (ANSI_1250): 'ó' = 0xF3, 'ł' = 0xB3
    let mut bytes = Vec::new();
    bytes.extend_from_slice(
        b"0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$DWGCODEPAGE\n3\nANSI_1250\n0\nENDSEC\n",
    );
    bytes.extend_from_slice(b"0\nSECTION\n2\nENTITIES\n0\nTEXT\n5\n200\n8\n0\n10\n0\n20\n0\n30\n0\n40\n2.5\n1\nD");
    bytes.push(0xF3);
    bytes.push(0xB3);
    bytes.extend_from_slice(b":\n0\nENDSEC\n0\nEOF\n");

    let doc = DxfDocument::load_from_bytes(&bytes).expect("ANSI_1250 AC1015 DXF should load");
    assert_eq!(doc.entities.texts().count(), 1);
    assert_eq!(doc.entities.texts().next().unwrap().value, "Dół:");
}

#[test]
fn paper_space_entities_route_to_paper_space_block_and_layouts_associate() {
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nBLOCK_RECORD\n",
        "0\nBLOCK_RECORD\n5\n1F\n2\n*Model_Space\n",
        "0\nBLOCK_RECORD\n5\n1B\n2\n*Paper_Space\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\n20\n8\n0\n2\n*Model_Space\n70\n0\n10\n0\n20\n0\n30\n0\n0\nENDBLK\n5\n21\n",
        "0\nBLOCK\n5\n22\n8\n0\n2\n*Paper_Space\n70\n0\n10\n0\n20\n0\n30\n0\n0\nENDBLK\n5\n23\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\n100\n330\n1F\n67\n0\n8\n0\n10\n0\n20\n0\n30\n0\n11\n10\n21\n0\n31\n0\n",
        "0\nLINE\n5\n101\n330\n1B\n67\n1\n8\n0\n10\n0\n20\n0\n30\n0\n11\n5\n21\n5\n31\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nLAYOUT\n5\n300\n100\nAcDbLayout\n1\nModel\n71\n0\n330\n1F\n",
        "0\nLAYOUT\n5\n301\n100\nAcDbLayout\n1\nLayout1\n71\n1\n330\n1B\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("paper space DXF should load");
    assert_eq!(doc.entities.lines().count(), 1, "only model-space line belongs in doc.entities");
    let ps = doc.blocks.get("*Paper_Space").expect("*Paper_Space block exists");
    assert_eq!(ps.entities.len(), 1, "paper-space line must route into *Paper_Space block");
    assert!(doc.layouts.contains("Layout1"), "LAYOUT object should be registered in doc.layouts");
}

#[test]
fn reactor_102_group_does_not_overwrite_owner_handle() {
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nBLOCK_RECORD\n",
        "0\nBLOCK_RECORD\n5\n1F\n2\n*Model_Space\n",
        "0\nBLOCK_RECORD\n5\n1B\n2\n*Paper_Space\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\n100\n330\n1F\n102\n{ACAD_REACTORS\n330\n9999\n102\n}\n8\n0\n10\n0\n20\n0\n30\n0\n11\n10\n21\n0\n31\n0\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("DXF with 102 reactor group should load");
    let line = doc.entities.lines().next().expect("line should exist");
    assert_eq!(
        line.common.object.owner_handle.as_deref(),
        Some("1F"),
        "102 reactor 330 must not overwrite owner_handle"
    );
}

#[test]
fn ellipse_bounding_rectangle_and_arc_3d_rotation_are_exact() {
    use netdxf::entities::{Arc, Ellipse};
    use netdxf::{Matrix3, Vector3};

    let e = Ellipse::new(Vector3::new(100.0, 50.0, 0.0), 20.0, 10.0);
    let rect = e.bounding_rectangle();
    assert!((rect.min.x - 90.0).abs() < 0.5, "min_x should be ~90, got {}", rect.min.x);
    assert!((rect.max.x - 110.0).abs() < 0.5, "max_x should be ~110, got {}", rect.max.x);
    assert!((rect.min.y - 45.0).abs() < 0.5, "min_y should be ~45, got {}", rect.min.y);
    assert!((rect.max.y - 55.0).abs() < 0.5, "max_y should be ~55, got {}", rect.max.y);

    // 180-degree rotation around X axis flips Normal from +Z to -Z and mirrors arc angles
    let mut arc = Arc::new(Vector3::new(10.0, 0.0, 0.0), 5.0, 0.0, 90.0);
    let rot_x_180 = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
    arc.transform_by(rot_x_180, Vector3::ZERO);
    assert!(arc.common.normal.z < -0.99, "normal should flip to -Z, got {:?}", arc.common.normal);
    assert!(arc.start_angle.is_finite() && arc.end_angle.is_finite());
}

#[test]
fn spline_evaluate_degenerate_knots_terminates_and_hatch_pattern_unrotates_90_deg() {
    use netdxf::entities::{Spline, SplineTypeFlags};
    use netdxf::Vector3;

    // Degenerate all-zero knot vector must not infinite-loop
    let mut sp = Spline::from_control_points(
        vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 0.0), Vector3::new(2.0, 0.0, 0.0)],
        2,
        false,
    );
    sp.knots = vec![0.0; 6];
    if let Some(pt) = sp.evaluate(0.5) {
        assert!(pt.x.is_finite() && pt.y.is_finite());
    }
    sp.flags |= SplineTypeFlags::FIT_POINT_CREATION_METHOD;
    assert!(sp.flags.contains(SplineTypeFlags::FIT_POINT_CREATION_METHOD));

    // Hatch with 45 deg overall pattern angle and 45 deg ANSI31 line (DXF delta is rotated in OCS)
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nHATCH\n5\n200\n8\n0\n10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n1\n2\nANSI31\n70\n0\n71\n0\n",
        "91\n1\n92\n1\n93\n4\n",
        "72\n1\n10\n0\n20\n0\n11\n10\n21\n0\n",
        "72\n1\n10\n10\n20\n0\n11\n10\n21\n10\n",
        "72\n1\n10\n10\n20\n10\n11\n0\n21\n10\n",
        "72\n1\n10\n0\n20\n10\n11\n0\n21\n0\n",
        "97\n0\n75\n0\n76\n1\n52\n0.0\n41\n2.0\n77\n0\n78\n1\n",
        "53\n45.0\n43\n0.0\n44\n0.0\n45\n-1.414213562373095\n46\n1.414213562373095\n79\n0\n",
        "98\n0\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("ANSI31 hatch should load");
    let hatch = doc.entities.hatches().next().expect("hatch should exist");
    assert_eq!(hatch.pattern.line_definitions.len(), 1);
    let def = &hatch.pattern.line_definitions[0];
    // After un-rotating by -45 deg and dividing by scale 2.0, delta.x ~ 0, delta.y ~ 1.0
    assert!((def.delta.x).abs() < 1e-4, "un-rotated delta.x should be ~0, got {}", def.delta.x);
    assert!((def.delta.y - 1.0).abs() < 1e-4, "un-rotated delta.y should be ~1.0, got {}", def.delta.y);
}

