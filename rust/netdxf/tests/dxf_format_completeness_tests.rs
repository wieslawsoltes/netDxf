use std::io::Cursor;

use netdxf::blocks::Block;
use netdxf::clipping_boundary::ClippingBoundary;
use netdxf::entities::*;
use netdxf::header::DxfVersion;
use netdxf::io::{
    decode_dxf_escapes, encode_dxf_string, sanitize_ascii_dxf_string, DxfR12Codec, DxfReader,
    DxfTag as IoDxfTag, ICodeValueWriter, TextCodeValueWriter,
};
use netdxf::objects::{
    DxfDatabaseObjectPayload, DxfDictionary, DxfDictionaryVariable, DxfOpaqueObject,
    DxfPlotSettingsObject, DxfSpatialFilter, DxfWipeoutVariables, ImageDefinition, Layout,
    PlotPaperUnits, PlotRotation, PlotType, UnderlayDefinition,
};
use netdxf::tables::{
    DimensionStyle, DimensionStyleFitOptions, DimensionStyleFitTextMove, DimensionStyleOverride,
    DimensionStyleOverrideType, DimensionStyleOverrideValue, DimensionStyleTextDirection,
    DimensionStyleTextHorizontalPlacement, DimensionStyleTextVerticalPlacement,
    DimensionStyleTolerancesDisplayMethod, DimensionStyleTolerancesVerticalPlacement, FontStyle,
    Layer, Linetype, LinetypeSegment, LinetypeSegmentRotationType, ShapeStyle, TableObject,
    TextStyle, UcsOrthographicType, VPort, View, UCS,
};
use netdxf::units::{
    AngleUnitType, DrawingUnits, FractionFormatType, ImageResolutionUnits, LinearUnitType,
};
use netdxf::{
    AciColor, DxfDocument, Lineweight, Transparency, Vector2, Vector3, XData, XDataCode,
    XDataRecord, XDataValue,
};

#[test]
fn entity_common_metadata_and_transparency_roundtrip_ascii_and_binary() {
    // Spec-accurate 0x0200_0000 transparency decoding & opacity calculation
    let alpha_half = 0x0200_0080_u32 as i32;
    let t_half = Transparency::from_dxf_alpha_value(alpha_half);
    assert!(!t_half.is_by_layer() && !t_half.is_by_block());
    assert!((t_half.effective_opacity() - 0.5).abs() < 0.02);
    assert!(Transparency::from_dxf_alpha_value(0x0100_0000).is_by_block());
    assert!(Transparency::from_dxf_alpha_value(0x0300_0000).is_by_layer());

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let mut line = Line::new(Vector3::ZERO, Vector3::new(10.0, 5.0, 0.0));
        line.common.color = AciColor::from_rgb(12, 180, 240);
        line.common.color_name = "RAL CLASSIC$RAL 5015".to_string();
        line.common.shadow_mode = EntityShadowMode::Receive;
        line.common.plot_style_handle = Some("A1B".to_string());
        line.common.material_handle = Some("C2D".to_string());
        line.common.proxy_graphics = Some(vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02]);
        line.common.object.extension_dictionary_handle = Some("33F".to_string());
        line.common.reactors.push("22A".to_string());
        doc.add_entity(line);

        let bytes = doc.save_to_bytes(is_binary).expect("save common metadata");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload common metadata");
        let loaded = reloaded.entities.lines().next().expect("line");

        assert!(loaded.common.color.use_true_color);
        assert_eq!(loaded.common.color.r, 12);
        assert_eq!(loaded.common.color.g, 180);
        assert_eq!(loaded.common.color.b, 240);
        assert_eq!(loaded.common.color_name, "RAL CLASSIC$RAL 5015");
        assert_eq!(loaded.common.shadow_mode, EntityShadowMode::Receive);
        assert_eq!(loaded.common.plot_style_handle.as_deref(), Some("A1B"));
        assert_eq!(loaded.common.material_handle.as_deref(), Some("C2D"));
        assert_eq!(
            loaded.common.proxy_graphics.as_deref(),
            Some(&[0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02][..])
        );
        assert_eq!(
            loaded.common.object.extension_dictionary_handle.as_deref(),
            Some("33F")
        );
        assert!(loaded.common.reactors.iter().any(|r| r == "22A"));
    }
}

#[test]
fn active_paper_space_written_in_entities_and_secondary_in_blocks() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        doc.add_entity(Line::new(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0)));

        // Entity on active *Paper_Space
        if let Some(ps) = doc.blocks.get_mut(Block::PAPER_SPACE_NAME) {
            let mut ps_line = Line::new(Vector3::new(1.0, 1.0, 0.0), Vector3::new(20.0, 1.0, 0.0));
            ps_line.common.is_paper_space = true;
            ps.add_entity(ps_line);
        }

        // Secondary paper space *Paper_Space0
        let mut ps0 = Block::new_unchecked("*Paper_Space0", false);
        ps0.add_entity(Circle::new(Vector3::new(50.0, 50.0, 0.0), 10.0));
        doc.blocks.insert(ps0);
        let mut layout2 = Layout::new("Layout2").expect("layout2");
        layout2.associated_block_name = "*Paper_Space0".to_string();
        layout2.tab_order = 2;
        doc.layouts.add(layout2);

        let bytes = doc.save_to_bytes(is_binary).expect("save paper space");
        if !is_binary {
            let text = String::from_utf8_lossy(&bytes);
            let entities_pos = text.find("ENTITIES\r\n").or_else(|| text.find("ENTITIES\n")).unwrap();
            let objects_pos = text.find("OBJECTS\r\n").or_else(|| text.find("OBJECTS\n")).unwrap();
            let entities_sec = &text[entities_pos..objects_pos];
            // Active *Paper_Space line must appear in ENTITIES with group 67 = 1
            assert!(entities_sec.contains("\n 67\n1\n") || entities_sec.contains("\r\n 67\r\n1\r\n") || entities_sec.contains("\n67\n1\n") || entities_sec.contains("\r\n67\r\n1\r\n"));
        }

        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload paper space");
        assert_eq!(reloaded.entities.lines().count(), 1);
        let ps_blk = reloaded
            .blocks
            .get(Block::PAPER_SPACE_NAME)
            .expect("*Paper_Space");
        assert_eq!(ps_blk.entities.len(), 1);
        let ps0_blk = reloaded.blocks.get("*Paper_Space0").expect("*Paper_Space0");
        assert_eq!(ps0_blk.entities.len(), 1);
    }
}

#[test]
fn image_wipeout_and_underlay_full_geometry_roundtrip() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut img_def =
            ImageDefinition::new("SitePhoto", "photos/site.png", 1024, 768).expect("imagedef");
        img_def.horizontal_resolution = 300.0;
        img_def.vertical_resolution = 300.0;
        img_def.resolution_units = ImageResolutionUnits::Inches;
        doc.image_definitions.add(img_def);

        let mut img = Image::new("SitePhoto", Vector3::new(10.0, 20.0, 5.0), 100.0, 75.0);
        img.image_size = Vector2::new(1024.0, 768.0);
        img.rotation = 30.0;
        img.brightness = 65;
        img.contrast = 55;
        img.fade = 15;
        img.clipping = true;
        img.clip_mode_inverted = true;
        img.reactor_handle = Some("CAFE".to_string());
        img.clipping_boundary = Some(ClippingBoundary::polygonal(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(800.0, 0.0),
            Vector2::new(800.0, 600.0),
            Vector2::new(100.0, 600.0),
        ]));
        doc.add_entity(img);

        let mut wipeout = Wipeout::new(ClippingBoundary::polygonal(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(20.0, 0.0),
            Vector2::new(20.0, 10.0),
            Vector2::new(5.0, 12.0),
        ]));
        wipeout.elevation = 3.5;
        wipeout.clip_mode_inverted = true;
        wipeout.brightness = 45;
        wipeout.contrast = 60;
        wipeout.fade = 10;
        doc.add_entity(wipeout);
        let mut wv = DxfWipeoutVariables::new();
        wv.display_frame = 2;
        doc.wipeout_variables = Some(wv);

        let mut pdf_def =
            UnderlayDefinition::new(UnderlayType::PDF, "FloorPlan", "plans/floor1.pdf")
                .expect("pdfdef");
        pdf_def.item_name = "Page 2".to_string();
        doc.underlay_pdf_definitions.add(pdf_def);

        let mut pdf = Underlay::new(UnderlayType::PDF, "FloorPlan");
        pdf.position = Vector3::new(5.0, 15.0, 2.0);
        pdf.scale = Vector2::new(2.0, 3.0);
        pdf.scale_z_value = 4.0;
        pdf.rotation = 45.0;
        pdf.contrast = 80;
        pdf.fade = 25;
        pdf.display_options = UnderlayDisplayFlags::SHOW_UNDERLAY
            | UnderlayDisplayFlags::CLIPPING_ON
            | UnderlayDisplayFlags::MONOCHROME;
        pdf.clipping_boundary = Some(ClippingBoundary::rectangular(
            Vector2::new(1.0, 2.0),
            Vector2::new(11.0, 22.0),
        ));
        doc.add_entity(pdf);

        let bytes = doc.save_to_bytes(is_binary).expect("save raster/underlay");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload raster/underlay");

        // IMAGEDEF + IMAGE
        let r_def = reloaded.image_definitions.get("SitePhoto").expect("SitePhoto");
        assert_eq!(r_def.file, "photos/site.png");
        assert_eq!(r_def.width, 1024);
        assert_eq!(r_def.height, 768);
        assert_eq!(r_def.resolution_units, ImageResolutionUnits::Inches);

        let r_img = reloaded.entities.images().next().expect("image");
        assert_eq!(r_img.definition_name, "SitePhoto");
        assert!((r_img.width - 100.0).abs() < 1e-4);
        assert!((r_img.height - 75.0).abs() < 1e-4);
        assert!((r_img.rotation - 30.0).abs() < 1e-4);
        assert_eq!(r_img.brightness, 65);
        assert_eq!(r_img.contrast, 55);
        assert_eq!(r_img.fade, 15);
        assert!(r_img.clipping);
        assert!(r_img.clip_mode_inverted);
        assert_eq!(r_img.reactor_handle.as_deref(), Some("CAFE"));
        assert_eq!(r_img.clipping_boundary.as_ref().unwrap().vertexes.len(), 4);

        // WIPEOUT + WIPEOUTVARIABLES
        let r_wo = reloaded.entities.wipeouts().next().expect("wipeout");
        assert_eq!(r_wo.clipping_boundary.vertexes.len(), 4);
        assert!((r_wo.elevation - 3.5).abs() < 1e-4);
        assert!(r_wo.clip_mode_inverted);
        assert_eq!(r_wo.brightness, 45);
        assert_eq!(r_wo.contrast, 60);
        assert_eq!(r_wo.fade, 10);
        assert!((r_wo.clipping_boundary.vertexes[1].x - 20.0).abs() < 1e-4);
        assert!((r_wo.clipping_boundary.vertexes[3].y - 12.0).abs() < 1e-4);
        assert_eq!(
            reloaded.wipeout_variables.as_ref().map(|w| w.display_frame),
            Some(2)
        );

        // PDFDEFINITION + PDFUNDERLAY
        let r_pdef = reloaded
            .underlay_pdf_definitions
            .get("FloorPlan")
            .expect("FloorPlan");
        assert_eq!(r_pdef.file, "plans/floor1.pdf");
        assert_eq!(r_pdef.item_name, "Page 2");
        let r_pdf = reloaded.entities.underlays().next().expect("underlay");
        assert_eq!(r_pdf.definition_name, "FloorPlan");
        assert!((r_pdf.scale.x - 2.0).abs() < 1e-6);
        assert!((r_pdf.scale.y - 3.0).abs() < 1e-6);
        assert!((r_pdf.scale_z() - 4.0).abs() < 1e-6);
        assert!((r_pdf.rotation - 45.0).abs() < 1e-4);
        assert_eq!(r_pdf.contrast, 80);
        assert_eq!(r_pdf.fade, 25);
        assert!(r_pdf.clipping_boundary.is_some());

        // CLASSES auto-generation check
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "IMAGE"));
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "IMAGEDEF"));
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "WIPEOUT"));
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "WIPEOUTVARIABLES"));
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "PDFUNDERLAY"));
        assert!(reloaded.classes.iter().any(|c| c.dxf_name == "PDFDEFINITION"));
    }
}

#[test]
fn text_shape_tolerance_helix_mline_mesh_hatch_viewport_and_poly_roundtrip() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        doc.layers.add(Layer::new("FrozenLyr").expect("layer"));

        // Text with thickness
        let mut txt = Text::new("Hello %%uWorld%%u", Vector3::new(1.0, 2.0, 3.0), 2.5);
        txt.thickness = 1.75;
        assert_eq!(txt.plain_text(), "Hello World");
        doc.add_entity(txt);

        // MText with 431 color name and %% / \M+ escapes
        let mut mt = MText::new("Line1\\PLine2 %%oOver%%o", Vector3::new(0.0, 10.0, 0.0), 3.0);
        mt.background_fill = Some(MTextBackgroundFill {
            flags: MTextBackgroundFillFlags::USE_COLOR,
            scale_factor: 1.25,
            color: Some(AciColor::from_rgb(200, 100, 50)),
            color_name: Some("PANTONE$158".to_string()),
            transparency: Some(Transparency::from_cad_index(20)),
        });
        assert!(mt.plain_text().contains("Over"));
        doc.add_entity(mt);

        // Shape with non-Z normal and thickness
        let mut sh = Shape::new("ARROW", "ltypeshp.shx", Vector3::new(4.0, 5.0, 6.0), 2.0);
        sh.common.normal = Vector3::normalize(Vector3::new(0.0, 1.0, 1.0));
        sh.thickness = 0.5;
        doc.add_entity(sh);

        // Tolerance with rotation, normal, and text height
        let mut tol = Tolerance::new("{\\Fgdt;j}%%v0.05%%vA", Vector3::new(2.0, 3.0, 4.0));
        tol.rotation = 35.0;
        tol.text_height = 4.2;
        doc.add_entity(tol);

        // Helix with attached spline
        let mut helix = Helix::create(
            Vector3::new(1.0, 2.0, 0.0),
            Vector3::new(6.0, 2.0, 0.0),
            Vector3::UNIT_Z,
            3.0,
            2.5,
            false,
            HelixConstraint::TurnHeight,
        );
        let sp = Spline::from_control_points(
            vec![
                Vector3::new(6.0, 2.0, 0.0),
                Vector3::new(1.0, 7.0, 0.6),
                Vector3::new(-4.0, 2.0, 1.2),
                Vector3::new(1.0, -3.0, 1.8),
            ],
            3,
            false,
        );
        helix.spline = Some(sp);
        doc.add_entity(helix);

        // MLine with segment & area fill params
        let mut ml = MLine::new(vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0)]);
        ml.vertexes[0].distances = vec![vec![0.5, 0.0], vec![-0.5, 0.0]];
        ml.vertexes[0].area_fill_params = vec![vec![0.25], vec![-0.25]];
        doc.add_entity(ml);

        // Mesh with edges & creases & subdivision level
        let mut mesh = Mesh::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(1.0, 1.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            vec![vec![0, 1, 2, 3]],
        );
        mesh.subdivision_level = 2;
        mesh.edges.push(MeshEdge {
            start_vertex_index: 0,
            end_vertex_index: 1,
            crease: 0.75,
        });
        doc.add_entity(mesh);

        // Hatch with spline tangents, source_handles, and gradient color names/stops
        let mut path = HatchBoundaryPath::new(vec![HatchBoundaryPathEdge::Spline {
            degree: 3,
            is_rational: false,
            is_periodic: false,
            knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            control_points: vec![
                (Vector2::new(0.0, 0.0), 1.0),
                (Vector2::new(1.0, 2.0), 1.0),
                (Vector2::new(3.0, 2.0), 1.0),
                (Vector2::new(4.0, 0.0), 1.0),
            ],
            fit_points: Vec::new(),
            start_tangent: Some(Vector2::new(1.0, 0.5)),
            end_tangent: Some(Vector2::new(1.0, -0.5)),
        }]);
        path.source_handles.push("1A2B".to_string());
        let mut hatch = Hatch::new(HatchPattern::solid(), vec![path]);
        hatch.associative = true;
        hatch.gradient = Some(HatchGradientPattern {
            gradient_type: HatchGradientPatternType::Linear,
            color1: AciColor::from_rgb(255, 0, 0),
            color2: AciColor::from_rgb(0, 0, 255),
            color_name1: "COLORBOOK$RED".to_string(),
            color_name2: "COLORBOOK$BLUE".to_string(),
            color_stops: vec![0.0, 1.0],
            single_color: false,
            tint: 0.0,
            angle: 45.0,
            centered: true,
            shift: 0.0,
        });
        doc.add_entity(hatch);

        // Viewport with UCS + frozen layer name
        let mut vp = Viewport::new();
        vp.ucs_origin = Vector3::new(1.0, 2.0, 3.0);
        vp.ucs_x_axis_dir = Vector3::UNIT_Y;
        vp.ucs_y_axis_dir = Vector3::new(-1.0, 0.0, 0.0);
        vp.ucs_orthographic_type = 1;
        vp.elevation = 7.5;
        vp.frozen_layers.push("FrozenLyr".to_string());
        doc.add_entity(vp);

        // PolyfaceMesh with face layer/color and XData
        let mut pf = PolyfaceMesh::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            vec![PolyfaceMeshFace {
                vertex_indexes: vec![1, 2, 3],
                face_color: Some(AciColor::from_cad_index(3)),
                face_layer: Some("FrozenLyr".to_string()),
                ..PolyfaceMeshFace::new(Vec::new())
            }],
        );
        let mut xd = XData::new("NETDXF_APP");
        xd.x_data_record
            .push(XDataRecord::new(XDataCode::String, XDataValue::String("pf_tag".to_string())));
        pf.common.object.add_xdata(xd);
        doc.add_entity(pf);

        // Insert with Attribute + XData + lock position + visibility
        let mut blk = Block::new("TagBlk").expect("blk");
        let mut attdef = AttributeDefinition::new("CODE");
        attdef.is_position_locked = true;
        attdef.linetype_scale_value = 2.5;
        blk.add_attribute_definition(attdef);
        doc.blocks.add(blk);
        let mut ins = Insert::new("TagBlk");
        ins.position = Vector3::ZERO;
        let mut att = Attribute::new("CODE", "A-100");
        att.is_position_locked = true;
        att.linetype_scale_value = 1.5;
        ins.attributes.push(att);
        doc.add_entity(ins);

        let bytes = doc.save_to_bytes(is_binary).expect("save entities");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload entities");

        assert!((reloaded.entities.texts().next().unwrap().thickness - 1.75).abs() < 1e-6);
        let r_mt = reloaded.entities.mtexts().next().unwrap();
        assert_eq!(
            r_mt.background_fill.as_ref().and_then(|b| b.color_name.as_deref()),
            Some("PANTONE$158")
        );
        let r_sh = reloaded.entities.shapes().next().unwrap();
        assert!((r_sh.thickness - 0.5).abs() < 1e-6);
        assert!((r_sh.position.x - 4.0).abs() < 1e-4);
        assert!((r_sh.position.y - 5.0).abs() < 1e-4);
        assert!((r_sh.position.z - 6.0).abs() < 1e-4);

        let r_tol = reloaded.entities.tolerances().next().unwrap();
        assert!((r_tol.rotation - 35.0).abs() < 1e-4);
        assert!((r_tol.text_height - 4.2).abs() < 1e-4);

        let r_hel = reloaded.entities.helices().next().unwrap();
        assert!((r_hel.turns - 3.0).abs() < 1e-6);
        assert!((r_hel.turn_height - 2.5).abs() < 1e-6);
        assert!(!r_hel.handedness);
        assert!(r_hel.spline.as_ref().is_some_and(|s| s.control_points.len() == 4));

        let r_ml = reloaded.entities.mlines().next().unwrap();
        assert_eq!(r_ml.vertexes[0].distances.len(), 2);
        assert_eq!(r_ml.vertexes[0].area_fill_params[0], vec![0.25]);

        let r_mesh = reloaded.entities.meshes().next().unwrap();
        assert_eq!(r_mesh.subdivision_level, 2);
        assert_eq!(r_mesh.edges.len(), 1);
        assert!((r_mesh.edges[0].crease - 0.75).abs() < 1e-6);

        let r_hatch = reloaded.entities.hatches().next().unwrap();
        assert_eq!(r_hatch.boundary_paths[0].source_handles, vec!["1A2B".to_string()]);
        match &r_hatch.boundary_paths[0].edges[0] {
            HatchBoundaryPathEdge::Spline {
                start_tangent,
                end_tangent,
                ..
            } => {
                assert!(start_tangent.is_some());
                assert!(end_tangent.is_some());
            }
            _ => panic!("expected spline edge"),
        }
        let r_grad = r_hatch.gradient.as_ref().unwrap();
        assert_eq!(r_grad.color_name1, "COLORBOOK$RED");
        assert_eq!(r_grad.color_name2, "COLORBOOK$BLUE");

        let r_vp = reloaded.entities.viewports().next().unwrap();
        assert!((r_vp.ucs_origin.z - 3.0).abs() < 1e-6);
        assert!((r_vp.elevation - 7.5).abs() < 1e-6);
        assert_eq!(r_vp.ucs_orthographic_type, 1);

        let r_pf = reloaded.entities.polyface_meshes().next().unwrap();
        assert_eq!(r_pf.faces[0].face_layer.as_deref(), Some("FrozenLyr"));
        assert_eq!(r_pf.faces[0].face_color.map(|c| c.index), Some(3));
        assert!(r_pf.end_sequence_handle.is_some());
        assert!(r_pf.common.object.x_data.contains_key("NETDXF_APP"));

        let r_ins = reloaded.entities.inserts().next().unwrap();
        assert!(r_ins.attributes[0].is_position_locked);
        assert!((r_ins.attributes[0].linetype_scale_value - 1.5).abs() < 1e-6);
        let r_blk = reloaded.blocks.get("TagBlk").unwrap();
        let r_ad = r_blk.attribute_definitions.values().next().unwrap();
        assert!(r_ad.is_position_locked);
        assert!((r_ad.linetype_scale_value - 2.5).abs() < 1e-6);
    }
}

#[test]
fn solid_trace_face3d_triangle_omitted_fourth_vertex_defaults_to_third() {
    let dxf = concat!(
        "0\nSECTION\n2\nENTITIES\n",
        "0\nSOLID\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n12\n5\n22\n8\n",
        "0\nTRACE\n8\n0\n10\n1\n20\n1\n11\n11\n21\n1\n12\n6\n22\n9\n",
        "0\n3DFACE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n4\n21\n0\n31\n0\n12\n2\n22\n3\n32\n5\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("load triangles");
    let sol = doc.entities.solids().next().expect("solid");
    assert_eq!(sol.fourth_vertex, sol.third_vertex);
    let tr = doc.entities.traces().next().expect("trace");
    assert_eq!(tr.fourth_vertex, tr.third_vertex);
    let f3 = doc.entities.faces3d().next().expect("face3d");
    assert_eq!(f3.fourth_vertex, f3.third_vertex);
}

#[test]
fn tables_dimstyle_dstyle_and_objects_database_roundtrip() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // Layer with description, frozen in new viewports, color_name, plot_style, material
        let mut layer = Layer::new("Walls").expect("layer");
        layer.description = "Load-bearing exterior walls".to_string();
        layer.is_frozen_in_new_viewports = true;
        layer.color = AciColor::from_rgb(120, 80, 40);
        layer.color_name = "RAL$8001".to_string();
        layer.plot_style_handle = Some("1F0".to_string());
        layer.material_handle = Some("2F0".to_string());
        doc.layers.add(layer);

        // TextStyle with TrueType font family & bold+italic flags
        let mut ts = TextStyle::new("TitleTTF", "arialbi.ttf").expect("ts");
        ts.font_family_name = "Arial".to_string();
        ts.font_style = FontStyle::BOLD | FontStyle::ITALIC;
        ts.last_height = 5.5;
        doc.text_styles.add(ts);

        // ShapeStyle + complex Linetype with Text & Shape segments
        doc.shape_styles
            .add(ShapeStyle::new("LTypeShp", "ltypeshp.shx").expect("ss"));
        let mut lt = Linetype::new("GAS_LINE").expect("lt");
        lt.description = "Gas ----GAS----".to_string();
        lt.segments = vec![
            LinetypeSegment::Simple { length: 12.7 },
            LinetypeSegment::Text {
                length: -5.08,
                text: "GAS".to_string(),
                style: "TitleTTF".to_string(),
                offset: Vector2::new(-5.08, -1.27),
                rotation_type: LinetypeSegmentRotationType::Absolute,
                rotation: 15.0,
                scale: 2.54,
            },
            LinetypeSegment::Shape {
                length: -2.0,
                name: String::new(),
                shape_number: 132,
                style: "LTypeShp".to_string(),
                offset: Vector2::new(0.0, 0.5),
                rotation_type: LinetypeSegmentRotationType::Relative,
                rotation: 0.0,
                scale: 1.0,
            },
        ];
        doc.linetypes.add(lt);

        // Full DimensionStyle
        let mut ds = DimensionStyle::new("ArchDetail").expect("ds");
        ds.dim_prefix = "L=".to_string();
        ds.dim_suffix = "mm".to_string();
        ds.text_style = "TitleTTF".to_string();
        ds.dim_line_linetype = "GAS_LINE".to_string();
        ds.dim_line_lineweight = Lineweight::W35;
        ds.ext_line_lineweight = Lineweight::W18;
        ds.ext_line_fixed = true;
        ds.ext_line_fixed_length = 4.5;
        ds.text_fill_color = Some(AciColor::from_cad_index(2));
        ds.text_vertical_placement = DimensionStyleTextVerticalPlacement::Above;
        ds.text_horizontal_placement = DimensionStyleTextHorizontalPlacement::OverExtLine1;
        ds.text_direction = DimensionStyleTextDirection::RightToLeft;
        ds.fit_options = DimensionStyleFitOptions::TextFirst;
        ds.fit_text_move = DimensionStyleFitTextMove::OverDimLineWithLeader;
        ds.dim_length_units = LinearUnitType::Architectural;
        ds.dim_angular_units = AngleUnitType::DegreesMinutesSeconds;
        ds.fractional_type = FractionFormatType::Diagonal;
        ds.decimal_separator = ',';
        ds.suppress_linear_leading_zeros = true;
        ds.suppress_angular_trailing_zeros = true;
        ds.alternate_units.enabled = true;
        ds.alternate_units.multiplier = 0.03937;
        ds.alternate_units.prefix = "[".to_string();
        ds.alternate_units.suffix = "in]".to_string();
        ds.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Deviation;
        ds.tolerances.upper_limit = 0.2;
        ds.tolerances.lower_limit = 0.1;
        ds.tolerances.vertical_placement = DimensionStyleTolerancesVerticalPlacement::Top;
        doc.dimension_styles.add(ds);

        // Dimension with DSTYLE overrides
        let mut dim = Dimension::linear(Vector2::ZERO, Vector2::new(100.0, 0.0), 15.0, 0.0);
        dim.style = "ArchDetail".to_string();
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::ArrowSize,
                DimensionStyleOverrideValue::Float64(4.25),
            )
            .unwrap(),
        );
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TextStyle,
                DimensionStyleOverrideValue::String("TitleTTF".to_string()),
            )
            .unwrap(),
        );
        doc.add_entity(dim);

        // UCS with orthographic origin + View + VPort + BlockRecord units/layout_handle
        let mut ucs = UCS::new("SiteUCS").expect("ucs");
        ucs.orthographic_view_type = Some(UcsOrthographicType::Top);
        ucs.set_orthographic_origin(UcsOrthographicType::Front, Vector3::new(1.0, 2.0, 3.0));
        doc.ucss.add(ucs);

        let mut view = View::new("IsoView").expect("view");
        view.lens_length = 35.0;
        view.rotation = 12.5;
        view.ucs_name = Some("SiteUCS".to_string());
        doc.views.add(view);

        if let Some(vp) = doc.vports.get_mut(VPort::DEFAULT_NAME) {
            vp.lower_left_corner = Vector2::new(0.1, 0.2);
            vp.upper_right_corner = Vector2::new(0.9, 0.8);
            vp.lens_length = 42.0;
        }
        if let Some(ms) = doc.blocks.get_mut(Block::MODEL_SPACE_NAME) {
            ms.record.units = DrawingUnits::Millimeters;
        }

        // SpatialFilter + PlotSettings + custom Dictionary + DictionaryVariable + OpaqueObject
        let root = doc.object_database.root_handle().to_string();
        let mut sf = DxfSpatialFilter::new();
        sf.set_boundary(vec![Vector2::new(0.0, 0.0), Vector2::new(50.0, 40.0)]);
        sf.origin = Vector3::new(1.0, 2.0, 3.0);
        sf.front_clipping_plane = Some(10.0);
        sf.back_clipping_plane = Some(-10.0);
        sf.block_transform[3] = 99.0;
        doc.object_database
            .set_spatial_filter(&root, sf)
            .expect("set_spatial_filter");

        let mut ps_obj = DxfPlotSettingsObject::new("A1_Sheet");
        ps_obj.settings.paper_units = PlotPaperUnits::Inches;
        ps_obj.settings.paper_rotation = PlotRotation::Degrees180;
        ps_obj.settings.plot_type = PlotType::Window;
        ps_obj.settings.shade_plot_dpi = 600;
        doc.object_database
            .add_plot_settings("A1_Sheet", ps_obj)
            .expect("add_plot_settings");

        let custom_dict = doc
            .object_database
            .register(
                DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
                Some(&root),
                None,
            )
            .expect("custom dict");
        doc.object_database
            .add_dictionary_entry(&root, "MY_APP_DICT", &custom_dict, true)
            .expect("add root entry");
        let dv_h = doc
            .object_database
            .register(
                DxfDatabaseObjectPayload::DictionaryVariable(DxfDictionaryVariable::new("VAL_42")),
                Some(&custom_dict),
                None,
            )
            .expect("dv");
        doc.object_database
            .add_dictionary_entry(&custom_dict, "SETTING_1", &dv_h, true)
            .expect("add dv entry");

        let mut opaque = DxfOpaqueObject::new(
            "CUSTOM_OBJ",
            vec![
                IoDxfTag::new(5, netdxf::io::CodeValue::String("BEEF".to_string())),
                IoDxfTag::new(330, netdxf::io::CodeValue::String(root.clone())),
                IoDxfTag::new(1, netdxf::io::CodeValue::String("OPAQUE_PAYLOAD".to_string())),
            ],
        );
        opaque.object.handle = Some("BEEF".to_string());
        doc.object_database
            .register(
                DxfDatabaseObjectPayload::Opaque(opaque),
                Some(&root),
                Some("BEEF"),
            )
            .expect("register opaque");

        let bytes = doc.save_to_bytes(is_binary).expect("save tables/objects");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload tables/objects");

        // Verify Layer
        let r_layer = reloaded.layers.get("Walls").expect("Walls");
        assert_eq!(r_layer.description, "Load-bearing exterior walls");
        assert!(r_layer.is_frozen_in_new_viewports);
        assert_eq!(r_layer.color_name, "RAL$8001");
        assert_eq!(r_layer.plot_style_handle.as_deref(), Some("1F0"));
        assert_eq!(r_layer.material_handle.as_deref(), Some("2F0"));

        // Verify TextStyle
        let r_ts = reloaded.text_styles.get("TitleTTF").expect("TitleTTF");
        assert_eq!(r_ts.font_family_name, "Arial");
        assert!(r_ts.font_style.contains(FontStyle::BOLD | FontStyle::ITALIC));
        assert!((r_ts.last_height - 5.5).abs() < 1e-6);

        // Verify complex Linetype
        let r_lt = reloaded.linetypes.get("GAS_LINE").expect("GAS_LINE");
        assert_eq!(r_lt.segments.len(), 3);
        match &r_lt.segments[1] {
            LinetypeSegment::Text { text, style, rotation, .. } => {
                assert_eq!(text, "GAS");
                assert_eq!(style, "TitleTTF");
                assert!((rotation - 15.0).abs() < 1e-6);
            }
            _ => panic!("expected Text segment"),
        }
        match &r_lt.segments[2] {
            LinetypeSegment::Shape { shape_number, style, .. } => {
                assert_eq!(*shape_number, 132);
                assert_eq!(style, "LTypeShp");
            }
            _ => panic!("expected Shape segment"),
        }

        // Verify DimensionStyle & Dimension DSTYLE overrides
        let r_ds = reloaded.dimension_styles.get("ArchDetail").expect("ArchDetail");
        assert_eq!(r_ds.dim_prefix, "L=");
        assert_eq!(r_ds.dim_suffix, "mm");
        assert_eq!(r_ds.text_style, "TitleTTF");
        assert_eq!(r_ds.dim_line_linetype, "GAS_LINE");
        assert!(r_ds.ext_line_fixed);
        assert!((r_ds.ext_line_fixed_length - 4.5).abs() < 1e-6);
        assert_eq!(r_ds.text_fill_color.map(|c| c.index), Some(2));
        assert_eq!(r_ds.text_direction, DimensionStyleTextDirection::RightToLeft);
        assert_eq!(r_ds.decimal_separator, ',');
        assert_eq!(
            r_ds.tolerances.display_method,
            DimensionStyleTolerancesDisplayMethod::Deviation
        );
        let r_dim = reloaded.entities.dimensions().next().expect("dim");
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::ArrowSize
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 4.25).abs() < 1e-6)
        }));
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TextStyle
                && matches!(&o.value, DimensionStyleOverrideValue::String(s) if s == "TitleTTF")
        }));

        // Verify UCS, View, VPort
        let r_ucs = reloaded.ucss.get("SiteUCS").expect("SiteUCS");
        assert_eq!(r_ucs.orthographic_view_type, Some(UcsOrthographicType::Top));
        assert_eq!(
            r_ucs.try_get_orthographic_origin(UcsOrthographicType::Front),
            Some(Vector3::new(1.0, 2.0, 3.0))
        );
        let r_view = reloaded.views.get("IsoView").expect("IsoView");
        assert!((r_view.lens_length - 35.0).abs() < 1e-6);
        assert_eq!(r_view.ucs_name.as_deref(), Some("SiteUCS"));
        let r_vp = reloaded.vports.get(VPort::DEFAULT_NAME).expect("*Active");
        assert!((r_vp.lower_left_corner.x - 0.1).abs() < 1e-6);
        assert!((r_vp.upper_right_corner.y - 0.8).abs() < 1e-6);

        // Verify SpatialFilter, PlotSettings, DictionaryVariable, OpaqueObject
        let items = reloaded.object_database.items();
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::SpatialFilter(s)
                if s.boundary_points.len() == 2
                    && s.front_clipping_plane == Some(10.0)
                    && s.back_clipping_plane == Some(-10.0)
                    && (s.block_transform[3] - 99.0).abs() < 1e-6
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::PlotSettings(p)
                if p.settings.paper_units == PlotPaperUnits::Inches
                    && p.settings.paper_rotation == PlotRotation::Degrees180
                    && p.settings.plot_type == PlotType::Window
                    && p.settings.shade_plot_dpi == 600
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::DictionaryVariable(dv) if dv.value == "VAL_42"
        )));
        assert!(items.iter().any(|r| matches!(
            &r.payload,
            DxfDatabaseObjectPayload::Opaque(o)
                if o.object.code_name == "CUSTOM_OBJ"
                    && o.tags.iter().any(|t| t.code == 1 && t.value.as_str() == "OPAQUE_PAYLOAD")
        )));
    }
}

#[test]
fn binary_and_ascii_r12_encoding_escapes_and_robustness() {
    // 1. ASCII and Binary R12 via DxfDocument::save_to_bytes (AutoCad12 dispatch) & DxfR12Codec
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad12);
    doc.drawing_variables.dwg_code_page = "ANSI_1250".to_string();
    doc.add_entity(Line::new(Vector3::ZERO, Vector3::new(10.0, 20.0, 0.0)));
    doc.add_entity(Text::new("Łódź €", Vector3::new(1.0, 2.0, 0.0), 3.0));
    let mut ins = Insert::new("*Model_Space");
    ins.position = Vector3::new(5.0, 5.0, 0.0);
    ins.column_count = 2;
    ins.row_count = 3;
    doc.add_entity(ins);

    let ascii_r12 = doc.save_to_bytes(false).expect("save ascii r12");
    let ascii_text = String::from_utf8_lossy(&ascii_r12);
    assert!(ascii_text.contains("AC1009"));
    assert!(!ascii_text.contains("AcDbEntity"));
    let reloaded_ascii = DxfR12Codec::read_from_bytes(&ascii_r12).expect("read ascii r12");
    assert_eq!(reloaded_ascii.entities.lines().count(), 1);
    assert_eq!(
        reloaded_ascii.entities.texts().next().unwrap().value,
        "Łódź €"
    );

    let bin_r12 = doc.save_to_bytes(true).expect("save binary r12");
    let (ver, is_bin) = DxfReader::check_version(Cursor::new(&bin_r12)).expect("probe bin r12");
    assert_eq!(ver, DxfVersion::AutoCad12);
    assert!(is_bin);
    let reloaded_bin = DxfR12Codec::read_from_bytes(&bin_r12).expect("read binary r12");
    assert_eq!(reloaded_bin.entities.lines().count(), 1);
    assert_eq!(
        reloaded_bin.entities.texts().next().unwrap().value,
        "Łódź €"
    );

    // 2. \U+XXXX (including surrogate pair) and \M+nXXXX CJK escapes + codepage encode
    assert_eq!(decode_dxf_escapes("Temp 20\\U+00B0C"), "Temp 20°C");
    assert_eq!(decode_dxf_escapes("\\U+D83D\\U+DE00"), "😀");
    assert_eq!(decode_dxf_escapes("\\M+182A0"), "あ");
    let encoded_cp1252 = encode_dxf_string(
        "Café Ω",
        netdxf::io::dxf_encoding::resolve_dxf_encoding("ANSI_1252"),
        false,
    );
    assert!(String::from_utf8_lossy(&encoded_cp1252).contains("\\U+03A9"));
    assert_eq!(sanitize_ascii_dxf_string("a\r\nb\nc\0d"), "a b cd");

    // 3. Classic Mac CR-only (\r) line endings + Fortran D exponents + lenient blank handle + .0 ints
    let quirky_dxf = concat!(
        "0\rSECTION\r2\rHEADER\r9\r$ACADVER\r1\rAC1015\r0\rENDSEC\r",
        "0\rSECTION\r2\rENTITIES\r",
        "0\rLINE\r5\r\r8\r0\r62\r1.0\r10\r1.5D+01\r20\r2.5d-01\r30\r0\r11\r20\r21\r30\r31\r0\r",
        "0\rENDSEC\r0\rEOF\r",
    );
    let loaded_quirky =
        DxfDocument::load_from_bytes(quirky_dxf.as_bytes()).expect("load quirky dxf");
    let line = loaded_quirky.entities.lines().next().expect("quirky line");
    assert!((line.start_point.x - 15.0).abs() < 1e-9);
    assert!((line.start_point.y - 0.25).abs() < 1e-9);
    assert_eq!(line.common.color.index, 1);

    // 4. Writer rejects NaN / Infinity floats
    let mut bad_buf = Vec::new();
    let mut tw = TextCodeValueWriter::new(&mut bad_buf);
    assert!(tw.write_f64(10, f64::NAN).is_err());
    assert!(tw.write_f64(10, f64::INFINITY).is_err());
}

#[test]
fn round3_handseed_strictly_greater_than_all_emitted_handles() {
    use netdxf::objects::{LayerState, LayerStateProperties};

    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    let mut line = Line::new(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
    line.common.object.handle = Some("20000".to_string());
    doc.add_entity(line);

    // Add Polyline3D (synthesizes VERTEX/SEQEND handles) and a LayerState (synthesizes xdict/dict/xrecord)
    let pl3 = Polyline3D::new(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(4.0, 5.0, 6.0),
        ],
        false,
    );
    doc.add_entity(pl3);

    let mut ls = LayerState::new("HandseedState").expect("layer state");
    ls.properties.insert(
        "0".to_string(),
        LayerStateProperties::from(doc.layers.get("0").expect("layer 0")),
    );
    doc.layer_states.insert(ls);

    for is_binary in [false, true] {
        let bytes = doc.save_to_bytes(is_binary).expect("save handseed");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload handseed");
        let handseed = u64::from_str_radix(reloaded.drawing_variables.handle_seed.trim(), 16)
            .expect("valid hex $HANDSEED");
        assert!(handseed > 0x20000, "handseed {handseed:#X} must exceed 0x20000");

        if !is_binary {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().map(str::trim).collect();
            let mut max_handle = 0u64;
            let mut i = 0;
            while i + 1 < lines.len() {
                if lines[i] == "5" || lines[i] == "105" {
                    // Skip $HANDSEED itself (preceded by 9 / $HANDSEED)
                    let is_handseed = i >= 2 && lines[i - 2] == "9" && lines[i - 1] == "$HANDSEED";
                    if !is_handseed {
                        if let Ok(h) = u64::from_str_radix(lines[i + 1], 16) {
                            if h > max_handle {
                                max_handle = h;
                            }
                        }
                    }
                }
                i += 2;
            }
            assert!(
                handseed > max_handle,
                "$HANDSEED ({handseed:#X}) must be strictly greater than max emitted handle ({max_handle:#X})"
            );
        }
    }
}

#[test]
fn round3_transparency_from_dxf_alpha_value_everywhere() {
    use netdxf::objects::LayerState;

    // 0x00000000 / 0x03000000 = ByLayer, 0x01000000 = ByBlock, 0x02000080 = ~50% alpha
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nLAYER\n70\n2\n",
        "0\nLAYER\n5\n10\n2\nL_BYBLOCK\n70\n0\n62\n7\n6\nContinuous\n440\n16777216\n",
        "0\nLAYER\n5\n11\n2\nL_ALPHA\n70\n0\n62\n7\n6\nContinuous\n440\n33554560\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\n20\n8\n0\n2\nB1\n70\n2\n10\n0\n20\n0\n30\n0\n",
        "0\nATTDEF\n5\n21\n8\n0\n440\n16777216\n10\n0\n20\n0\n30\n0\n40\n2.5\n1\nDEF\n3\nPROMPT\n2\nTAG\n70\n0\n",
        "0\nENDBLK\n5\n22\n8\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\n30\n8\n0\n440\n50331648\n10\n0\n20\n0\n30\n0\n11\n5\n21\n0\n31\n0\n",
        "0\nMTEXT\n5\n31\n8\n0\n10\n0\n20\n0\n30\n0\n40\n2.5\n1\nHi\n90\n1\n63\n1\n441\n33554560\n",
        "0\nINSERT\n5\n32\n8\n0\n66\n1\n2\nB1\n10\n0\n20\n0\n30\n0\n",
        "0\nATTRIB\n5\n33\n8\n0\n440\n33554560\n10\n0\n20\n0\n30\n0\n40\n2.5\n1\nVAL\n2\nTAG\n70\n0\n",
        "0\nSEQEND\n5\n34\n8\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("load transparency dxf");
    assert!(doc.layers.get("L_BYBLOCK").unwrap().transparency.is_by_block());
    let l_alpha = doc.layers.get("L_ALPHA").unwrap().transparency;
    assert!(!l_alpha.is_by_layer() && !l_alpha.is_by_block());
    assert!((l_alpha.effective_opacity() - 0.5).abs() < 0.02);

    let line = doc.entities.lines().next().expect("line");
    assert!(line.common.transparency.is_by_layer());

    let mt = doc.entities.mtexts().next().expect("mtext");
    let bg_t = mt.background_fill.as_ref().unwrap().transparency.unwrap();
    assert!((bg_t.effective_opacity() - 0.5).abs() < 0.02);

    let ins = doc.entities.inserts().next().expect("insert");
    assert!((ins.attributes[0].transparency.effective_opacity() - 0.5).abs() < 0.02);

    let blk = doc.blocks.get("B1").expect("B1");
    assert!(blk.attribute_definitions.get("TAG").unwrap().transparency.is_by_block());

    // LayerState .las parser
    let las = "AcDbLayerState\n1\nS1\n8\n0\n62\n7\n6\nContinuous\n70\n0\n290\n1\n370\n-3\n440\n16777216\n";
    let ls = LayerState::from_las_text(las).expect("parse las");
    assert!(ls.properties.get("0").unwrap().transparency.is_by_block());
}

#[test]
fn round3_spline_planar_rational_count_policy_and_periodic_eval() {
    use netdxf::DxfSplineCountPolicy;

    // 1. Non-planar 3D non-rational spline must omit 210/220/230, PLANAR, RATIONAL, and 41 weights
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    let sp3d = Spline::from_control_points(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(4.0, 1.0, 5.0),
            Vector3::new(6.0, 3.0, 1.0),
        ],
        3,
        false,
    );
    assert!(!sp3d.has_planar_normal);
    doc.add_entity(sp3d);
    let ascii = String::from_utf8(doc.save_to_bytes(false).expect("save 3d spline")).unwrap();
    let spline_sec = &ascii[ascii.find("AcDbSpline").expect("AcDbSpline")..ascii.find("ENDSEC\n  0\nSECTION\n  2\nOBJECTS").or_else(|| ascii.find("ENDSEC\r\n  0\r\nSECTION\r\n  2\r\nOBJECTS")).unwrap_or(ascii.len())];
    assert!(!spline_sec.contains("\n210\n") && !spline_sec.contains("\r\n210\r\n"));
    assert!(!spline_sec.contains("\n 41\n") && !spline_sec.contains("\r\n 41\r\n"));

    // LegacyOmit omits 72/73/74
    doc.spline_count_policy = DxfSplineCountPolicy::LegacyOmit;
    let ascii_omit = String::from_utf8(doc.save_to_bytes(false).expect("save legacy omit")).unwrap();
    let sp_omit = &ascii_omit[ascii_omit.find("AcDbSpline").unwrap()..ascii_omit.find("OBJECTS").unwrap()];
    assert!(!sp_omit.contains("\n 72\n") && !sp_omit.contains("\r\n 72\r\n"));

    // 2. Planar rational spline preserves has_planar_normal, normal, and 41 weights
    for is_binary in [false, true] {
        let mut pdoc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let mut sp = Spline::from_control_points(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(2.0, 4.0, 0.0),
                Vector3::new(5.0, 1.0, 0.0),
                Vector3::new(8.0, 0.0, 0.0),
            ],
            3,
            false,
        );
        sp.has_planar_normal = true;
        sp.common.normal = Vector3::new(0.0, 0.0, 1.0);
        sp.weights = vec![1.0, 2.5, 1.5, 1.0];
        pdoc.add_entity(sp);
        let bytes = pdoc.save_to_bytes(is_binary).expect("save planar rational");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload planar rational");
        let loaded = reloaded.entities.splines().next().expect("spline");
        assert!(loaded.has_planar_normal);
        assert!(loaded.flags.contains(SplineTypeFlags::PLANAR));
        assert!(loaded.flags.contains(SplineTypeFlags::RATIONAL));
        assert_eq!(loaded.weights.len(), 4);
        assert!((loaded.weights[1] - 2.5).abs() < 1e-9);
    }

    // 3. Unwrapped closed-periodic spline evaluation wraps seamlessly
    let periodic = Spline::from_control_points(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(10.0, 10.0, 0.0),
            Vector3::new(0.0, 10.0, 0.0),
        ],
        3,
        true,
    );
    let p_start = periodic.evaluate(0.0).expect("eval 0.0");
    let p_end = periodic.evaluate(1.0).expect("eval 1.0");
    assert!(
        (p_start - p_end).modulus() < 1e-9,
        "periodic spline start {p_start:?} != end {p_end:?}"
    );
    let poly = periodic.polygonal_vertexes(17);
    assert_eq!(poly.len(), 17);
    assert!((poly[0] - poly[16]).modulus() < 1e-9);
    assert!(periodic.evaluate_derivative(0.5).is_some());
}

#[test]
fn round3_dimension_angular_arc_dim_non_z_normal_and_dstyle() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // 1. 2-line Angular dimension with distinct 15 vs 16 and non-Z normal + horizontal_direction 51
        let mut ang = Dimension::linear(Vector2::ZERO, Vector2::new(10.0, 0.0), 0.0, 0.0);
        ang.dimension_type = DimensionType::Angular;
        ang.common.normal = Vector3::new(0.0, 1.0, 0.0);
        ang.definition_point = Vector3::new(1.0, 2.0, 3.0);
        ang.first_reference_point = Vector3::new(0.0, 2.0, 0.0);
        ang.second_reference_point = Vector3::new(10.0, 2.0, 0.0);
        ang.arc_definition_point = Vector3::new(5.0, 2.0, 5.0);
        ang.second_arc_definition_point = Vector3::new(7.0, 2.0, 8.0);
        ang.text_reference_point = Vector2::new(4.0, 2.0);
        ang.elevation = 6.0;
        ang.horizontal_direction = 30.0;
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::DimPrefix,
                DimensionStyleOverrideValue::String("PRE_".to_string()),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::DimSuffix,
                DimensionStyleOverrideValue::String("_SUF".to_string()),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::AltUnitsPrefix,
                DimensionStyleOverrideValue::String("AP_".to_string()),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::AltUnitsSuffix,
                DimensionStyleOverrideValue::String("_AS".to_string()),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TextVerticalPosition,
                DimensionStyleOverrideValue::Float64(0.75),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::SuppressLinearTrailingZeros,
                DimensionStyleOverrideValue::Bool(true),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::SuppressAngularLeadingZeros,
                DimensionStyleOverrideValue::Bool(true),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TolerancesSuppressLinearTrailingZeros,
                DimensionStyleOverrideValue::Bool(true),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::AltUnitsSuppressLinearLeadingZeros,
                DimensionStyleOverrideValue::Bool(true),
            )
            .unwrap(),
        );
        ang.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TolerancesAltSuppressLinearTrailingZeros,
                DimensionStyleOverrideValue::Bool(true),
            )
            .unwrap(),
        );
        doc.add_entity(ang);

        // 2. ARC_DIMENSION with AcDbArcDimension codes 70/41/42/16/17 isolated from AcDbDimension 70/41/42
        let mut arcd = Dimension::linear(Vector2::ZERO, Vector2::new(5.0, 0.0), 0.0, 0.0);
        arcd.dimension_type = DimensionType::ArcLength;
        arcd.line_spacing_factor = 1.35;
        arcd.measurement = 18.5;
        arcd.is_partial = true;
        arcd.arc_start_parameter = 0.25;
        arcd.arc_end_parameter = 1.75;
        arcd.has_leader = true;
        arcd.leader_point1 = Some(Vector3::new(1.0, 2.0, 0.0));
        arcd.leader_point2 = Some(Vector3::new(3.0, 4.0, 0.0));
        doc.add_entity(arcd);

        let bytes = doc.save_to_bytes(is_binary).expect("save dimensions");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload dimensions");
        let dims: Vec<&Dimension> = reloaded.entities.dimensions().collect();
        assert_eq!(dims.len(), 2);

        let r_ang = dims.iter().find(|d| d.dimension_type == DimensionType::Angular).unwrap();
        assert!((r_ang.arc_definition_point - Vector3::new(5.0, 2.0, 5.0)).modulus() < 1e-6);
        assert!((r_ang.second_arc_definition_point - Vector3::new(7.0, 2.0, 8.0)).modulus() < 1e-6);
        assert!((r_ang.text_reference_point.x - 4.0).abs() < 1e-6);
        assert!((r_ang.text_reference_point.y - 2.0).abs() < 1e-6);
        assert!((r_ang.elevation - 6.0).abs() < 1e-6);
        assert!((r_ang.horizontal_direction - 30.0).abs() < 1e-6);
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::DimPrefix
                && o.value == DimensionStyleOverrideValue::String("PRE_".to_string())
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::DimSuffix
                && o.value == DimensionStyleOverrideValue::String("_SUF".to_string())
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::AltUnitsPrefix
                && o.value == DimensionStyleOverrideValue::String("AP_".to_string())
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TextVerticalPosition
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 0.75).abs() < 1e-9)
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TolerancesSuppressLinearTrailingZeros
                && o.value == DimensionStyleOverrideValue::Bool(true)
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::AltUnitsSuppressLinearLeadingZeros
                && o.value == DimensionStyleOverrideValue::Bool(true)
        }));
        assert!(r_ang.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TolerancesAltSuppressLinearTrailingZeros
                && o.value == DimensionStyleOverrideValue::Bool(true)
        }));

        let r_arc = dims.iter().find(|d| d.dimension_type == DimensionType::ArcLength).unwrap();
        assert!((r_arc.line_spacing_factor - 1.35).abs() < 1e-6);
        assert!((r_arc.measurement - 18.5).abs() < 1e-6);
        assert!(r_arc.is_partial);
        assert!((r_arc.arc_start_parameter - 0.25).abs() < 1e-6);
        assert!((r_arc.arc_end_parameter - 1.75).abs() < 1e-6);
        assert!(r_arc.has_leader);
        assert_eq!(r_arc.leader_point1, Some(Vector3::new(1.0, 2.0, 0.0)));
        assert_eq!(r_arc.leader_point2, Some(Vector3::new(3.0, 4.0, 0.0)));
    }
}

#[test]
fn round3_multileader_context_scoping_and_full_io() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut ml = MultiLeader::with_mtext(
            "Callout Note",
            Vector3::new(10.0, 20.0, 0.0),
            vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(5.0, 15.0, 0.0)],
        );
        ml.version = 2;
        ml.style_handle = Some("A100".to_string());
        ml.text_style_handle = Some("B200".to_string());
        ml.text_direction = Vector3::new(0.0, 1.0, 0.0);
        ml.text_rotation = 1.25;
        ml.text_width = 45.0;
        ml.arrowhead_size = 3.75;
        ml.leader_line_type = 2;
        ml.leader_line_color = AciColor::from_cad_index(3);
        ml.leader_line_weight = Lineweight::W35;
        ml.enable_landing = true;
        ml.enable_dogleg = false;
        ml.leaders[0].dogleg_vector = Vector3::new(-1.0, 0.0, 0.0);
        ml.leaders[0].dogleg_length = 4.5;
        ml.arrow_heads.push(MLeaderArrowHead {
            index: 0,
            block_handle: "C300".to_string(),
        });
        ml.block_attributes.push(MLeaderBlockAttribute {
            attribute_definition_handle: "D400".to_string(),
            index: 1,
            width: 12.0,
            text: "ATTR_VAL".to_string(),
        });
        doc.add_entity(ml);

        let mut ml_blk = MultiLeader::with_mtext("", Vector3::ZERO, Vec::new());
        ml_blk.content_type = MLeaderContentType::Block;
        ml_blk.block_handle = Some("E500".to_string());
        ml_blk.block_position = Vector3::new(1.0, 2.0, 3.0);
        ml_blk.block_scale = Vector3::new(2.0, 3.0, 4.0);
        ml_blk.block_rotation = 0.5;
        ml_blk.block_color = AciColor::from_cad_index(5);
        doc.add_entity(ml_blk);

        let bytes = doc.save_to_bytes(is_binary).expect("save multileaders");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload multileaders");
        let mls: Vec<&MultiLeader> = reloaded.entities.multi_leaders().collect();
        assert_eq!(mls.len(), 2);

        let r_txt = mls.iter().find(|m| m.content_type == MLeaderContentType::MText).unwrap();
        // Inner CONTEXT_DATA 340/42 must NOT overwrite outer style_handle/arrowhead_size
        assert_eq!(r_txt.style_handle.as_deref(), Some("A100"));
        assert_eq!(r_txt.text_style_handle.as_deref(), Some("B200"));
        assert!((r_txt.text_rotation - 1.25).abs() < 1e-9);
        assert!((r_txt.arrowhead_size - 3.75).abs() < 1e-9);
        assert!((r_txt.text_width - 45.0).abs() < 1e-9);
        assert!((r_txt.text_direction - Vector3::new(0.0, 1.0, 0.0)).modulus() < 1e-9);
        assert_eq!(r_txt.leader_line_type, 2);
        assert_eq!(r_txt.leader_line_color.index, 3);
        assert_eq!(r_txt.leader_line_weight, Lineweight::W35);
        assert!(r_txt.enable_landing);
        assert!(!r_txt.enable_dogleg);
        assert!((r_txt.leaders[0].dogleg_vector - Vector3::new(-1.0, 0.0, 0.0)).modulus() < 1e-9);
        assert_eq!(r_txt.arrow_heads.len(), 1);
        assert_eq!(r_txt.arrow_heads[0].block_handle, "C300");
        assert_eq!(r_txt.block_attributes.len(), 1);
        assert_eq!(r_txt.block_attributes[0].text, "ATTR_VAL");

        let r_blk = mls.iter().find(|m| m.content_type == MLeaderContentType::Block).unwrap();
        assert_eq!(r_blk.block_handle.as_deref(), Some("E500"));
        assert!((r_blk.block_position - Vector3::new(1.0, 2.0, 3.0)).modulus() < 1e-9);
        assert!((r_blk.block_scale - Vector3::new(2.0, 3.0, 4.0)).modulus() < 1e-9);
        assert!((r_blk.block_rotation - 0.5).abs() < 1e-9);
        assert_eq!(r_blk.block_color.index, 5);
    }
}

#[test]
fn round3_entity_object_transform_by_complete_dispatch() {
    use netdxf::Matrix3;

    let rot90 = Matrix3::rotation_z(std::f64::consts::FRAC_PI_2);
    let shift = Vector3::new(10.0, 20.0, 5.0);

    // Dimension
    let mut dim_ent: EntityObject = Dimension::linear(
        Vector2::new(1.0, 0.0),
        Vector2::new(5.0, 0.0),
        2.0,
        0.0,
    )
    .into();
    dim_ent.transform_by(rot90, shift);
    if let EntityObject::Dimension(d) = dim_ent {
        assert!((d.first_reference_point - Vector3::new(10.0, 21.0, 5.0)).modulus() < 1e-6);
        assert!((d.rotation - 90.0).abs() < 1e-6);
    } else {
        panic!("expected Dimension");
    }

    // MultiLeader
    let mut ml_ent: EntityObject = MultiLeader::with_mtext(
        "Note",
        Vector3::new(1.0, 0.0, 0.0),
        vec![Vector3::new(2.0, 0.0, 0.0)],
    )
    .into();
    ml_ent.transform_by(rot90, shift);
    if let EntityObject::MultiLeader(ml) = ml_ent {
        assert!((ml.text_location - Vector3::new(10.0, 21.0, 5.0)).modulus() < 1e-6);
    } else {
        panic!("expected MultiLeader");
    }

    // Light
    let mut light_ent: EntityObject =
        Light::new("Sun1", LightType::Point, Vector3::new(1.0, 0.0, 0.0)).into();
    light_ent.transform_by(rot90, shift);
    if let EntityObject::Light(l) = light_ent {
        assert!((l.position - Vector3::new(10.0, 21.0, 5.0)).modulus() < 1e-6);
    } else {
        panic!("expected Light");
    }

    // Opaque
    let mut opaque_ent: EntityObject = DxfOpaqueEntity::new(
        "CUSTOM_ENT",
        vec![
            DxfTag::new(10, "1.0"),
            DxfTag::new(20, "0.0"),
            DxfTag::new(30, "0.0"),
        ],
    )
    .into();
    opaque_ent.transform_by(rot90, shift);
    if let EntityObject::Opaque(o) = opaque_ent {
        let x: f64 = o.raw_tags.iter().find(|t| t.code == 10).unwrap().value.parse().unwrap();
        let y: f64 = o.raw_tags.iter().find(|t| t.code == 20).unwrap().value.parse().unwrap();
        assert!((x - 10.0).abs() < 1e-6 && (y - 21.0).abs() < 1e-6);
    } else {
        panic!("expected Opaque");
    }

    // Solid3D / Body / Region normal transform
    let rot_x = Matrix3::rotation_x(std::f64::consts::FRAC_PI_2);
    let mut s3d: EntityObject = Solid3D::new().into();
    let mut body: EntityObject = Body::new().into();
    let mut reg: EntityObject = Region::new().into();
    s3d.transform_by(rot_x, Vector3::ZERO);
    body.transform_by(rot_x, Vector3::ZERO);
    reg.transform_by(rot_x, Vector3::ZERO);
    assert!((s3d.common().normal - Vector3::new(0.0, -1.0, 0.0)).modulus() < 1e-6);
    assert!((body.common().normal - Vector3::new(0.0, -1.0, 0.0)).modulus() < 1e-6);
    assert!((reg.common().normal - Vector3::new(0.0, -1.0, 0.0)).modulus() < 1e-6);
}

#[test]
fn round3_r12_codec_fixes() {
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad12);

    // 1. ShapeStyle in R12 STYLE table
    let ss = ShapeStyle::new("MyShapes", "ltypeshp.shx").expect("shape style");
    doc.shape_styles.insert(ss);

    // 2. Anonymous *D1 block must be preserved (only *Model_Space / *Paper_Space* skipped)
    let mut anon = Block::new_unchecked("*D1", false);
    anon.add_entity(Line::new(Vector3::ZERO, Vector3::new(3.0, 4.0, 0.0)));
    doc.blocks.insert(anon);

    // 3. *Paper_Space entity without is_paper_space=true must still be emitted with 67 = 1
    if let Some(ps) = doc.blocks.get_mut(Block::PAPER_SPACE_NAME) {
        let line = Line::new(Vector3::new(1.0, 2.0, 0.0), Vector3::new(5.0, 6.0, 0.0));
        assert!(!line.common.is_paper_space);
        ps.add_entity(line);
    }

    // 4. Dimension with 15/16/40/52/53/64
    let mut ord = Dimension::linear(Vector2::new(1.0, 2.0), Vector2::new(1.0, 7.0), 0.0, 0.0);
    ord.dimension_type = DimensionType::Ordinate;
    ord.ordinate_axis = OrdinateDimensionAxis::X;
    ord.oblique_angle = 15.0;
    ord.text_rotation = 25.0;
    doc.add_entity(ord);

    let mut ang = Dimension::linear(Vector2::ZERO, Vector2::new(10.0, 0.0), 0.0, 0.0);
    ang.dimension_type = DimensionType::Angular;
    ang.arc_definition_point = Vector3::new(4.0, 5.0, 0.0);
    ang.second_arc_definition_point = Vector3::new(6.0, 7.0, 0.0);
    doc.add_entity(ang);

    let bytes = doc.save_to_bytes(false).expect("save r12");
    let reloaded = DxfR12Codec::read_from_bytes(&bytes).expect("read r12");

    assert!(reloaded.blocks.get("*D1").is_some(), "*D1 anonymous block must survive R12");
    assert_eq!(
        reloaded.blocks.get(Block::PAPER_SPACE_NAME).unwrap().entities.len(),
        1
    );
    assert!(reloaded
        .shape_styles
        .iter()
        .any(|s| s.file.eq_ignore_ascii_case("ltypeshp.shx")));

    let dims: Vec<&Dimension> = reloaded.entities.dimensions().collect();
    let r_ord = dims.iter().find(|d| d.dimension_type == DimensionType::Ordinate).unwrap();
    assert_eq!(r_ord.ordinate_axis, OrdinateDimensionAxis::X);
    assert!((r_ord.oblique_angle - 15.0).abs() < 1e-6);
    assert!((r_ord.text_rotation - 25.0).abs() < 1e-6);

    let r_ang = dims.iter().find(|d| d.dimension_type == DimensionType::Angular).unwrap();
    assert!((r_ang.arc_definition_point - Vector3::new(4.0, 5.0, 0.0)).modulus() < 1e-6);
    assert!((r_ang.second_arc_definition_point - Vector3::new(6.0, 7.0, 0.0)).modulus() < 1e-6);

    // 5. SPLINE_FIT polyline skips control-frame vertices (vflags & 16) + ATTDEF/ATTRIB omitted 11/21/31 fallback
    let r12_raw = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\nB_ATT\n70\n2\n10\n0\n20\n0\n30\n0\n",
        "0\nATTDEF\n8\n0\n10\n7.0\n20\n8.0\n30\n0.0\n40\n2.5\n1\nD\n3\nP\n2\nT1\n70\n0\n72\n1\n",
        "0\nENDBLK\n8\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nPOLYLINE\n8\n0\n66\n1\n70\n4\n",
        "0\nVERTEX\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n70\n16\n",
        "0\nVERTEX\n8\n0\n10\n1.0\n20\n2.0\n30\n0.0\n70\n8\n",
        "0\nVERTEX\n8\n0\n10\n3.0\n20\n4.0\n30\n0.0\n70\n8\n",
        "0\nSEQEND\n8\n0\n",
        "0\nINSERT\n8\n0\n66\n1\n2\nB_ATT\n10\n0\n20\n0\n30\n0\n",
        "0\nATTRIB\n8\n0\n10\n9.0\n20\n11.0\n30\n0.0\n40\n2.5\n1\nV\n2\nT1\n70\n0\n72\n1\n",
        "0\nSEQEND\n8\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let loaded = DxfR12Codec::read_from_bytes(r12_raw.as_bytes()).expect("read r12 raw");
    let pl = loaded.entities.polylines2d().next().expect("polyline2d");
    assert_eq!(pl.vertexes.len(), 2, "control-frame vertex (vflags=16) must be skipped");
    assert!((pl.vertexes[0].position.x - 1.0).abs() < 1e-9);

    let attdef = loaded.blocks.get("B_ATT").unwrap().attribute_definitions.get("T1").unwrap();
    assert!((attdef.position.x - 7.0).abs() < 1e-9 && (attdef.position.y - 8.0).abs() < 1e-9);
    let ins = loaded.entities.inserts().next().expect("insert");
    assert!((ins.attributes[0].position.x - 9.0).abs() < 1e-9 && (ins.attributes[0].position.y - 11.0).abs() < 1e-9);
}

#[test]
fn round3_acdsdata_header_and_version_gating() {
    use netdxf::header::{HeaderVariable, HeaderVariableValue};
    use netdxf::io::CodeValue;

    // 1. ACDSDATA round-trip on R2013+ (ASCII & Binary) and omitted on R2010
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2013);
        doc.acds_data_tags.push(IoDxfTag::new(0, CodeValue::String("ACDSRECORD".to_string())));
        doc.acds_data_tags.push(IoDxfTag::new(90, CodeValue::Int32(1)));
        doc.acds_data_tags.push(IoDxfTag::new(2, CodeValue::String("AcDbDs::ID".to_string())));
        let bytes = doc.save_to_bytes(is_binary).expect("save acdsdata");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload acdsdata");
        assert_eq!(reloaded.acds_data_tags.len(), 3);
        assert_eq!(reloaded.acds_data_tags[0].value.as_str(), "ACDSRECORD");
    }

    let mut doc2010 = DxfDocument::with_version(DxfVersion::AutoCad2010);
    doc2010.acds_data_tags.push(IoDxfTag::new(0, CodeValue::String("ACDSRECORD".to_string())));
    let ascii2010 = String::from_utf8(doc2010.save_to_bytes(false).unwrap()).unwrap();
    assert!(!ascii2010.contains("ACDSDATA"));

    // 2. Header: $LASTSAVEDBY gated on R2004+, $DIM* emitted, case-insensitive custom_variables, Int64
    let mut doc2000 = DxfDocument::with_version(DxfVersion::AutoCad2000);
    doc2000.drawing_variables.last_saved_by = "Tester".to_string();
    doc2000.drawing_variables.add_custom_variable(HeaderVariable::new(
        "$acadver", // known var -> must be rejected
        1,
        HeaderVariableValue::String("BAD".to_string()),
    ));
    assert!(!doc2000.drawing_variables.contains_custom_variable("$ACADVER"));
    doc2000.drawing_variables.add_custom_variable(HeaderVariable::new(
        "$mybig",
        160,
        HeaderVariableValue::Int64(9_876_543_210),
    ));
    assert!(doc2000.drawing_variables.contains_custom_variable("$MYBIG"));
    assert_eq!(
        doc2000.drawing_variables.try_get_custom_variable("$MYBIG").unwrap().value,
        HeaderVariableValue::Int64(9_876_543_210)
    );
    if let Some(ds) = doc2000.dimension_styles.get_mut(DimensionStyle::DEFAULT_NAME) {
        ds.arrow_size = 3.25;
        ds.dim_scale_overall = 2.0;
    }
    let mut line = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    line.common.transparency = Transparency::new(50).expect("transparency");
    doc2000.add_entity(line);

    let ascii2000 = String::from_utf8(doc2000.save_to_bytes(false).unwrap()).unwrap();
    assert!(!ascii2000.contains("$LASTSAVEDBY"));
    assert!(ascii2000.contains("$DIMASZ"));
    assert!(ascii2000.contains("$DIMSCALE"));
    assert!(ascii2000.contains("$DIMFRAC"));
    // Version gating: R2000 preserves entity 440 transparency (netDxf parity) while omitting R2007+ shadow mode 284
    let ent_sec = &ascii2000[ascii2000.find("ENTITIES").unwrap()..ascii2000.find("OBJECTS").unwrap()];
    assert!(ent_sec.contains("\n440\n") || ent_sec.contains("\r\n440\r\n"));
    assert!(!ent_sec.contains("\n284\n") && !ent_sec.contains("\r\n284\r\n"));

    let reloaded2000 = DxfDocument::load_from_bytes(ascii2000.as_bytes()).unwrap();
    assert_eq!(
        reloaded2000.drawing_variables.try_get_custom_variable("$MYBIG").unwrap().value,
        HeaderVariableValue::Int64(9_876_543_210)
    );
}

#[test]
fn round3_entity_table_object_parity_and_encoding() {
    use netdxf::io::dxf_encoding::{decode_with_code_page, encode_with_code_page};
    use netdxf::objects::{
        DxfGeoData, DxfGeoMeshFace, DxfGeoMeshPoint, DxfIdBuffer,
        DxfMLeaderStyle, DxfSortentsTable, DxfStoredSunStudy, DxfSun, DxfTableStyle,
        DxfTableStyleRow, DxfXRecord, LayerState, LayerStateProperties,
    };
    use netdxf::tables::{TableObject, ViewUcs};

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // Layer + LayerState (ACAD_LAYERSTATES DXF round-trip)
        let mut lyr = Layer::new("Walls").unwrap();
        lyr.color = AciColor::from_cad_index(1);
        lyr.transparency = Transparency::new(40).expect("transparency");
        doc.layers.insert(lyr);
        let mut ls = LayerState::new("PrintState").unwrap();
        ls.description = "For plotting".to_string();
        ls.current_layer = "Walls".to_string();
        ls.properties.insert(
            "Walls".to_string(),
            LayerStateProperties::from(doc.layers.get("Walls").unwrap()),
        );
        doc.layer_states.insert(ls);

        // DimensionStyle 145/50/90/270/287
        let mut ds = DimensionStyle::new("DS_R3").unwrap();
        ds.dim_tvp = 0.6;
        ds.jog_angle = 60.0;
        ds.arc_length_symbol = 1;
        ds.dim_unit_legacy = Some(2);
        ds.dim_fit_legacy = Some(3);
        doc.dimension_styles.insert(ds);

        // View 10/20/71/ViewUcs
        let mut view = View::new("V_R3").unwrap();
        view.view_center_dcs = Vector2::new(12.5, -4.5);
        view.view_mode_flags = 3;
        view.view_ucs = Some(ViewUcs {
            origin: Vector3::new(1.0, 2.0, 3.0),
            x_axis: Vector3::UNIT_X,
            y_axis: Vector3::UNIT_Y,
            orthographic_type: 1,
            elevation: 4.5,
            named_ucs: None,
            base_ucs: None,
        });
        doc.views.insert(view);

        // Layout + PlotSettings extra codes
        if !doc.layouts.contains("Layout1") {
            let lay = netdxf::objects::Layout::new("Layout1").unwrap();
            doc.layouts.insert(lay);
        }
        if let Some(lay) = doc.layouts.get_mut("Layout1") {
            lay.layout_flags = 3;
            lay.ucs_orthographic_type = 2;
            lay.ucs_handle = Some("701".to_string());
            lay.base_ucs_handle = Some("702".to_string());
            lay.shade_plot_handle = Some("703".to_string());
            lay.plot_settings.plot_view_name = "V_R3".to_string();
            lay.plot_settings.plot_window_min = Vector2::new(1.0, 2.0);
            lay.plot_settings.plot_window_max = Vector2::new(100.0, 200.0);
            lay.plot_settings.scale_factor = 0.5;
        }

        // MLeaderStyle / TableStyle / GeoData / Sun / SunStudy remaining fields
        let mut mls = DxfMLeaderStyle::new("MLS_R3").unwrap();
        mls.leader_line_color = AciColor::from_cad_index(2);
        mls.leader_line_weight = 25;
        mls.arrow_head_handle = Some("801".to_string());
        mls.text_left_attachment = 3;
        mls.text_right_attachment = 4;
        mls.text_angle_type = 2;
        mls.text_alignment = 1;
        mls.text_top_attachment = 10;
        mls.text_color = AciColor::from_cad_index(4);
        mls.block_content_handle = Some("802".to_string());
        mls.block_color = AciColor::from_cad_index(6);
        mls.block_scale_x = 1.5;
        mls.block_scale_y = 2.0;
        mls.block_scale_z = 2.5;
        mls.block_connection_type = 1;
        doc.mleader_styles.insert(mls);

        let mut ts = DxfTableStyle::new("TS_R3").unwrap();
        ts.description = "Custom Table Style".to_string();
        ts.cell_style_map = Some("810".to_string());
        ts.rows.push(DxfTableStyleRow {
            text_style: "Standard".to_string(),
            text_height: 3.5,
            alignment: 5,
            text_color: Some(AciColor::from_cad_index(1)),
            fill_color: Some(AciColor::from_cad_index(2)),
            fill_enabled: true,
            ..Default::default()
        });
        doc.table_styles.insert(ts);

        let geo = DxfGeoData {
            sea_level_correction: true,
            coordinate_projection_radius: 6_378_137.0,
            mesh_points: vec![DxfGeoMeshPoint {
                source_x: 1.0,
                source_y: 2.0,
                target_x: 10.0,
                target_y: 20.0,
            }],
            mesh_faces: vec![DxfGeoMeshFace {
                index1: 0,
                index2: 1,
                index3: 2,
            }],
            ..Default::default()
        };
        doc.geo_data = Some(geo);

        let mut sun = DxfSun::default();
        sun.object.owner_handle = Some("820".to_string());
        sun.color = AciColor::from_rgb(255, 220, 128);
        doc.sun = Some(sun);

        let mut ss = DxfStoredSunStudy {
            name: "Solstice".to_string(),
            raw_hour_flags: vec![6, 12, 18],
            page_setup: Some("830".to_string()),
            text_style_handle: Some("831".to_string()),
            view_handle: Some("832".to_string()),
            visual_style_handle: Some("833".to_string()),
            ..Default::default()
        };
        ss.object.owner_handle = Some("821".to_string());
        doc.sun_studies.push(ss);

        // XRecord / SortentsTable / IdBuffer extension_dictionary preservation
        doc.object_database
            .register(DxfDatabaseObjectPayload::XRecord(DxfXRecord::new()), Some("C"), Some("901"))
            .expect("register xrecord");
        doc.object_database.get_mut("901").unwrap().extension_dictionary = Some("991".to_string());
        doc.object_database
            .register(
                DxfDatabaseObjectPayload::SortentsTable(DxfSortentsTable::new()),
                Some("C"),
                Some("902"),
            )
            .expect("register sortents");
        doc.object_database.get_mut("902").unwrap().extension_dictionary = Some("992".to_string());
        doc.object_database
            .register(DxfDatabaseObjectPayload::IdBuffer(DxfIdBuffer::new()), Some("C"), Some("903"))
            .expect("register idbuffer");
        doc.object_database.get_mut("903").unwrap().extension_dictionary = Some("993".to_string());

        // Leader full fields + DSTYLE
        let mut ldr = Leader::new(vec![Vector2::ZERO, Vector2::new(5.0, 5.0)]);
        ldr.annotation_type = 0;
        ldr.hookline_direction = 0;
        ldr.annotation_height = 4.0;
        ldr.annotation_width = 20.0;
        ldr.line_color = AciColor::from_cad_index(4);
        ldr.horizontal_direction = Vector3::new(0.0, 1.0, 0.0);
        ldr.block_offset = Vector3::new(1.0, 2.0, 3.0);
        ldr.annotation_offset = Vector3::new(4.0, 5.0, 6.0);
        ldr.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::ArrowSize,
                DimensionStyleOverrideValue::Float64(4.25),
            )
            .unwrap(),
        );
        doc.add_entity(ldr);

        // Text / Attribute / AttributeDefinition Aligned second_alignment_point + BLOCK/ENDBLK XData/layer
        let mut aligned_text = Text::new("Aligned", Vector3::new(1.0, 2.0, 0.0), 2.5);
        aligned_text.alignment = TextAlignment::Aligned;
        aligned_text.second_alignment_point = Some(Vector2::new(15.0, 2.0));
        doc.add_entity(aligned_text);

        let mut blk = Block::new("B_R3").unwrap();
        blk.end.layer = "Walls".to_string();
        let mut bxd = XData::new("MYAPP");
        bxd.x_data_record.push(XDataRecord::new(
            XDataCode::String,
            XDataValue::String("blk_meta".to_string()),
        ));
        blk.table.object.add_xdata(bxd);
        let mut ad = AttributeDefinition::new("ATAG");
        ad.position = Vector3::new(2.0, 3.0, 0.0);
        ad.alignment = TextAlignment::Fit;
        ad.second_alignment_point = Some(Vector2::new(12.0, 3.0));
        blk.add_attribute_definition(ad);
        doc.blocks.insert(blk);

        let mut ins = Insert::new("B_R3");
        let mut att = Attribute::new("ATAG", "AVAL");
        att.position = Vector3::new(3.0, 4.0, 0.0);
        att.alignment = TextAlignment::Aligned;
        att.second_alignment_point = Some(Vector2::new(13.0, 4.0));
        ins.attributes.push(att);
        doc.add_entity(ins);

        // Hatch CW arc mirroring + gradient forces 70 = 1
        let cw_arc = HatchBoundaryPathEdge::Arc {
            center: Vector2::ZERO,
            radius: 5.0,
            start_angle: 30.0,
            end_angle: 120.0,
            is_counter_clockwise: false,
        };
        let mut hatch = Hatch::new(HatchPattern::line(), vec![HatchBoundaryPath::new(vec![cw_arc])]);
        hatch.gradient = Some(HatchGradientPattern::single_color_gradient(
            AciColor::from_cad_index(1),
            0.5,
            HatchGradientPatternType::Linear,
        ));
        doc.add_entity(hatch);

        // Polyline3D end_sequence_handle + 67=1 in paper space
        let mut pl3 = Polyline3D::new(vec![Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0)], false);
        pl3.end_sequence_handle = Some("1A2B".to_string());
        if let Some(ps) = doc.blocks.get_mut(Block::PAPER_SPACE_NAME) {
            ps.add_entity(pl3);
        }

        // Viewport frozen_layers handle resolution
        doc.assign_all_handles();
        let walls_h = doc.layers.get("Walls").unwrap().handle().unwrap().to_string();
        let mut vp = Viewport::new();
        vp.frozen_layers.push(walls_h);
        doc.add_entity(vp);

        let bytes = doc.save_to_bytes(is_binary).expect("save round3 parity");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round3 parity");

        // Verify ACAD_LAYERSTATES
        let r_ls = reloaded.layer_states.get("PrintState").expect("PrintState");
        assert_eq!(r_ls.description, "For plotting");
        assert_eq!(r_ls.current_layer, "Walls");
        assert_eq!(r_ls.properties.get("Walls").unwrap().color.index, 1);

        // Verify DimensionStyle
        let r_ds = reloaded.dimension_styles.get("DS_R3").expect("DS_R3");
        assert!((r_ds.dim_tvp - 0.6).abs() < 1e-6);
        assert!((r_ds.jog_angle - 60.0).abs() < 1e-6);
        assert_eq!(r_ds.arc_length_symbol, 1);
        assert_eq!(r_ds.dim_unit_legacy, Some(2));
        assert_eq!(r_ds.dim_fit_legacy, Some(3));

        // Verify View
        let r_view = reloaded.views.get("V_R3").expect("V_R3");
        assert!((r_view.view_center_dcs - Vector2::new(12.5, -4.5)).modulus() < 1e-6);
        assert_eq!(r_view.view_mode_flags, 3);
        assert_eq!(r_view.view_ucs.as_ref().unwrap().orthographic_type, 1);
        assert!((r_view.view_ucs.as_ref().unwrap().elevation - 4.5).abs() < 1e-6);

        // Verify Layout & PlotSettings
        let r_lay = reloaded.layouts.get("Layout1").expect("Layout1");
        assert_eq!(r_lay.layout_flags, 3);
        assert_eq!(r_lay.ucs_orthographic_type, 2);
        assert_eq!(r_lay.ucs_handle.as_deref(), Some("701"));
        assert_eq!(r_lay.base_ucs_handle.as_deref(), Some("702"));
        assert_eq!(r_lay.shade_plot_handle.as_deref(), Some("703"));
        assert_eq!(r_lay.plot_settings.plot_view_name, "V_R3");
        assert!((r_lay.plot_settings.plot_window_max - Vector2::new(100.0, 200.0)).modulus() < 1e-6);
        assert!((r_lay.plot_settings.scale_factor - 0.5).abs() < 1e-6);

        // Verify MLeaderStyle / TableStyle / GeoData / Sun / SunStudy
        let r_mls = reloaded.mleader_styles.get("MLS_R3").expect("MLS_R3");
        assert_eq!(r_mls.leader_line_color.index, 2);
        assert_eq!(r_mls.leader_line_weight, 25);
        assert_eq!(r_mls.arrow_head_handle.as_deref(), Some("801"));
        assert_eq!(r_mls.text_left_attachment, 3);
        assert_eq!(r_mls.text_right_attachment, 4);
        assert_eq!(r_mls.block_content_handle.as_deref(), Some("802"));
        assert!((r_mls.block_scale_z - 2.5).abs() < 1e-6);

        let r_ts = reloaded.table_styles.get("TS_R3").expect("TS_R3");
        assert_eq!(r_ts.description, "Custom Table Style");
        assert_eq!(r_ts.cell_style_map.as_deref(), Some("810"));
        assert_eq!(r_ts.rows.len(), 1);
        assert!((r_ts.rows[0].text_height - 3.5).abs() < 1e-6);

        let r_geo = reloaded.geo_data.as_ref().expect("geo_data");
        assert!(r_geo.sea_level_correction);
        assert!((r_geo.coordinate_projection_radius - 6_378_137.0).abs() < 1e-3);
        assert_eq!(r_geo.mesh_points.len(), 1);
        assert_eq!(r_geo.mesh_faces.len(), 1);

        let r_sun = reloaded.sun.as_ref().expect("sun");
        assert_eq!(r_sun.object.owner_handle.as_deref(), Some("820"));
        assert!(r_sun.color.use_true_color && r_sun.color.r == 255 && r_sun.color.g == 220);

        let r_ss = &reloaded.sun_studies[0];
        assert_eq!(r_ss.object.owner_handle.as_deref(), Some("821"));
        assert_eq!(r_ss.raw_hour_flags, vec![6, 12, 18]);
        assert_eq!(r_ss.page_setup.as_deref(), Some("830"));
        assert_eq!(r_ss.text_style_handle.as_deref(), Some("831"));
        assert_eq!(r_ss.view_handle.as_deref(), Some("832"));
        assert_eq!(r_ss.visual_style_handle.as_deref(), Some("833"));

        // Verify XRecord / SortentsTable / IdBuffer extension_dictionary preserved
        assert_eq!(reloaded.object_database.get("901").unwrap().extension_dictionary.as_deref(), Some("991"));
        assert_eq!(reloaded.object_database.get("902").unwrap().extension_dictionary.as_deref(), Some("992"));
        assert_eq!(reloaded.object_database.get("903").unwrap().extension_dictionary.as_deref(), Some("993"));

        // Verify Leader
        let r_ldr = reloaded.entities.leaders().next().expect("leader");
        assert_eq!(r_ldr.annotation_type, 0);
        assert_eq!(r_ldr.hookline_direction, 0);
        assert!((r_ldr.annotation_height - 4.0).abs() < 1e-6);
        assert!((r_ldr.annotation_width - 20.0).abs() < 1e-6);
        assert_eq!(r_ldr.line_color.index, 4);
        assert!((r_ldr.horizontal_direction - Vector3::new(0.0, 1.0, 0.0)).modulus() < 1e-6);
        assert!((r_ldr.block_offset - Vector3::new(1.0, 2.0, 3.0)).modulus() < 1e-6);
        assert!((r_ldr.annotation_offset - Vector3::new(4.0, 5.0, 6.0)).modulus() < 1e-6);
        assert!(r_ldr.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::ArrowSize
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 4.25).abs() < 1e-9)
        }));

        // Verify Aligned Text / Attribute / AttributeDefinition second_alignment_point & BLOCK/ENDBLK metadata
        let r_txt = reloaded.entities.texts().next().expect("text");
        assert_eq!(r_txt.alignment, TextAlignment::Aligned);
        assert_eq!(r_txt.second_alignment_point, Some(Vector2::new(15.0, 2.0)));
        let r_blk = reloaded.blocks.get("B_R3").expect("B_R3");
        assert_eq!(r_blk.end.layer, "Walls");
        assert!(r_blk.table.object.x_data.contains_key("MYAPP"));
        assert_eq!(
            r_blk.attribute_definitions.get("ATAG").unwrap().second_alignment_point,
            Some(Vector2::new(12.0, 3.0))
        );
        let r_ins = reloaded.entities.inserts().next().expect("insert");
        assert_eq!(
            r_ins.attributes[0].second_alignment_point,
            Some(Vector2::new(13.0, 4.0))
        );

        // Verify Hatch CW arc mirroring + gradient solid fill
        let r_hatch = reloaded.entities.hatches().next().expect("hatch");
        assert_eq!(r_hatch.pattern.fill, HatchFillType::SolidFill);
        if let HatchBoundaryPathEdge::Arc { start_angle, end_angle, is_counter_clockwise, .. } =
            r_hatch.boundary_paths[0].edges[0]
        {
            assert!(!is_counter_clockwise);
            assert!((start_angle - 30.0).abs() < 1e-6);
            assert!((end_angle - 120.0).abs() < 1e-6);
        } else {
            panic!("expected Arc edge");
        }

        // Verify Polyline3D end_sequence_handle
        let ps_blk = reloaded.blocks.get(Block::PAPER_SPACE_NAME).unwrap();
        let r_pl3 = ps_blk.entities.iter().find_map(|e| match e {
            EntityObject::Polyline3D(p) => Some(p.as_ref()),
            _ => None,
        }).expect("ps Polyline3D");
        assert_eq!(r_pl3.end_sequence_handle.as_deref(), Some("1A2B"));

        // Verify Viewport frozen_layers 331 resolved to layer name "Walls"
        let r_vp = reloaded.entities.viewports().next().expect("viewport");
        assert!(r_vp.frozen_layers.iter().any(|f| f == "Walls"));
    }

    // MText: R2000 bg fill gating, 11/21/31 precedence over 50, pre-2007 byte budget <= 250
    let mut mt_doc = DxfDocument::with_version(DxfVersion::AutoCad2000);
    let mut mt = MText::new("Ω".repeat(60), Vector3::ZERO, 2.5);
    mt.background_fill = Some(MTextBackgroundFill {
        flags: MTextBackgroundFillFlags::USE_COLOR,
        scale_factor: 1.5,
        color: Some(AciColor::from_cad_index(2)),
        color_name: None,
        transparency: None,
    });
    mt_doc.add_entity(mt);
    let mt_ascii = String::from_utf8(mt_doc.save_to_bytes(false).unwrap()).unwrap();
    let mt_ent = &mt_ascii[mt_ascii.find("AcDbMText").unwrap()..mt_ascii.find("OBJECTS").unwrap()];
    assert!(!mt_ent.contains("\n 90\n") && !mt_ent.contains("\r\n 90\r\n"));
    let mt_reloaded = DxfDocument::load_from_bytes(mt_ascii.as_bytes()).unwrap();
    assert_eq!(mt_reloaded.entities.mtexts().next().unwrap().value, "Ω".repeat(60));

    // MText 11/21/31 precedence even if 50 appears after 11/21/31
    let mtext_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nMTEXT\n5\n50\n8\n0\n10\n0\n20\n0\n30\n0\n40\n2.5\n1\nDirTest\n",
        "11\n0.0\n21\n1.0\n31\n0.0\n50\n0.0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let mt_dir_doc = DxfDocument::load_from_bytes(mtext_dxf.as_bytes()).unwrap();
    assert!((mt_dir_doc.entities.mtexts().next().unwrap().rotation - 90.0).abs() < 1e-6);

    // dxf_encoding: \M+4XXXX Korean & DOS858 Euro 0xD5
    assert_eq!(decode_dxf_escapes("\\M+4B0A1"), "가");
    assert_eq!(decode_with_code_page(&[0xD5], "DOS858"), "€");
    assert_eq!(encode_with_code_page("€", "DOS858", false), vec![0xD5]);

    // Unordered sections: OBJECTS + ENTITIES before TABLES
    let unordered = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nLAYOUT\n5\nA1\n100\nAcDbPlotSettings\n100\nAcDbLayout\n1\nLayout1\n330\nB1\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nE1\n330\nB1\n8\n0\n10\n0\n20\n0\n30\n0\n11\n5\n21\n0\n31\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nBLOCK_RECORD\n70\n1\n",
        "0\nBLOCK_RECORD\n5\nB1\n2\n*Paper_Space\n",
        "0\nENDTAB\n0\nENDSEC\n0\nEOF\n",
    );
    let u_doc = DxfDocument::load_from_bytes(unordered.as_bytes()).unwrap();
    assert_eq!(
        u_doc.layouts.get("Layout1").unwrap().associated_block_name,
        "*Paper_Space"
    );
    assert_eq!(u_doc.entities.lines().count(), 0);
    assert_eq!(
        u_doc.blocks.get(Block::PAPER_SPACE_NAME).unwrap().entities.len(),
        1
    );
}

#[test]
fn round4_multi_app_xdata_and_appid_auto_registration_ascii_and_binary() {
    use netdxf::objects::DxfDatabaseRecord;

    let make_xd = |app: &str, msg: &str| {
        let mut xd = XData::new(app);
        xd.x_data_record.push(XDataRecord::new(
            XDataCode::String,
            XDataValue::String(msg.to_string()),
        ));
        xd
    };

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // Do NOT manually register APP_A / APP_B / APP_C — writer must auto-register them!
        let mut line = Line::new(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0));
        line.common.object.add_xdata(make_xd("APP_A", "line-a"));
        line.common.object.add_xdata(make_xd("APP_B", "line-b"));
        line.common.object.add_xdata(make_xd("APP_C", "line-c"));
        doc.add_entity(line);

        let mut layer = Layer::new("MULTI_XD_LAYER").unwrap();
        layer.table.object.add_xdata(make_xd("APP_A", "layer-a"));
        layer.table.object.add_xdata(make_xd("APP_B", "layer-b"));
        doc.layers.add(layer);

        let mut blk = Block::new("MULTI_XD_BLK").unwrap();
        let mut ad = AttributeDefinition::new("TAG1");
        ad.object.add_xdata(make_xd("APP_A", "attdef-a"));
        ad.object.add_xdata(make_xd("APP_B", "attdef-b"));
        blk.attribute_definitions.insert("TAG1".to_string(), ad);
        doc.blocks.add(blk);

        let mut ins = Insert::new("MULTI_XD_BLK");
        let mut att = Attribute::new("TAG1", "VAL1");
        att.object.add_xdata(make_xd("APP_A", "attrib-a"));
        att.object.add_xdata(make_xd("APP_B", "attrib-b"));
        ins.attributes.push(att);
        doc.add_entity(ins);

        let mut dvar = DxfDictionaryVariable {
            value: "hello".to_string(),
            ..Default::default()
        };
        dvar.object.add_xdata(make_xd("APP_A", "dvar-a"));
        dvar.object.add_xdata(make_xd("APP_C", "dvar-c"));
        let dv_h = doc
            .object_database
            .register(
                DxfDatabaseObjectPayload::DictionaryVariable(dvar),
                Some("C"),
                Some("700"),
            )
            .unwrap();
        doc.object_database.root_mut().add("TEST_DVAR", &dv_h);

        let bytes = doc.save_to_bytes(is_binary).expect("save multi-app xdata");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload multi-app xdata");

        assert!(reloaded.application_registries.contains("APP_A"));
        assert!(reloaded.application_registries.contains("APP_B"));
        assert!(reloaded.application_registries.contains("APP_C"));

        let r_line = reloaded.entities.lines().next().expect("line");
        assert_eq!(r_line.common.object.x_data.len(), 3);
        assert!(r_line.common.object.x_data.contains_key("APP_A"));
        assert!(r_line.common.object.x_data.contains_key("APP_B"));
        assert!(r_line.common.object.x_data.contains_key("APP_C"));

        let r_layer = reloaded.layers.get("MULTI_XD_LAYER").expect("layer");
        assert!(r_layer.table.object.x_data.contains_key("APP_A"));
        assert!(r_layer.table.object.x_data.contains_key("APP_B"));

        let r_blk = reloaded.blocks.get("MULTI_XD_BLK").expect("block");
        let r_ad = r_blk.attribute_definitions.get("TAG1").expect("attdef");
        assert!(r_ad.object.x_data.contains_key("APP_A"));
        assert!(r_ad.object.x_data.contains_key("APP_B"));

        let r_ins = reloaded.entities.inserts().next().expect("insert");
        let r_att = &r_ins.attributes[0];
        assert!(r_att.object.x_data.contains_key("APP_A"));
        assert!(r_att.object.x_data.contains_key("APP_B"));

        let r_dv: &DxfDatabaseRecord = reloaded.object_database.get(&dv_h).expect("dvar record");
        assert!(r_dv.payload.dxf_object().x_data.contains_key("APP_A"));
        assert!(r_dv.payload.dxf_object().x_data.contains_key("APP_C"));
    }
}

#[test]
fn round4_derived_subclass_isolation_ole_mesh_hatch_and_terminator() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut ole2 = Ole2Frame::new(
            Vector3::new(0.0, 10.0, 0.0),
            Vector3::new(20.0, 0.0, 0.0),
            vec![0xAA, 0xBB, 0xCC, 0xDD],
        );
        ole2.common.proxy_graphics = Some(vec![0x11, 0x22, 0x33]);
        doc.add_entity(ole2);

        let mut ole = OleFrame::new(vec![0xDE, 0xAD, 0xBE, 0xEF]);
        ole.common.proxy_graphics = Some(vec![0x44, 0x55]);
        doc.add_entity(ole);

        let mut mesh = Mesh::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(1.0, 1.0, 0.0),
            ],
            vec![vec![0, 1, 2]],
        );
        mesh.common.proxy_graphics = Some(vec![0x99, 0x88]);
        doc.add_entity(mesh);

        // Gradient hatch with PatternFill enum still set: solid_flag == 1 must NOT emit 78 pattern lines
        let mut grad_hatch = Hatch::new(
            HatchPattern::new("ANSI31", ""),
            vec![HatchBoundaryPath::new(vec![
                HatchBoundaryPathEdge::Polyline {
                    vertexes: vec![
                        (Vector2::new(0.0, 0.0), 0.0),
                        (Vector2::new(10.0, 0.0), 0.0),
                        (Vector2::new(10.0, 10.0), 0.0),
                        (Vector2::new(0.0, 10.0), 0.0),
                    ],
                    is_closed: true,
                },
            ])],
        );
        grad_hatch.common.color_name = "ENTITY_COLOR_BOOK".to_string();
        grad_hatch.gradient = Some(HatchGradientPattern {
            gradient_type: HatchGradientPatternType::Linear,
            color1: AciColor::from_rgb(255, 0, 0),
            color2: AciColor::from_rgb(0, 0, 255),
            color_name1: "GRAD_COLOR_1".to_string(),
            color_name2: "GRAD_COLOR_2".to_string(),
            single_color: false,
            tint: 0.0,
            angle: 45.0,
            centered: true,
            shift: 0.0,
            color_stops: vec![0.0, 1.0],
        });
        doc.add_entity(grad_hatch);

        let bytes = doc.save_to_bytes(is_binary).expect("save subclass isolation");
        if !is_binary {
            let ascii = String::from_utf8(bytes.clone()).unwrap();
            let entities_sec = &ascii[ascii.find("ENTITIES").unwrap()..ascii.find("OBJECTS").unwrap()];
            let ole2_sec = &entities_sec[entities_sec.find("AcDbOle2Frame").unwrap()..entities_sec.find("OLEFRAME").unwrap()];
            assert!(ole2_sec.contains("OLE\n") || ole2_sec.contains("OLE\r\n"));
            let hatch_sec = &entities_sec[entities_sec.find("AcDbHatch").unwrap()..];
            assert!(!hatch_sec.contains("\n 78\n") && !hatch_sec.contains("\r\n 78\r\n"));
        }

        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload subclass isolation");

        let r_ole2 = reloaded.entities.ole2_frames().next().expect("ole2");
        assert_eq!(r_ole2.binary_data, vec![0xAA, 0xBB, 0xCC, 0xDD]);
        assert_eq!(r_ole2.common.proxy_graphics, Some(vec![0x11, 0x22, 0x33]));

        let r_ole = reloaded.entities.ole_frames().next().expect("ole");
        assert_eq!(r_ole.binary_data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(r_ole.common.proxy_graphics, Some(vec![0x44, 0x55]));

        let r_mesh = reloaded.entities.meshes().next().expect("mesh");
        assert_eq!(r_mesh.vertexes.len(), 3);
        assert_eq!(r_mesh.common.proxy_graphics, Some(vec![0x99, 0x88]));

        let r_hatch = reloaded.entities.hatches().next().expect("hatch");
        assert_eq!(r_hatch.common.color_name, "ENTITY_COLOR_BOOK");
        let r_grad = r_hatch.gradient.as_ref().expect("gradient");
        assert_eq!(r_grad.color_name1, "GRAD_COLOR_1");
        assert_eq!(r_grad.color_name2, "GRAD_COLOR_2");
    }
}

#[test]
fn round4_mline_and_underlay_ocs_wcs_and_arc_dim_group70() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut ml = MLine::new(vec![Vector2::new(2.0, 3.0), Vector2::new(12.0, 3.0)]);
        ml.common.normal = Vector3::new(0.0, 1.0, 0.0);
        ml.elevation = 5.0;
        ml.vertexes[0].direction = Vector2::new(1.0, 0.0);
        ml.vertexes[0].miter = Vector2::new(0.0, 1.0);
        ml.vertexes[1].direction = Vector2::new(1.0, 0.0);
        ml.vertexes[1].miter = Vector2::new(0.0, 1.0);
        doc.add_entity(ml);

        let mut udef = UnderlayDefinition::new(UnderlayType::PDF, "SHEET1", "sheet1.pdf").unwrap();
        udef.item_name = "1".to_string();
        doc.underlay_pdf_definitions.add(udef);
        let mut underlay = Underlay::new(UnderlayType::PDF, "SHEET1");
        underlay.common.normal = Vector3::new(0.0, 1.0, 0.0);
        underlay.position = Vector3::new(10.0, 20.0, 30.0);
        doc.add_entity(underlay);

        let mut arcd = Dimension::linear(Vector2::ZERO, Vector2::new(5.0, 0.0), 0.0, 0.0);
        arcd.dimension_type = DimensionType::ArcLength;
        arcd.measurement = 12.5;
        doc.add_entity(arcd);

        let bytes = doc.save_to_bytes(is_binary).expect("save mline/underlay/arcdim");
        if !is_binary {
            let ascii = String::from_utf8(bytes.clone()).unwrap();
            let entities_sec = &ascii[ascii.find("ENTITIES").unwrap()..ascii.find("OBJECTS").unwrap()];
            let arc_sec = &entities_sec[entities_sec.find("ARC_DIMENSION").unwrap()..entities_sec.find("AcDbArcDimension").unwrap()];
            assert!(
                arc_sec.contains("37\n") || arc_sec.contains("37\r\n"),
                "ARC_DIMENSION group 70 must be 5 | 32 = 37"
            );
        }

        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload mline/underlay/arcdim");

        let r_ml = reloaded.entities.mlines().next().expect("mline");
        assert!((r_ml.common.normal - Vector3::new(0.0, 1.0, 0.0)).modulus() < 1e-6);
        assert!((r_ml.elevation - 5.0).abs() < 1e-6);
        assert!((r_ml.vertexes[0].position - Vector2::new(2.0, 3.0)).modulus() < 1e-6);
        assert!((r_ml.vertexes[1].position - Vector2::new(12.0, 3.0)).modulus() < 1e-6);
        assert!((r_ml.vertexes[0].direction - Vector2::new(1.0, 0.0)).modulus() < 1e-6);
        assert!((r_ml.vertexes[0].miter - Vector2::new(0.0, 1.0)).modulus() < 1e-6);

        let r_u = reloaded.entities.underlays().next().expect("underlay");
        assert!((r_u.common.normal - Vector3::new(0.0, 1.0, 0.0)).modulus() < 1e-6);
        assert!((r_u.position - Vector3::new(10.0, 20.0, 30.0)).modulus() < 1e-6);

        let r_arc = reloaded.entities.dimensions().next().expect("arcdim");
        assert_eq!(r_arc.dimension_type, DimensionType::ArcLength);
    }
}

#[test]
fn round4_unnamed_shape_style_and_complex_linetype_340() {
    let raw_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nSTYLE\n70\n2\n",
        "0\nSTYLE\n5\n20\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n",
        "2\nStandard\n70\n0\n40\n0.0\n41\n1.0\n50\n0.0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n",
        "0\nSTYLE\n5\n21\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n",
        "2\n\n70\n1\n40\n0.0\n41\n1.0\n50\n0.0\n71\n0\n42\n0.0\n3\nltypeshp.shx\n4\n\n",
        "0\nENDTAB\n",
        "0\nTABLE\n2\nLTYPE\n70\n1\n",
        "0\nLTYPE\n5\n30\n100\nAcDbSymbolTableRecord\n100\nAcDbLinetypeTableRecord\n",
        "2\nBATTING\n70\n0\n3\nBatting\n72\n65\n73\n2\n40\n1.0\n",
        "49\n0.5\n74\n0\n",
        "49\n-0.5\n74\n4\n75\n132\n340\n21\n46\n0.1\n50\n0.0\n44\n0.0\n45\n0.0\n",
        "0\nENDTAB\n0\nENDSEC\n0\nEOF\n",
    );

    let mut loaded = DxfDocument::load_from_bytes(raw_dxf.as_bytes()).expect("load unnamed shape style");
    let ss = loaded.shape_styles.iter().next().expect("unnamed shape style loaded");
    assert!(ss.is_unnamed);
    assert_eq!(ss.file, "ltypeshp.shx");

    let lt = loaded.linetypes.get("BATTING").expect("BATTING linetype");
    assert_eq!(lt.segments.len(), 2);
    match &lt.segments[1] {
        LinetypeSegment::Shape { style, shape_number, .. } => {
            assert_eq!(*shape_number, 132);
            assert!(style.eq_ignore_ascii_case(ss.name()));
        }
        other => panic!("expected Shape segment, got {other:?}"),
    }

    for is_binary in [false, true] {
        let bytes = loaded.save_to_bytes(is_binary).expect("save unnamed shape style");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload unnamed shape style");
        let r_ss = reloaded.shape_styles.iter().next().expect("reloaded shape style");
        assert!(r_ss.is_unnamed);
        assert_eq!(r_ss.file, "ltypeshp.shx");
    }
}

#[test]
fn round4_eight_database_object_payloads_ascii_and_binary() {
    use netdxf::objects::{
        DimAssocOsnapPointRef, DxfDataTable, DxfDataTableCell, DxfDataTableColumn, DxfLayerIndex,
        DxfLightList, DxfLightListEntry, DxfSectionGeometrySettings, DxfSectionSettings,
        DxfSectionTypeSettings, DxfSpatialIndex, DxfStoredDimAssoc, DxfStoredSectionManager,
        DxfVbaProject,
    };

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut si = DxfSpatialIndex::new();
        si.timestamp = 2459000.25;
        let mut xd = XData::new("OBJ_XD");
        xd.x_data_record.push(XDataRecord::new(
            XDataCode::String,
            XDataValue::String("si-meta".to_string()),
        ));
        si.object.add_xdata(xd);
        let h_si = doc
            .object_database
            .register(DxfDatabaseObjectPayload::SpatialIndex(si), Some("C"), Some("801"))
            .unwrap();

        let li = DxfLayerIndex {
            timestamp: 2459001.5,
            entries: vec![("0".to_string(), 12), ("WALLS".to_string(), 7)],
            ..Default::default()
        };
        let h_li = doc
            .object_database
            .register(DxfDatabaseObjectPayload::LayerIndex(li), Some("C"), Some("802"))
            .unwrap();

        let mut ll = DxfLightList::new();
        ll.version = 2;
        ll.entries = vec![
            DxfLightListEntry { light_handle: "A10".to_string(), light_name: "Spot1".to_string() },
            DxfLightListEntry { light_handle: "A11".to_string(), light_name: "Point2".to_string() },
        ];
        let h_ll = doc
            .object_database
            .register(DxfDatabaseObjectPayload::LightList(ll), Some("C"), Some("803"))
            .unwrap();

        let mut ss = DxfSectionSettings {
            current_section_type: 2,
            ..Default::default()
        };
        ss.set_type_settings(vec![DxfSectionTypeSettings {
            section_type: 2,
            is_generation_option: true,
            source_objects: vec!["B10".to_string()],
            destination_block_handle: Some("B11".to_string()),
            destination_file_name: "sec.dwg".to_string(),
            geometry_settings: vec![DxfSectionGeometrySettings {
                section_type: 2,
                geometry_type: 1,
                geometry_value: 1,
                flags: 1,
                visible: true,
                color_code: 63,
                color_index: 3,
                layer: "SEC_LAYER".to_string(),
                layer_name: "SEC_LAYER".to_string(),
                linetype: "Continuous".to_string(),
                linetype_name: "Continuous".to_string(),
                linetype_scale: 1.5,
                lineweight: 25,
                plot_style_name: "Normal".to_string(),
                face_transparency: 20,
                edge_transparency: 10,
                hatch_pattern: "ANSI31".to_string(),
                hatch_pattern_name: "ANSI31".to_string(),
                hatch_pattern_type: 1,
                hatch_angle: 45.0,
                hatch_scale: 2.0,
                hatch_spacing: 0.5,
            }],
            generation_options: 3,
            repeat_geometry_markers: false,
        }]);
        let h_ss = doc
            .object_database
            .register(DxfDatabaseObjectPayload::SectionSettings(ss), Some("C"), Some("804"))
            .unwrap();

        let sm = DxfStoredSectionManager {
            requires_full_update: true,
            section_handles: vec!["C10".to_string(), "C11".to_string()],
            ..Default::default()
        };
        let h_sm = doc
            .object_database
            .register(DxfDatabaseObjectPayload::SectionManager(sm), Some("C"), Some("805"))
            .unwrap();

        let mut dt = DxfDataTable {
            name: "BOM".to_string(),
            ..Default::default()
        };
        dt.set_columns(vec![
            DxfDataTableColumn {
                name: "Item".to_string(),
                column_type: 3,
                cells: vec![DxfDataTableCell::String("Bolt".to_string())],
            },
            DxfDataTableColumn {
                name: "Qty".to_string(),
                column_type: 1,
                cells: vec![DxfDataTableCell::Int32(42)],
            },
            DxfDataTableColumn {
                name: "Pos".to_string(),
                column_type: 4,
                cells: vec![DxfDataTableCell::Point3D(Vector3::new(1.0, 2.0, 3.0))],
            },
        ]);
        let h_dt = doc
            .object_database
            .register(DxfDatabaseObjectPayload::DataTable(dt), Some("C"), Some("806"))
            .unwrap();

        let mut vp = DxfVbaProject::new();
        vp.data = (0u8..200).collect();
        let h_vp = doc
            .object_database
            .register(DxfDatabaseObjectPayload::VbaProject(vp), Some("C"), Some("807"))
            .unwrap();

        let da = DxfStoredDimAssoc {
            dimension_handle: Some("D10".to_string()),
            associativity_flags: 3,
            trans_space: true,
            rotated_dim_type: 1,
            point_refs: vec![DimAssocOsnapPointRef {
                osnap_type: 1,
                main_entity_handle: Some("D11".to_string()),
                subentity_type: 2,
                gs_marker: 5,
                osnap_point: Vector3::new(4.0, 5.0, 6.0),
                near_param: 0.5,
            }],
            ..Default::default()
        };
        let h_da = doc
            .object_database
            .register(DxfDatabaseObjectPayload::DimAssoc(da), Some("C"), Some("808"))
            .unwrap();

        let bytes = doc.save_to_bytes(is_binary).expect("save 8 db objects");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload 8 db objects");

        match &reloaded.object_database.get(&h_si).expect("si").payload {
            DxfDatabaseObjectPayload::SpatialIndex(r) => {
                assert!((r.timestamp - 2459000.25).abs() < 1e-6);
                assert!(r.object.x_data.contains_key("OBJ_XD"));
            }
            other => panic!("expected SpatialIndex, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_li).expect("li").payload {
            DxfDatabaseObjectPayload::LayerIndex(r) => {
                assert_eq!(r.entries, vec![("0".to_string(), 12), ("WALLS".to_string(), 7)]);
            }
            other => panic!("expected LayerIndex, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_ll).expect("ll").payload {
            DxfDatabaseObjectPayload::LightList(r) => {
                assert_eq!(r.version, 2);
                assert_eq!(r.entries.len(), 2);
                assert_eq!(r.entries[0].light_handle, "A10");
            }
            other => panic!("expected LightList, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_ss).expect("ss").payload {
            DxfDatabaseObjectPayload::SectionSettings(r) => {
                assert_eq!(r.current_section_type, 2);
                assert_eq!(r.type_settings.len(), 1);
                assert_eq!(r.type_settings[0].destination_file_name, "sec.dwg");
                assert_eq!(r.type_settings[0].geometry_settings.len(), 1);
                assert_eq!(r.type_settings[0].geometry_settings[0].layer, "SEC_LAYER");
            }
            other => panic!("expected SectionSettings, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_sm).expect("sm").payload {
            DxfDatabaseObjectPayload::SectionManager(r) => {
                assert!(r.requires_full_update);
                assert_eq!(r.section_handles, vec!["C10", "C11"]);
            }
            other => panic!("expected SectionManager, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_dt).expect("dt").payload {
            DxfDatabaseObjectPayload::DataTable(r) => {
                assert_eq!(r.name, "BOM");
                assert_eq!(r.columns.len(), 3);
                assert_eq!(r.columns[0].cells[0], DxfDataTableCell::String("Bolt".to_string()));
                assert_eq!(r.columns[1].cells[0], DxfDataTableCell::Int32(42));
            }
            other => panic!("expected DataTable, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_vp).expect("vp").payload {
            DxfDatabaseObjectPayload::VbaProject(r) => {
                assert_eq!(r.data, (0u8..200).collect::<Vec<u8>>());
            }
            other => panic!("expected VbaProject, got {other:?}"),
        }
        match &reloaded.object_database.get(&h_da).expect("da").payload {
            DxfDatabaseObjectPayload::DimAssoc(r) => {
                assert_eq!(r.dimension_handle.as_deref(), Some("D10"));
                assert_eq!(r.associativity_flags, 3);
                assert!(r.trans_space);
                assert_eq!(r.point_refs.len(), 1);
                assert_eq!(r.point_refs[0].main_entity_handle.as_deref(), Some("D11"));
            }
            other => panic!("expected DimAssoc, got {other:?}"),
        }
    }
}

#[test]
fn round4_dynamic_root_and_standard_dictionary_handles() {
    let raw_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nDICTIONARY\n5\nF00\n330\n0\n100\nAcDbDictionary\n281\n1\n",
        "3\nACAD_GROUP\n350\nF01\n",
        "3\nACAD_LAYOUT\n350\nF02\n",
        "3\nACAD_MLINESTYLE\n350\nF03\n",
        "0\nDICTIONARY\n5\nF01\n330\nF00\n100\nAcDbDictionary\n281\n1\n",
        "0\nDICTIONARY\n5\nF02\n330\nF00\n100\nAcDbDictionary\n281\n1\n",
        "0\nDICTIONARY\n5\nF03\n330\nF00\n100\nAcDbDictionary\n281\n1\n",
        "0\nENDSEC\n0\nEOF\n",
    );

    let mut loaded = DxfDocument::load_from_bytes(raw_dxf.as_bytes()).expect("load dynamic root");
    assert_eq!(loaded.object_database.root_handle(), "F00");
    assert_eq!(loaded.object_database.root_entry_handle("ACAD_GROUP"), Some("F01"));
    assert_eq!(loaded.object_database.root_entry_handle("ACAD_LAYOUT"), Some("F02"));
    assert_eq!(loaded.object_database.root_entry_handle("ACAD_MLINESTYLE"), Some("F03"));

    for is_binary in [false, true] {
        let bytes = loaded.save_to_bytes(is_binary).expect("save dynamic root");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload dynamic root");
        assert_eq!(reloaded.object_database.root_handle(), "F00");
        assert_eq!(reloaded.object_database.root_entry_handle("ACAD_GROUP"), Some("F01"));
        assert_eq!(reloaded.object_database.root_entry_handle("ACAD_LAYOUT"), Some("F02"));
        assert_eq!(reloaded.object_database.root_entry_handle("ACAD_MLINESTYLE"), Some("F03"));
    }
}

#[test]
fn round4_raw_document_code5_string_and_sortents_handle_lookup() {
    use netdxf::io::DxfRawDocument;

    let raw_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nDIMSTYLE\n70\n1\n",
        "0\nDIMSTYLE\n105\n27\n100\nAcDbSymbolTableRecord\n100\nAcDbDimStyleTableRecord\n",
        "2\nStandard\n5\n_DOT\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\n999\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n10\n0\n20\n0\n30\n0\n11\n1\n21\n0\n31\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nSORTENTSTABLE\n5\n500\n330\nC\n100\nAcDbSortentsTable\n330\n1F\n331\n999\n5\n999\n",
        "0\nXRECORD\n5\n501\n330\nC\n100\nAcDbXrecord\n280\n1\n5\nNOT_A_HEX_HANDLE\n",
        "0\nCUSTOM_OPAQUE_OBJ\n5\n502\n330\nC\n100\nAcDbCustom\n5\nNONHEX_PAYLOAD\n",
        "0\nENDSEC\n0\nEOF\n",
    );

    let raw = DxfRawDocument::load_from_bytes(raw_dxf.as_bytes()).expect("load raw with non-hex 5");
    let found = raw.find_record_by_handle("999").expect("find handle 999");
    assert_eq!(found.name, "LINE");
    let sortents = raw.find_record_by_handle("500").expect("find SORTENTSTABLE");
    assert_eq!(sortents.name, "SORTENTSTABLE");
}

#[test]
fn round4_stored_table_empty_cells_and_metadata_ascii_and_binary() {
    use netdxf::objects::DxfTableStyle;

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut ts = DxfTableStyle::new("MY_TSTYLE").unwrap();
        ts.table.object.extension_dictionary_handle = Some("650".to_string());
        doc.table_styles.add(ts);

        let cell_blk = Block::new("CELL_BLK").unwrap();
        doc.blocks.add(cell_blk);

        let mut tbl = StoredTable::new(2, 3);
        tbl.common.normal = Vector3::new(0.0, 1.0, 0.0);
        tbl.table_style = "MY_TSTYLE".to_string();
        tbl.backing_content = Some("651".to_string());
        // Leave (0,0), (0,1), (1,0) empty to verify empty cells do not shift coordinates
        let long_text = "A".repeat(310);
        tbl.set_cell_text(0, 2, long_text.clone());
        if let Some(c) = tbl.get_cell_mut(0, 2) {
            c.stored_flags = 4;
            c.field_handle = Some("652".to_string());
        }
        if let Some(c) = tbl.get_cell_mut(1, 1) {
            c.cell_type = 2;
            c.block_name = Some("CELL_BLK".to_string());
        }
        tbl.set_cell_text(1, 2, "BOTTOM_RIGHT");
        doc.add_entity(tbl);

        let bytes = doc.save_to_bytes(is_binary).expect("save table");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload table");

        let r_ts = reloaded.table_styles.get("MY_TSTYLE").expect("table style");
        assert_eq!(r_ts.table.object.extension_dictionary_handle.as_deref(), Some("650"));

        let r_tbl = reloaded.entities.tables().next().expect("table");
        assert!((r_tbl.common.normal - Vector3::new(0.0, 1.0, 0.0)).modulus() < 1e-6);
        assert_eq!(r_tbl.table_style, "MY_TSTYLE");
        assert_eq!(r_tbl.backing_content.as_deref(), Some("651"));
        assert_eq!(r_tbl.get_cell(0, 0).unwrap().text, "");
        assert_eq!(r_tbl.get_cell(0, 2).unwrap().text, long_text);
        assert_eq!(r_tbl.get_cell(0, 2).unwrap().stored_flags, 4);
        assert_eq!(r_tbl.get_cell(0, 2).unwrap().field_handle.as_deref(), Some("652"));
        assert_eq!(r_tbl.get_cell(1, 1).unwrap().cell_type, 2);
        assert_eq!(r_tbl.get_cell(1, 1).unwrap().block_name.as_deref(), Some("CELL_BLK"));
        assert_eq!(r_tbl.get_cell(1, 2).unwrap().text, "BOTTOM_RIGHT");
    }
}

#[test]
fn round4_binary_xdata_1004_chunking_and_xrecord_opaque_binary_safety() {
    use netdxf::io::CodeValue;
    use netdxf::objects::DxfXRecord;

    let big_bin: Vec<u8> = (0u16..300).map(|i| (i % 251) as u8).collect();

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut line = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        let mut xd = XData::new("BIN_APP");
        xd.x_data_record.push(XDataRecord::new(
            XDataCode::BinaryData,
            XDataValue::Binary(big_bin.clone()),
        ));
        line.common.object.add_xdata(xd);
        doc.add_entity(line);

        let mut xr = DxfXRecord::new();
        xr.cloning_flags = 2;
        xr.entries.push(DxfTag::new(280, "1"));
        xr.entries.push(DxfTag::new(310, "DEADBEEF"));
        let mut xr_xd = XData::new("XR_APP");
        xr_xd.x_data_record.push(XDataRecord::new(
            XDataCode::String,
            XDataValue::String("xr-meta".to_string()),
        ));
        xr.object.add_xdata(xr_xd);
        let xr_h = doc
            .object_database
            .register(DxfDatabaseObjectPayload::XRecord(xr), Some("C"), Some("850"))
            .unwrap();

        let opaque = DxfOpaqueObject::new(
            "TEST_BIN_OPAQUE",
            vec![
                IoDxfTag::new(5, CodeValue::String("851".to_string())),
                IoDxfTag::new(330, CodeValue::String("C".to_string())),
                IoDxfTag::new(310, CodeValue::String("CAFEBABE".to_string())),
            ],
        );
        doc.object_database
            .register(DxfDatabaseObjectPayload::Opaque(opaque), Some("C"), Some("851"))
            .unwrap();

        let bytes = doc.save_to_bytes(is_binary).expect("save binary 1004/xrecord/opaque");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload binary 1004/xrecord/opaque");

        let r_line = reloaded.entities.lines().next().expect("line");
        let r_xd = r_line.common.object.x_data.get("BIN_APP").expect("BIN_APP");
        let mut combined = Vec::new();
        for rec in &r_xd.x_data_record {
            if let XDataValue::Binary(chunk) = &rec.value {
                assert!(chunk.len() <= 127);
                combined.extend_from_slice(chunk);
            }
        }
        assert_eq!(combined, big_bin);

        match &reloaded.object_database.get(&xr_h).expect("xrecord").payload {
            DxfDatabaseObjectPayload::XRecord(r_xr) => {
                assert_eq!(r_xr.cloning_flags, 2);
                assert!(r_xr.entries.iter().any(|t| t.code == 280 && t.value == "1"));
                assert!(r_xr.object.x_data.contains_key("XR_APP"));
            }
            other => panic!("expected XRecord, got {other:?}"),
        }
    }
}

#[test]
fn round4_spatial_filter_is_inverted_ascii_and_binary() {
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let mut sf = DxfSpatialFilter::new();
        sf.boundary_points = vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 10.0)];
        sf.is_clipping_enabled = true;
        sf.is_inverted = true;
        let sf_h = doc
            .object_database
            .register(DxfDatabaseObjectPayload::SpatialFilter(sf), Some("C"), Some("860"))
            .unwrap();

        let bytes = doc.save_to_bytes(is_binary).expect("save inverted spatial filter");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload inverted spatial filter");
        match &reloaded.object_database.get(&sf_h).expect("sf").payload {
            DxfDatabaseObjectPayload::SpatialFilter(r_sf) => {
                assert!(r_sf.is_inverted);
                assert!(r_sf.is_clipping_enabled);
            }
            other => panic!("expected SpatialFilter, got {other:?}"),
        }
    }

    // Also verify reading external DXF that encodes inversion purely via ACAD_XREC_ROUNDTRIP XData
    let xclip_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nSPATIAL_FILTER\n5\n861\n330\nC\n100\nAcDbFilter\n100\nAcDbSpatialFilter\n",
        "70\n2\n10\n0.0\n20\n0.0\n10\n5.0\n20\n5.0\n",
        "210\n0.0\n220\n0.0\n230\n1.0\n11\n0.0\n21\n0.0\n31\n0.0\n71\n1\n72\n0\n73\n0\n",
        "1001\nACAD_XREC_ROUNDTRIP\n1070\n1410\n1070\n1\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let doc = DxfDocument::load_from_bytes(xclip_dxf.as_bytes()).expect("load xclip xdata");
    match &doc.object_database.get("861").expect("sf 861").payload {
        DxfDatabaseObjectPayload::SpatialFilter(r_sf) => assert!(r_sf.is_inverted),
        other => panic!("expected SpatialFilter, got {other:?}"),
    }
}

#[test]
fn round4_p1_r12_attribute_mtext_minsert_image_wiring_dstyle_and_guards() {
    // 1. R12 codec: DIMSTYLE/VIEW/VPORT tables, header vars, ATTDEF/ATTRIB 71 & 67, Polyline3D smooth/ltgen, Dimension OCS
    let mut r12 = DxfDocument::with_version(DxfVersion::AutoCad12);
    r12.drawing_variables.angbase = 15.0;
    r12.drawing_variables.mirr_text = true;
    r12.drawing_variables.p_line_gen = 1;
    r12.drawing_variables.ucs_org = Vector3::new(1.0, 2.0, 3.0);

    let mut ds = DimensionStyle::new("R12_DIM").unwrap();
    ds.text_height = 3.5;
    r12.dimension_styles.add(ds);

    let mut view = View::new("R12_VIEW").unwrap();
    view.view_center_dcs = Vector2::new(7.5, 8.5);
    view.height = 40.0;
    r12.views.add(view);

    let mut pl3 = Polyline3D::new(
        vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(5.0, 5.0, 5.0)],
        false,
    );
    pl3.linetype_generation = true;
    pl3.smooth_type = PolylineSmoothType::Cubic;
    r12.add_entity(pl3);

    let mut r12_dim = Dimension::linear(Vector2::ZERO, Vector2::new(10.0, 0.0), 2.0, 0.0);
    r12_dim.common.normal = Vector3::new(0.0, 1.0, 0.0);
    r12_dim.text_reference_point = Vector2::new(5.0, 2.0);
    r12_dim.elevation = 4.0;
    r12.add_entity(r12_dim);

    let mut r12_blk = Block::new("R12_BLK").unwrap();
    let mut r12_ad = AttributeDefinition::new("T1");
    r12_ad.is_backward = true;
    r12_ad.is_upside_down = true;
    r12_blk.attribute_definitions.insert("T1".to_string(), r12_ad);
    r12.blocks.add(r12_blk);

    let mut r12_ins = Insert::new("R12_BLK");
    let mut r12_att = Attribute::new("T1", "V1");
    r12_att.is_backward = true;
    r12_ins.attributes.push(r12_att);
    r12.add_entity(r12_ins);

    let r12_bytes = r12.save_to_bytes(false).expect("save R12");
    let r12_reloaded = DxfDocument::load_from_bytes(&r12_bytes).expect("reload R12");
    assert!((r12_reloaded.drawing_variables.angbase - 15.0).abs() < 1e-6);
    assert!(r12_reloaded.drawing_variables.mirr_text);
    assert_eq!(r12_reloaded.drawing_variables.p_line_gen, 1);
    assert!((r12_reloaded.drawing_variables.ucs_org - Vector3::new(1.0, 2.0, 3.0)).modulus() < 1e-6);
    assert!(r12_reloaded.dimension_styles.contains("R12_DIM"));
    let r_view = r12_reloaded.views.get("R12_VIEW").expect("R12_VIEW");
    assert!((r_view.view_center_dcs - Vector2::new(7.5, 8.5)).modulus() < 1e-6);
    let r_pl3 = r12_reloaded.entities.polylines3d().next().expect("pl3");
    assert!(r_pl3.linetype_generation);
    assert_eq!(r_pl3.smooth_type, PolylineSmoothType::Cubic);
    let r_dim = r12_reloaded.entities.dimensions().next().expect("r12 dim");
    assert!((r_dim.text_reference_point - Vector2::new(5.0, 2.0)).modulus() < 1e-6);
    assert!((r_dim.elevation - 4.0).abs() < 1e-6);
    let r_r12_ad = r12_reloaded
        .blocks
        .get("R12_BLK")
        .unwrap()
        .attribute_definitions
        .get("T1")
        .unwrap();
    assert!(r_r12_ad.is_backward && r_r12_ad.is_upside_down);
    let r_r12_att = &r12_reloaded.entities.inserts().next().unwrap().attributes[0];
    assert!(r_r12_att.is_backward);

    // 2. R2007+ AttributeMText, AcDbMInsertBlock, Image 3-way wiring, DSTYLE Basic/43/50/90, Layer no dup AcCmTransparency
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let mut blk = Block::new("ML_ATTR_BLK").unwrap();
        let mut ad = AttributeDefinition::new("NOTE");
        ad.value = "Line1".to_string();
        ad.mtext = Some(AttributeMText::from_stored_fields(
            "Line1\\PLine2",
            Vector3::new(1.0, 2.0, 0.0),
            2.5,
        ));
        blk.attribute_definitions.insert("NOTE".to_string(), ad);
        doc.blocks.add(blk);

        let mut mins = Insert::new("ML_ATTR_BLK");
        mins.column_count = 2;
        mins.row_count = 3;
        let mut att = Attribute::new("NOTE", "Line1");
        att.mtext = Some(AttributeMText::from_stored_fields(
            "AttrA\\PAttrB",
            Vector3::new(3.0, 4.0, 0.0),
            2.0,
        ));
        mins.attributes.push(att);
        doc.add_entity(mins);

        let idef = ImageDefinition::new("LOGO", "logo.png", 100, 50).unwrap();
        doc.image_definitions.add(idef);
        let img = Image::new("LOGO", Vector3::ZERO, 10.0, 5.0);
        doc.add_entity(img);

        let mut dim = Dimension::linear(Vector2::ZERO, Vector2::new(20.0, 0.0), 3.0, 0.0);
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TolerancesDisplayMethod,
                DimensionStyleOverrideValue::TolerancesDisplayMethod(
                    DimensionStyleTolerancesDisplayMethod::Basic,
                ),
            )
            .unwrap(),
        );
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::TextOffset,
                DimensionStyleOverrideValue::Float64(0.25),
            )
            .unwrap(),
        );
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::DimBaselineSpacing,
                DimensionStyleOverrideValue::Float64(0.5),
            )
            .unwrap(),
        );
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::JogAngle,
                DimensionStyleOverrideValue::Float64(45.0),
            )
            .unwrap(),
        );
        dim.style_overrides_list.push(
            DimensionStyleOverride::new(
                DimensionStyleOverrideType::ArcLengthSymbol,
                DimensionStyleOverrideValue::Int16(1),
            )
            .unwrap(),
        );
        doc.add_entity(dim);

        let mut tr_layer = Layer::new("TRANS_LAYER").unwrap();
        tr_layer.transparency = Transparency::new(50).unwrap();
        let mut tr_xd = XData::new("AcCmTransparency");
        tr_xd.x_data_record.push(XDataRecord::new(
            XDataCode::Int32,
            XDataValue::Int32(tr_layer.transparency.to_alpha_value()),
        ));
        tr_layer.table.object.add_xdata(tr_xd);
        doc.layers.add(tr_layer);

        let bytes = doc.save_to_bytes(is_binary).expect("save P1 suite");
        if !is_binary {
            let ascii = String::from_utf8(bytes.clone()).unwrap();
            assert!(ascii.contains("AcDbMInsertBlock"));
            assert!(ascii.contains("IMAGEDEF_REACTOR"));
            assert_eq!(ascii.matches("AcCmTransparency").count(), 2); // 1 in APPID + 1 in LAYER (no dup!)
        }

        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload P1 suite");
        let r_ad = reloaded
            .blocks
            .get("ML_ATTR_BLK")
            .unwrap()
            .attribute_definitions
            .get("NOTE")
            .unwrap();
        assert_eq!(r_ad.mtext.as_ref().expect("attdef mtext").value, "Line1\\PLine2");
        let r_att = &reloaded.entities.inserts().next().unwrap().attributes[0];
        assert_eq!(r_att.mtext.as_ref().expect("attrib mtext").value, "AttrA\\PAttrB");

        let r_img = reloaded.entities.images().next().expect("image");
        assert!(r_img.reactor_handle.as_deref().is_some_and(|h| !h.is_empty()));

        let r_dim = reloaded.entities.dimensions().next().expect("dim");
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TolerancesDisplayMethod
                && o.value
                    == DimensionStyleOverrideValue::TolerancesDisplayMethod(
                        DimensionStyleTolerancesDisplayMethod::Basic,
                    )
        }));
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::DimBaselineSpacing
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 0.5).abs() < 1e-6)
        }));
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::JogAngle
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 45.0).abs() < 1e-6)
        }));
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::ArcLengthSymbol
                && o.value == DimensionStyleOverrideValue::Int16(1)
        }));
    }

    // 3. Malformed empty header variable guard + ENTITIES before BLOCKS preserving paper-space entities
    let malformed_and_unordered = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$EMPTY_VAR\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n5\nE9\n67\n1\n8\n0\n10\n0\n20\n0\n30\n0\n11\n5\n21\n0\n31\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\nB9\n8\n0\n2\n*Paper_Space\n70\n0\n10\n0\n20\n0\n30\n0\n3\n*Paper_Space\n",
        "0\nENDBLK\n5\nBA\n8\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let m_doc = DxfDocument::load_from_bytes(malformed_and_unordered.as_bytes())
        .expect("load malformed header + unordered sections");
    assert_eq!(m_doc.drawing_variables.acad_ver, DxfVersion::AutoCad2007);
    assert_eq!(
        m_doc.blocks.get(Block::PAPER_SPACE_NAME).unwrap().entities.len(),
        1
    );
}

#[test]
fn round5_p0_layerstates_xdata_spline_view_vport_viewport_ascii_and_binary() {
    use netdxf::objects::{LayerState, LayerStateProperties};

    // 1. ACAD_LAYERSTATES DXF-spec schema + true color + transparency + restore_mask + paper_space
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let mut layer = Layer::new("Walls").expect("layer");
        layer.color = AciColor::from_rgb(20, 140, 220);
        layer.lineweight = Lineweight::W35;
        layer.transparency = Transparency::new(40).expect("transparency");
        layer.is_locked = true;
        layer.plot = false;
        doc.layers.add(layer);

        let mut ls = LayerState::new("PlotView").expect("layer state");
        ls.description = "Plotting layout state".to_string();
        ls.current_layer = "Walls".to_string();
        ls.paper_space = true;
        ls.restore_mask = 0x0FFF;
        let prop = LayerStateProperties::from(doc.layers.get("Walls").unwrap());
        ls.properties.insert("Walls".to_string(), prop);
        doc.layer_states.add(ls);

        // 4. VIEW, VPORT, VIEWPORT mappings + R2007+ lighting/handles
        let mut view = View::new("IsoR5").expect("view");
        view.is_camera_plottable = true;
        view.default_lighting_on = Some(false);
        view.default_lighting_type = Some(2);
        view.brightness = Some(12.5);
        view.contrast = Some(7.5);
        view.ambient_light_color = Some(AciColor::from_rgb(10, 20, 30));
        view.ambient_light_color_name = Some("CoolAmbient".to_string());
        view.background_handle = Some("B10".to_string());
        view.shade_plot_handle = Some("B11".to_string());
        view.visual_style_handle = Some("B12".to_string());
        view.sun_handle = Some("B13".to_string());
        doc.views.add(view);

        let mut ucs_named = UCS::new("NamedUcsR5").expect("named ucs");
        ucs_named.table.object.handle = Some("551".to_string());
        doc.ucss.add(ucs_named);
        let mut ucs_base = UCS::new("BaseUcsR5").expect("base ucs");
        ucs_base.table.object.handle = Some("552".to_string());
        doc.ucss.add(ucs_base);

        let mut vp_tbl = VPort::new("TileR5").expect("vport");
        vp_tbl.view_mode_flags = 5;
        vp_tbl.snap_style_value = 1;
        vp_tbl.grid_behavior = Some(3);
        vp_tbl.major_grid_lines = Some(10);
        vp_tbl.ucs_origin = Vector3::new(1.0, 2.0, 9.5);
        vp_tbl.ucs_elevation_value = 42.25;
        vp_tbl.named_ucs_handle = Some("551".to_string());
        vp_tbl.base_ucs = Some("552".to_string());
        vp_tbl.background_handle = Some("C10".to_string());
        vp_tbl.shade_plot_handle = Some("C11".to_string());
        vp_tbl.visual_style_handle = Some("C12".to_string());
        vp_tbl.sun_handle = Some("C13".to_string());
        vp_tbl.default_lighting_on = Some(true);
        vp_tbl.default_lighting_type = Some(1);
        vp_tbl.brightness = Some(4.0);
        vp_tbl.contrast = Some(8.0);
        vp_tbl.ambient_light_color = Some(AciColor::from_cad_index(5));
        vp_tbl.ambient_light_color_name = Some("VPortAmbient".to_string());
        doc.vports.add(vp_tbl);

        let mut vp_ent = Viewport::new();
        vp_ent.plot_style_sheet = "monochrome.ctb".to_string();
        vp_ent.render_mode = 4;
        vp_ent.ucs_per_viewport = Some(1);
        vp_ent.ucs_icon = Some(3);
        vp_ent.named_ucs_handle = Some("551".to_string());
        vp_ent.base_ucs_handle = Some("552".to_string());
        vp_ent.shade_plot_mode = Some(2);
        vp_ent.major_grid_lines = Some(8);
        vp_ent.background_handle = Some("D10".to_string());
        vp_ent.shade_plot_handle = Some("D11".to_string());
        vp_ent.visual_style_handle = Some("D12".to_string());
        vp_ent.sun = Some("D13".to_string());
        vp_ent.default_lighting_on = Some(false);
        vp_ent.default_lighting_type = Some(2);
        vp_ent.brightness = Some(-3.0);
        vp_ent.contrast = Some(6.0);
        vp_ent.ambient_light_color = Some(AciColor::from_rgb(90, 80, 70));
        vp_ent.ambient_light_color_name = Some("VpEntAmbient".to_string());
        doc.add_entity(vp_ent);

        let bytes = doc.save_to_bytes(is_binary).expect("save round5 p0-a");
        if !is_binary {
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("ACAD_LAYERSTATES"), "ACAD_LAYERSTATES dictionary missing");
            assert!(text.contains("AcDbXrecord"), "ACAD_LAYERSTATES XRecord marker missing");
        }
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round5 p0-a");

        // Verify ACAD_LAYERSTATES
        let r_ls = reloaded.layer_states.get("PlotView").expect("PlotView");
        assert_eq!(r_ls.description, "Plotting layout state");
        assert_eq!(r_ls.current_layer, "Walls");
        assert!(r_ls.paper_space);
        assert_eq!(r_ls.restore_mask, 0x0FFF);
        let r_prop = r_ls.properties.get("Walls").expect("Walls prop");
        assert!(r_prop.color.use_true_color);
        assert_eq!((r_prop.color.r, r_prop.color.g, r_prop.color.b), (20, 140, 220));
        assert_eq!(r_prop.lineweight, Lineweight::W35);
        assert_eq!(r_prop.transparency.value(), 40);
        assert!(r_prop.is_locked);
        assert!(!r_prop.plot);

        // Verify VIEW
        let r_view = reloaded.views.get("IsoR5").expect("IsoR5");
        assert!(r_view.is_camera_plottable);
        assert_eq!(r_view.default_lighting_on, Some(false));
        assert_eq!(r_view.default_lighting_type, Some(2));
        assert!((r_view.brightness.unwrap() - 12.5).abs() < 1e-6);
        assert!((r_view.contrast.unwrap() - 7.5).abs() < 1e-6);
        assert_eq!(r_view.background_handle.as_deref(), Some("B10"));
        assert_eq!(r_view.shade_plot_handle.as_deref(), Some("B11"));
        assert_eq!(r_view.visual_style_handle.as_deref(), Some("B12"));
        assert_eq!(r_view.sun_handle.as_deref(), Some("B13"));
        assert_eq!(r_view.ambient_light_color_name.as_deref(), Some("CoolAmbient"));

        // Verify VPORT
        let r_vpt = reloaded.vports.get("TileR5").expect("TileR5");
        assert_eq!(r_vpt.view_mode_flags, 5);
        assert_eq!(r_vpt.snap_style_value, 1);
        assert_eq!(r_vpt.grid_behavior, Some(3));
        assert_eq!(r_vpt.major_grid_lines, Some(10));
        assert!((r_vpt.ucs_origin.z - 9.5).abs() < 1e-6, "146 must not overwrite ucs_origin.z");
        assert!((r_vpt.ucs_elevation_value - 42.25).abs() < 1e-6);
        assert_eq!(r_vpt.named_ucs_handle.as_deref(), Some("NamedUcsR5"));
        assert_eq!(r_vpt.base_ucs.as_deref(), Some("BaseUcsR5"));
        assert_eq!(r_vpt.background_handle.as_deref(), Some("C10"));
        assert_eq!(r_vpt.shade_plot_handle.as_deref(), Some("C11"));
        assert_eq!(r_vpt.visual_style_handle.as_deref(), Some("C12"));
        assert_eq!(r_vpt.sun_handle.as_deref(), Some("C13"));
        assert_eq!(r_vpt.default_lighting_on, Some(true));
        assert_eq!(r_vpt.default_lighting_type, Some(1));
        assert!((r_vpt.brightness.unwrap() - 4.0).abs() < 1e-6);
        assert!((r_vpt.contrast.unwrap() - 8.0).abs() < 1e-6);
        assert_eq!(r_vpt.ambient_light_color_name.as_deref(), Some("VPortAmbient"));

        // Verify VIEWPORT entity
        let r_vpe = reloaded.entities.viewports().next().expect("viewport entity");
        assert_eq!(r_vpe.plot_style_sheet, "monochrome.ctb");
        assert_eq!(r_vpe.render_mode, 4);
        assert_eq!(r_vpe.ucs_per_viewport, Some(1));
        assert_eq!(r_vpe.ucs_icon, Some(3));
        assert_eq!(r_vpe.named_ucs_handle.as_deref(), Some("551"));
        assert_eq!(r_vpe.base_ucs_handle.as_deref(), Some("552"));
        assert_eq!(r_vpe.shade_plot_mode, Some(2));
        assert_eq!(r_vpe.major_grid_lines, Some(8));
        assert_eq!(r_vpe.background_handle.as_deref(), Some("D10"));
        assert_eq!(r_vpe.shade_plot_handle.as_deref(), Some("D11"));
        assert_eq!(r_vpe.visual_style_handle.as_deref(), Some("D12"));
        assert_eq!(r_vpe.sun.as_deref(), Some("D13"));
        assert_eq!(r_vpe.default_lighting_on, Some(false));
        assert_eq!(r_vpe.default_lighting_type, Some(2));
        assert!((r_vpe.brightness.unwrap() + 3.0).abs() < 1e-6);
        assert!((r_vpe.contrast.unwrap() - 6.0).abs() < 1e-6);
        assert_eq!(r_vpe.ambient_light_color_name.as_deref(), Some("VpEntAmbient"));
    }

    // 2. XData 1001 followed by non-0 tags inside TABLE/ENTITY + 3. Sparse SPLINE/HELIX weights
    //    + 4. Private-subclass isolation on VIEW/VPORT/VIEWPORT
    let raw_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nLAYER\n5\n2\n70\n1\n",
        "0\nLAYER\n5\n50\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nAfterXData\n",
        "1001\nTESTAPP\n1000\nhello\n62\n3\n370\n50\n",
        "0\nENDTAB\n",
        "0\nTABLE\n2\nVIEW\n5\n6\n70\n1\n",
        "0\nVIEW\n5\n60\n100\nAcDbSymbolTableRecord\n100\nAcDbViewTableRecord\n2\nPrivateView\n",
        "73\n1\n292\n1\n141\n15.0\n",
        "100\nAcDbUnknownPrivateSubclass\n292\n0\n141\n999.0\n",
        "0\nENDTAB\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nSPLINE\n5\n70\n8\n0\n100\nAcDbEntity\n100\nAcDbSpline\n",
        "70\n8\n71\n3\n72\n8\n73\n4\n74\n0\n",
        "40\n0.0\n40\n0.0\n40\n0.0\n40\n0.0\n40\n1.0\n40\n1.0\n40\n1.0\n40\n1.0\n",
        "10\n0.0\n20\n0.0\n30\n0.0\n",
        "10\n1.0\n20\n2.0\n30\n0.0\n41\n2.5\n",
        "10\n3.0\n20\n2.0\n30\n0.0\n",
        "10\n4.0\n20\n0.0\n30\n0.0\n41\n0.5\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let parsed = DxfDocument::load_from_bytes(raw_dxf.as_bytes()).expect("parse raw p0");
    let after_xd = parsed.layers.get("AfterXData").expect("AfterXData layer");
    assert_eq!(after_xd.color.index, 3, "tag 62 after 1001 XData must not be skipped");
    assert_eq!(after_xd.lineweight, Lineweight::W50, "tag 370 after 1001 XData must not be skipped");

    let pv = parsed.views.get("PrivateView").expect("PrivateView");
    assert!(pv.is_camera_plottable);
    assert_eq!(pv.default_lighting_on, Some(true), "unknown 100 subclass must not overwrite 292");
    assert!((pv.brightness.unwrap() - 15.0).abs() < 1e-6, "unknown 100 subclass must not overwrite 141");

    let sp = parsed.entities.splines().next().expect("spline");
    assert_eq!(sp.control_points.len(), 4);
    assert_eq!(sp.weights.len(), 4);
    assert!((sp.weights[0] - 1.0).abs() < 1e-9);
    assert!((sp.weights[1] - 2.5).abs() < 1e-9);
    assert!((sp.weights[2] - 1.0).abs() < 1e-9);
    assert!((sp.weights[3] - 0.5).abs() < 1e-9);
}

#[test]
fn round5_p0_binary_chunking_xdata_shadowing_plotstyle_handles_ascii_and_binary() {
    use netdxf::io::CodeValue;

    // 5. Binary chunking (> 255 bytes), 6. XData shadowing elimination,
    // 7. ACAD_PLOTSTYLENAME + LAYER 390, 8. Monotonic num_handles & authoritative 330
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // 300-byte binary payload on BLOCK_RECORD preview_icon, EntityObject::Opaque, and DxfOpaqueObject
        let big_bytes: Vec<u8> = (0..300).map(|i| (i % 251) as u8).collect();
        let mut blk = Block::new("IconBlock").expect("block");
        blk.record.preview_icon = big_bytes.clone();
        doc.blocks.insert(blk);

        let hex_big = netdxf::io::encode_hex(&big_bytes);
        let opaque_ent = DxfOpaqueEntity::new(
            "SURFACE",
            vec![
                netdxf::entities::DxfTag::new(5, "BEEF0"),
                netdxf::entities::DxfTag::new(8, "0"),
                netdxf::entities::DxfTag::new(100, "AcDbEntity"),
                netdxf::entities::DxfTag::new(100, "AcDbModelerGeometry"),
                netdxf::entities::DxfTag::new(310, hex_big),
            ],
        );
        doc.add_entity(opaque_ent);

        let root_h = doc.object_database.root_handle().to_string();
        let opaque_obj = DxfOpaqueObject::new(
            "MATERIAL",
            vec![
                IoDxfTag::new(100, CodeValue::String("AcDbMaterial".to_string())),
                IoDxfTag::new(1, CodeValue::String("Steel".to_string())),
                IoDxfTag::new(310, CodeValue::Bytes(big_bytes.clone())),
            ],
        );
        doc.object_database
            .register(
                DxfDatabaseObjectPayload::Opaque(opaque_obj),
                Some(&root_h),
                Some("BEEF5"),
            )
            .expect("register opaque material");

        // Layer + TextStyle + Dimension with mixed user & synthetic ACAD XData
        let mut layer = Layer::new("ShadowLayer").expect("layer");
        layer.description = "InitialDesc".to_string();
        doc.layers.add(layer);

        let mut ts = TextStyle::new("ShadowStyle", "arial.ttf").expect("ts");
        ts.font_family_name = "Arial".to_string();
        ts.font_style = FontStyle::BOLD;
        let mut ts_acad = XData::new("ACAD");
        ts_acad.x_data_record.push(XDataRecord::new(XDataCode::String, XDataValue::String("USER_TS_KEEP".to_string())));
        ts.table.object.add_xdata(ts_acad);
        doc.text_styles.add(ts);

        let mut dim = Dimension::linear(Vector2::ZERO, Vector2::new(10.0, 0.0), 5.0, 0.0);
        dim.style_overrides_list.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::TextHeight,
            value: DimensionStyleOverrideValue::Float64(3.0),
        });
        let mut dim_acad = XData::new("ACAD");
        dim_acad.x_data_record.push(XDataRecord::new(XDataCode::String, XDataValue::String("USER_DIM_KEEP".to_string())));
        dim.common.object.add_xdata(dim_acad);
        doc.add_entity(dim);

        let bytes = doc.save_to_bytes(is_binary).expect("save round5 p0-b");
        if !is_binary {
            let ascii = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            assert!(ascii.contains("ACAD_PLOTSTYLENAME"), "ACAD_PLOTSTYLENAME missing on R2000+");
            assert!(ascii.contains("ACDBDICTIONARYWDFLT"), "ACDBDICTIONARYWDFLT missing on R2000+");
            assert!(ascii.contains("ACDBPLACEHOLDER"), "ACDBPLACEHOLDER missing on R2000+");
            assert!(ascii.contains("\n390\n"), "LAYER 390 plot style handle missing on R2000+");
        }

        let mut reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round5 p0-b");

        // Verify monotonic num_handles > 0xBEEF5
        assert!(
            reloaded.num_handles > 0xBEEF5,
            "num_handles ({:#X}) must exceed max loaded handle 0xBEEF5",
            reloaded.num_handles
        );

        // Verify 300-byte binary payloads survived intact
        assert_eq!(reloaded.blocks.get("IconBlock").unwrap().record.preview_icon, big_bytes);

        // Edit Layer description, TextStyle font, and Dimension override -> save again -> verify no shadowing & no duplicate ACAD
        reloaded.layers.get_mut("ShadowLayer").unwrap().description = "EditedDesc".to_string();
        {
            let ts_mut = reloaded.text_styles.get_mut("ShadowStyle").unwrap();
            ts_mut.font_family_name = "Georgia".to_string();
            ts_mut.font_style = FontStyle::ITALIC;
        }
        for ent in reloaded.entities.all_mut() {
            if let EntityObject::Dimension(dim_mut) = ent {
                dim_mut.style_overrides_list.clear();
                dim_mut.style_overrides_list.push(DimensionStyleOverride {
                    override_type: DimensionStyleOverrideType::TextHeight,
                    value: DimensionStyleOverrideValue::Float64(7.5),
                });
            }
        }
        // Move a line with a stale owner_handle into a block -> verify authoritative 330 on save
        let mut moved_line = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        moved_line.common.object.owner_handle = Some("DEAD".to_string());
        reloaded.blocks.get_mut("IconBlock").unwrap().add_entity(moved_line);

        let bytes2 = reloaded.save_to_bytes(is_binary).expect("resave after edits");
        let reloaded2 = DxfDocument::load_from_bytes(&bytes2).expect("reload after edits");
        assert_eq!(reloaded2.layers.get("ShadowLayer").unwrap().description, "EditedDesc");
        let ts2 = reloaded2.text_styles.get("ShadowStyle").unwrap();
        assert_eq!(ts2.font_family_name, "Georgia");
        assert_eq!(ts2.font_style, FontStyle::ITALIC);
        assert!(ts2.table.object.x_data.get("ACAD").is_some_and(|xd| {
            xd.x_data_record.iter().any(|r| matches!(&r.value, XDataValue::String(s) if s == "USER_TS_KEEP"))
        }));
        let dim2 = reloaded2.entities.dimensions().next().unwrap();
        assert!(dim2.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TextHeight
                && matches!(o.value, DimensionStyleOverrideValue::Float64(v) if (v - 7.5).abs() < 1e-9)
        }));
        assert!(dim2.common.object.x_data.get("ACAD").is_some_and(|xd| {
            xd.x_data_record.iter().any(|r| matches!(&r.value, XDataValue::String(s) if s == "USER_DIM_KEEP"))
        }));

        let icon_blk2 = reloaded2.blocks.get("IconBlock").unwrap();
        let blk_h = icon_blk2.record.object.handle.as_deref().unwrap();
        let moved_owner = icon_blk2.entities[0].common().object.owner_handle.as_deref();
        assert_eq!(moved_owner, Some(blk_h), "330 owner handle must match enclosing block");
    }
}

#[test]
fn round5_p1_imagedef_lightlist_attrib_hatch_mline_r12_mesh_ascii_and_binary() {
    use netdxf::objects::{DxfLightList, DxfLightListEntry, MLineStyle};

    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // 9. IMAGEDEF 11/21 reciprocal pixel size (Inches: 25.4 / 96.0)
        let mut img_def = ImageDefinition::new("ImgR5", "photo.png", 800, 600).expect("imgdef");
        img_def.resolution_units = ImageResolutionUnits::Inches;
        img_def.horizontal_resolution = 96.0;
        img_def.vertical_resolution = 120.0;
        doc.image_definitions.add(img_def);
        doc.add_entity(Image::new("ImgR5", Vector3::ZERO, 10.0, 7.5));
        doc.add_entity(Image::new("ImgR5", Vector3::new(20.0, 0.0, 0.0), 10.0, 7.5));

        // 10. LIGHTLIST group 1 light_name
        let root_h = doc.object_database.root_handle().to_string();
        let mut ll = DxfLightList::new();
        ll.entries.push(DxfLightListEntry::new("AA10", "KeyLight_01"));
        doc.object_database
            .register(DxfDatabaseObjectPayload::LightList(ll), Some(&root_h), Some("A100"))
            .expect("register lightlist");

        // 11. ATTRIB & ATTDEF 39/347/390/73
        let mut blk = Block::new("AttrBlkR5").expect("blk");
        let mut ad = AttributeDefinition::new("PARTNO");
        ad.thickness = 1.75;
        ad.field_length = 24;
        ad.material_handle = Some("A10".to_string());
        ad.plot_style_handle = Some("B10".to_string());
        let mut att = Attribute::from_definition(&ad);
        att.value = "PN-42".to_string();
        att.thickness = 2.25;
        att.field_length = 32;
        att.material_handle = Some("A20".to_string());
        att.plot_style_handle = Some("B20".to_string());
        blk.attribute_definitions.insert("PARTNO".to_string(), ad);
        doc.blocks.insert(blk);
        let mut ins = Insert::new("AttrBlkR5");
        ins.attributes.push(att);
        doc.add_entity(ins);

        // 12. HATCH gradient shift 461 (non-0.0/0.5 float)
        let poly = HatchBoundaryPathEdge::Polyline {
            vertexes: vec![
                (Vector2::new(0.0, 0.0), 0.0),
                (Vector2::new(10.0, 0.0), 0.0),
                (Vector2::new(10.0, 10.0), 0.0),
                (Vector2::new(0.0, 10.0), 0.0),
            ],
            is_closed: true,
        };
        let mut hatch = Hatch::new(HatchPattern::solid(), vec![HatchBoundaryPath::new(vec![poly])]);
        let mut grad = HatchGradientPattern::single_color_gradient(
            AciColor::from_cad_index(1),
            0.5,
            HatchGradientPatternType::Linear,
        );
        grad.shift = 0.35;
        grad.centered = false;
        hatch.gradient = Some(grad);
        doc.add_entity(hatch);

        // 16. MESH group 72 blend_crease separated from 91 subdivision_level
        let mut mesh = Mesh::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(1.0, 1.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            vec![vec![0, 1, 2, 3]],
        );
        mesh.subdivision_level = 3;
        mesh.blend_crease = false;
        doc.add_entity(mesh);

        let bytes = doc.save_to_bytes(is_binary).expect("save round5 p1");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round5 p1");

        let r_idef = reloaded.image_definitions.get("ImgR5").expect("ImgR5");
        assert!((r_idef.horizontal_resolution - 96.0).abs() < 1e-6);
        assert!((r_idef.vertical_resolution - 120.0).abs() < 1e-6);

        let r_ll_rec = reloaded.object_database.get("A100").expect("lightlist");
        if let DxfDatabaseObjectPayload::LightList(ref r_ll) = r_ll_rec.payload {
            assert_eq!(r_ll.entries.len(), 1);
            assert_eq!(r_ll.entries[0].light_handle, "AA10");
            assert_eq!(r_ll.entries[0].light_name, "KeyLight_01");
        } else {
            panic!("expected LightList");
        }

        let r_ad = reloaded.blocks.get("AttrBlkR5").unwrap().attribute_definitions.get("PARTNO").unwrap();
        assert!((r_ad.thickness - 1.75).abs() < 1e-6);
        assert_eq!(r_ad.field_length, 24);
        assert_eq!(r_ad.material_handle.as_deref(), Some("A10"));
        assert_eq!(r_ad.plot_style_handle.as_deref(), Some("B10"));

        let r_att = &reloaded.entities.inserts().next().unwrap().attributes[0];
        assert!((r_att.thickness - 2.25).abs() < 1e-6);
        assert_eq!(r_att.field_length, 32);
        assert_eq!(r_att.material_handle.as_deref(), Some("A20"));
        assert_eq!(r_att.plot_style_handle.as_deref(), Some("B20"));

        let r_hatch = reloaded.entities.hatches().next().expect("hatch");
        assert!((r_hatch.gradient.as_ref().unwrap().shift - 0.35).abs() < 1e-6);

        let r_mesh = reloaded.entities.meshes().next().expect("mesh");
        assert_eq!(r_mesh.subdivision_level, 3);
        assert!(!r_mesh.blend_crease);
    }

    // 12b. HATCH polyline boundary 42 bulge with 72 == 0 + 13. MLINE 340 fallback when 2 is absent
    let hatch_and_mline = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nHATCH\n5\n81\n8\n0\n100\nAcDbEntity\n100\nAcDbHatch\n",
        "10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n",
        "92\n2\n72\n0\n73\n1\n93\n3\n",
        "10\n0\n20\n0\n42\n0.5\n",
        "10\n10\n20\n0\n",
        "10\n10\n20\n10\n",
        "97\n0\n75\n0\n76\n1\n98\n0\n",
        "0\nMLINE\n5\n82\n8\n0\n100\nAcDbEntity\n100\nAcDbMline\n",
        "340\n99A\n40\n1.0\n70\n0\n71\n1\n72\n2\n73\n2\n",
        "10\n0\n20\n0\n30\n0\n11\n0\n21\n0\n31\n0\n11\n10\n21\n0\n31\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n3\nACAD_MLINESTYLE\n350\n17\n",
        "0\nDICTIONARY\n5\n17\n330\nC\n100\nAcDbDictionary\n3\nWallML\n350\n99A\n",
        "0\nMLINESTYLE\n5\n99A\n330\n17\n100\nAcDbMlineStyle\n2\nWallML\n70\n0\n62\n256\n51\n90\n52\n90\n71\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let hm_doc = DxfDocument::load_from_bytes(hatch_and_mline.as_bytes()).expect("load hatch+mline");
    let hm_h = hm_doc.entities.hatches().next().expect("hatch");
    if let HatchBoundaryPathEdge::Polyline { ref vertexes, .. } = hm_h.boundary_paths[0].edges[0] {
        assert_eq!(vertexes.len(), 3, "42 with 72==0 must not terminate polyline vertex loop");
        assert!((vertexes[0].1 - 0.5).abs() < 1e-9);
    } else {
        panic!("expected Polyline boundary edge");
    }
    let hm_ml = hm_doc.entities.mlines().next().expect("mline");
    assert_eq!(hm_ml.style, "WallML", "MLINE 340 handle must resolve when group 2 is absent");
    let _ = MLineStyle::DEFAULT_NAME;

    // 14. R12 dispatch preserving AutoCad12 + R12 XData + R12 DIMSTYLE & VPORT tags
    let mut r12_doc = DxfDocument::with_version(DxfVersion::AutoCad12);
    let mut r12_line = Line::new(Vector3::ZERO, Vector3::new(5.0, 5.0, 0.0));
    let mut xd = XData::new("R12APP");
    xd.x_data_record.push(XDataRecord::new(XDataCode::String, XDataValue::String("R12Payload".to_string())));
    xd.x_data_record.push(XDataRecord::new(XDataCode::Int16, XDataValue::Int16(42)));
    r12_line.common.object.add_xdata(xd);
    r12_doc.add_entity(r12_line);
    let mut r12_ds = DimensionStyle::new("R12Style").expect("r12 ds");
    r12_ds.dim_roundoff = 0.25;
    r12_ds.dim_line_extend = 0.5;
    r12_ds.tolerances.upper_limit = 0.1;
    r12_ds.tolerances.lower_limit = 0.05;
    r12_ds.tolerances.display_method = DimensionStyleTolerancesDisplayMethod::Deviation;
    r12_ds.alternate_units.enabled = true;
    r12_ds.alternate_units.length_precision = 3;
    r12_ds.alternate_units.multiplier = 25.4;
    r12_doc.dimension_styles.add(r12_ds);
    let mut r12_vp = VPort::new("R12Port").expect("r12 vport");
    r12_vp.snap_rotation_angle = 15.0;
    r12_vp.view_twist_angle = 30.0;
    r12_vp.view_mode_flags = 3;
    r12_vp.circle_sides = 500;
    r12_vp.snap_style_value = 1;
    r12_doc.vports.add(r12_vp);

    let r12_bytes = DxfR12Codec::write_to_bytes(&r12_doc).expect("write r12");
    let r12_loaded = DxfDocument::load_from_bytes(&r12_bytes).expect("load r12 via DxfDocument");
    assert_eq!(r12_loaded.drawing_variables.acad_ver, DxfVersion::AutoCad12);
    let r12_l = r12_loaded.entities.lines().next().expect("r12 line");
    assert!(r12_l.common.object.x_data.contains_key("R12APP"));
    let r12_ds_l = r12_loaded.dimension_styles.get("R12Style").expect("R12Style");
    assert!((r12_ds_l.dim_roundoff - 0.25).abs() < 1e-6);
    assert!((r12_ds_l.dim_line_extend - 0.5).abs() < 1e-6);
    assert!(r12_ds_l.alternate_units.enabled);
    assert_eq!(r12_ds_l.alternate_units.length_precision, 3);
    let r12_vp_l = r12_loaded.vports.get("R12Port").expect("R12Port");
    assert!((r12_vp_l.snap_rotation_angle - 15.0).abs() < 1e-6);
    assert!((r12_vp_l.view_twist_angle - 30.0).abs() < 1e-6);
    assert_eq!(r12_vp_l.view_mode_flags, 3);
    assert_eq!(r12_vp_l.circle_sides, 500);
    assert_eq!(r12_vp_l.snap_style_value, 1);
}

#[test]
fn round5_p2_dicts_opaque_mleader_table_field_dimstyle_classes_binary_codes() {
    use netdxf::header::{HeaderVariable, HeaderVariableValue};
    use netdxf::io::{BinaryCodeValueReader, BinaryCodeValueWriter, ICodeValueReader};
    use netdxf::objects::{
        DictionaryCloningFlags, DxfDictionaryEntry, DxfMLeaderStyle, DxfStoredField,
    };

    // 15, 17, 18 full ASCII & Binary round-trip
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // 15. Standard dictionary (ACAD_GROUP) preserving cloning_flags, is_hard_owner, extra entry, xdata
        let root_h = doc.object_database.root_handle().to_string();
        let mut grp_dict = DxfDictionary::new();
        grp_dict.is_hard_owner = true;
        grp_dict.cloning_flags = DictionaryCloningFlags::UseClone;
        grp_dict.entries.push(DxfDictionaryEntry {
            name: "EXTRA_DICT_KEY".to_string(),
            target_handle: "F001".to_string(),
            hard_owner: true,
        });
        let mut dict_xd = XData::new("DICTAPP");
        dict_xd.x_data_record.push(XDataRecord::new(XDataCode::String, XDataValue::String("DictMeta".to_string())));
        grp_dict.object.add_xdata(dict_xd);
        let grp_dict_h = doc
            .object_database
            .register(DxfDatabaseObjectPayload::Dictionary(grp_dict), Some(&root_h), Some("1D01"))
            .expect("register custom group dict");
        doc.object_database
            .register(
                DxfDatabaseObjectPayload::Placeholder(netdxf::objects::DxfPlaceholder::default()),
                Some(&grp_dict_h),
                Some("F001"),
            )
            .expect("register custom group entry target");
        doc.object_database.root_mut().entries.push(DxfDictionaryEntry {
            name: "ACAD_GROUP".to_string(),
            target_handle: grp_dict_h.clone(),
            hard_owner: false,
        });

        // 17. MultiLeader with long >250 char text, bg fill, attachments, scale, overrides
        let long_ml_text = "MLeaderChunk_".repeat(25);
        let mut ml = MultiLeader::with_mtext(
            long_ml_text.clone(),
            Vector3::new(10.0, 10.0, 0.0),
            vec![Vector3::ZERO, Vector3::new(5.0, 10.0, 0.0)],
        );
        ml.text_color = AciColor::from_cad_index(3);
        ml.use_background_fill = true;
        ml.use_background_mask_fill = true;
        ml.background_fill_color = Some(AciColor::from_cad_index(4));
        ml.background_transparency = 0x0200_0080;
        ml.background_scale_factor = 1.8;
        ml.text_attachment = 2;
        ml.text_flow_direction = 3;
        ml.entity_scale = Some(2.0);
        ml.dogleg_length = Some(6.5);
        ml.landing_gap = Some(1.25);
        ml.leader_linetype_handle = Some("A11".to_string());
        ml.arrowhead_handle = Some("A12".to_string());
        ml.override_flags = 0x15;
        ml.text_left_attachment = Some(4);
        ml.text_right_attachment = Some(5);
        ml.text_angle_type = Some(2);
        ml.text_alignment = Some(1);
        ml.block_connection_type = Some(1);
        ml.text_attachment_direction = Some(1);
        ml.attachment_direction_271 = Some(1);
        ml.bottom_attachment_272 = Some(9);
        ml.top_attachment_273 = Some(10);
        doc.add_entity(ml);

        // 17. MLEADERSTYLE description != name + missing style tags
        let mut mls = DxfMLeaderStyle::new("StyleR5").expect("mls");
        mls.description = "Distinct MLeader Description".to_string();
        mls.default_text = "DefaultCallout".to_string();
        mls.draw_leader_order_type = 0;
        mls.max_leader_segment_points = 4;
        mls.first_segment_angle_constraint = 15.0;
        mls.second_segment_angle_constraint = 30.0;
        mls.align_space = 0.5;
        mls.block_rotation = 45.0;
        mls.break_size = 0.25;
        mls.enable_frame_text = true;
        mls.enable_block_scale = false;
        mls.enable_block_rotation = false;
        mls.overwrite_property_value = true;
        mls.is_annotative = true;
        mls.text_always_left_justify = true;
        mls.text_attachment_direction = Some(1);
        mls.text_bottom_attachment_272 = Some(9);
        mls.text_top_attachment_273 = Some(10);
        doc.mleader_styles.add(mls);

        // 17. StoredTable with per-cell formatting tags
        let mut tbl = StoredTable::new(1, 1);
        tbl.cells[0].text = "CellA".to_string();
        tbl.cells[0].tags.push((170, "5".to_string()));
        tbl.cells[0].tags.push((62, "2".to_string()));
        tbl.cells[0].tags.push((145, "0.25".to_string()));
        doc.add_entity(tbl);

        // 17. Field with child handles, eval flags/status, AcValue tags
        let mut fld = DxfStoredField::new("AcExpr", "%<\\AcVar Date>%");
        fld.child_handles = vec!["F10".to_string(), "F11".to_string()];
        fld.object_ids = vec!["F20".to_string()];
        fld.evaluation_option = 31;
        fld.filing_option = 2;
        fld.field_state = 1;
        fld.eval_status_raw = Some(1);
        fld.evaluation_error_code = 7;
        fld.evaluation_error_message = "WarnMsg".to_string();
        fld.evaluated_text = "2026".to_string();
        fld.ac_value_tags = vec![(93, "4".to_string()), (302, "RawVal".to_string())];
        doc.object_database
            .register(DxfDatabaseObjectPayload::Field(fld), Some(&root_h), Some("F300"))
            .expect("register field");

        // 18. LinetypeSegmentRotationType::Upright
        let mut lt = Linetype::new("UprightLT").expect("lt");
        lt.segments.push(LinetypeSegment::Simple { length: 5.0 });
        lt.segments.push(LinetypeSegment::Text {
            length: -2.0,
            text: "GAS".to_string(),
            style: TextStyle::DEFAULT_NAME.to_string(),
            offset: Vector2::new(0.0, -0.5),
            rotation_type: LinetypeSegmentRotationType::Upright,
            rotation: 0.0,
            scale: 1.0,
        });
        doc.linetypes.add(lt);

        // 18. DSTYLE symmetrical tolerance + AltUnitsStackedUnits
        let mut dim = Dimension::linear(Vector2::ZERO, Vector2::new(25.0, 0.0), 5.0, 0.0);
        dim.style_overrides_list.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::TolerancesDisplayMethod,
            value: DimensionStyleOverrideValue::TolerancesDisplayMethod(
                DimensionStyleTolerancesDisplayMethod::Symmetrical,
            ),
        });
        dim.style_overrides_list.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::TolerancesUpperLimit,
            value: DimensionStyleOverrideValue::Float64(0.05),
        });
        dim.style_overrides_list.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::AltUnitsLengthUnits,
            value: DimensionStyleOverrideValue::LinearUnitType(LinearUnitType::Architectural),
        });
        dim.style_overrides_list.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::AltUnitsStackedUnits,
            value: DimensionStyleOverrideValue::Bool(true),
        });
        doc.add_entity(dim);

        // 18. Existing *D1 must NOT be overwritten by build_all_dimension_blocks
        let mut existing_d1 = Block::new_unchecked("*D1", false);
        existing_d1.add_entity(Point::new(Vector3::new(99.0, 99.0, 0.0)));
        doc.blocks.insert(existing_d1);
        doc.build_all_dimension_blocks();
        assert_eq!(
            doc.blocks.get("*D1").unwrap().entities.len(),
            1,
            "existing *D1 must not be overwritten"
        );
        assert!(doc.blocks.get("*D2").is_some(), "new dimension block should allocate *D2");

        // 18. Stale $DIMTXT in custom_variables must NOT shadow edited Standard DimensionStyle
        doc.drawing_variables.add_custom_variable(HeaderVariable::new(
            "$DIMTXT",
            40,
            HeaderVariableValue::Float(99.0),
        ));
        doc.dimension_styles.get_mut("Standard").unwrap().text_height = 4.25;

        // 18. CLASSES: 2 Images -> IMAGEDEF_REACTOR count == 2; OLE2FRAME registered
        let idef = ImageDefinition::new("ImgCls", "c.png", 10, 10).expect("idef");
        doc.image_definitions.add(idef);
        doc.add_entity(Image::new("ImgCls", Vector3::ZERO, 1.0, 1.0));
        doc.add_entity(Image::new("ImgCls", Vector3::new(5.0, 0.0, 0.0), 1.0, 1.0));
        doc.add_entity(Ole2Frame::new(Vector3::ZERO, Vector3::new(2.0, 2.0, 0.0), vec![1, 2, 3]));

        let bytes = doc.save_to_bytes(is_binary).expect("save round5 p2");
        if !is_binary {
            let ascii = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            assert!(ascii.contains("$DIMTXT\n 40\n4.25") || ascii.contains("$DIMTXT\n40\n4.25"));
            assert!(!ascii.contains("$DIMTXT\n 40\n99"));
        }
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round5 p2");

        // Verify standard dictionary preservation
        let r_grp_rec = reloaded.object_database.get(&grp_dict_h).expect("ACAD_GROUP rec");
        if let DxfDatabaseObjectPayload::Dictionary(ref d) = r_grp_rec.payload {
            assert!(d.is_hard_owner);
            assert_eq!(d.cloning_flags, DictionaryCloningFlags::UseClone);
            assert!(d.entries.iter().any(|e| e.name == "EXTRA_DICT_KEY" && e.hard_owner));
            assert!(d.object.x_data.contains_key("DICTAPP"));
        } else {
            panic!("expected Dictionary");
        }

        // Verify MultiLeader
        let r_ml = reloaded.entities.multi_leaders().next().expect("mleader");
        assert_eq!(r_ml.text, long_ml_text);
        assert_eq!(r_ml.text_color.index, 3);
        assert!(r_ml.use_background_fill);
        assert!(r_ml.use_background_mask_fill);
        assert_eq!(r_ml.background_fill_color.unwrap().index, 4);
        assert_eq!(r_ml.background_transparency, 0x0200_0080);
        assert!((r_ml.background_scale_factor - 1.8).abs() < 1e-6);
        assert_eq!(r_ml.text_attachment, 2);
        assert_eq!(r_ml.text_flow_direction, 3);
        assert!((r_ml.entity_scale.unwrap() - 2.0).abs() < 1e-6);
        assert!((r_ml.dogleg_length.unwrap() - 6.5).abs() < 1e-6);
        assert!((r_ml.landing_gap.unwrap() - 1.25).abs() < 1e-6);
        assert_eq!(r_ml.leader_linetype_handle.as_deref(), Some("A11"));
        assert_eq!(r_ml.arrowhead_handle.as_deref(), Some("A12"));
        assert_eq!(r_ml.override_flags, 0x15);
        assert_eq!(r_ml.text_left_attachment, Some(4));
        assert_eq!(r_ml.text_right_attachment, Some(5));
        assert_eq!(r_ml.attachment_direction_271, Some(1));
        assert_eq!(r_ml.bottom_attachment_272, Some(9));
        assert_eq!(r_ml.top_attachment_273, Some(10));

        // Verify MLEADERSTYLE
        let r_mls = reloaded.mleader_styles.get("StyleR5").expect("StyleR5");
        assert_eq!(r_mls.description, "Distinct MLeader Description");
        assert_eq!(r_mls.default_text, "DefaultCallout");
        assert_eq!(r_mls.draw_leader_order_type, 0);
        assert_eq!(r_mls.max_leader_segment_points, 4);
        assert!(r_mls.enable_frame_text);
        assert!(!r_mls.enable_block_scale);
        assert!(!r_mls.enable_block_rotation);
        assert!(r_mls.overwrite_property_value);
        assert!(r_mls.is_annotative);
        assert!(r_mls.text_always_left_justify);
        assert_eq!(r_mls.text_attachment_direction, Some(1));

        // Verify StoredTable cell tags
        let r_tbl = reloaded.entities.tables().next().expect("table");
        assert!(r_tbl.cells[0].tags.iter().any(|(c, v)| *c == 170 && v == "5"));
        assert!(r_tbl.cells[0].tags.iter().any(|(c, v)| *c == 62 && v == "2"));

        // Verify Field
        if let DxfDatabaseObjectPayload::Field(ref rf) = reloaded.object_database.get("F300").unwrap().payload {
            assert_eq!(rf.child_handles, vec!["F10", "F11"]);
            assert_eq!(rf.object_ids, vec!["F20"]);
            assert_eq!(rf.evaluation_option, 31);
            assert_eq!(rf.filing_option, 2);
            assert_eq!(rf.field_state, 1);
            assert_eq!(rf.eval_status_raw, Some(1));
            assert_eq!(rf.evaluation_error_code, 7);
            assert_eq!(rf.evaluation_error_message, "WarnMsg");
            assert!(rf.ac_value_tags.iter().any(|(c, v)| *c == 93 && v == "4"));
        } else {
            panic!("expected Field");
        }

        // Verify Upright linetype
        let r_lt = reloaded.linetypes.get("UprightLT").expect("UprightLT");
        assert!(matches!(
            r_lt.segments[1],
            LinetypeSegment::Text { rotation_type: LinetypeSegmentRotationType::Upright, .. }
        ));

        // Verify DSTYLE symmetrical tolerance + AltUnitsStackedUnits
        let r_dim = reloaded.entities.dimensions().next().expect("dim");
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TolerancesDisplayMethod
                && o.value
                    == DimensionStyleOverrideValue::TolerancesDisplayMethod(
                        DimensionStyleTolerancesDisplayMethod::Symmetrical,
                    )
        }));
        assert!(r_dim.style_overrides_list.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::AltUnitsStackedUnits
                && o.value == DimensionStyleOverrideValue::Bool(true)
        }));

        // Verify CLASSES instance counts
        let reactor_cls = reloaded
            .classes
            .iter()
            .find(|c| c.dxf_name.eq_ignore_ascii_case("IMAGEDEF_REACTOR"))
            .expect("IMAGEDEF_REACTOR class");
        assert_eq!(reactor_cls.instance_count, 2);
        assert!(reloaded.classes.iter().any(|c| c.dxf_name.eq_ignore_ascii_case("OLE2FRAME")));
    }

    // 18. R2000 transparency parity (matches .NET netDxf): 440 & AcCmTransparency round-trip cleanly on AutoCad2000
    let mut r2000 = DxfDocument::with_version(DxfVersion::AutoCad2000);
    let mut l2000 = Layer::new("TLayer").expect("layer");
    l2000.transparency = Transparency::new(50).expect("transparency");
    r2000.layers.add(l2000);
    let mut ln2000 = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    ln2000.common.transparency = Transparency::new(50).expect("transparency");
    r2000.add_entity(ln2000);
    let r2000_bytes = r2000.save_to_bytes(false).expect("save r2000");
    let r2000_reloaded = DxfDocument::load_from_bytes(&r2000_bytes).expect("reload r2000");
    assert_eq!(r2000_reloaded.layers.get("TLayer").unwrap().transparency.value(), 50);
    assert_eq!(r2000_reloaded.entities.lines().next().unwrap().common.transparency.value(), 50);

    // 18. BinaryCodeValueWriter + BinaryCodeValueReader negative extended group codes (-1, -5)
    let mut bin_buf = Vec::new();
    {
        let mut bw = BinaryCodeValueWriter::new(&mut bin_buf, true).expect("binary writer");
        bw.write_str(-1, "ENTNAME").expect("write -1");
        bw.write_str(-5, "REACTOR").expect("write -5");
        bw.write_str(0, "EOF").expect("write EOF");
        bw.flush().expect("flush");
    }
    let mut br = BinaryCodeValueReader::new(std::io::BufReader::new(Cursor::new(bin_buf)), encoding_rs::UTF_8, true)
        .expect("binary reader");
    assert!(br.next().expect("read -1"));
    assert_eq!(br.code(), -1);
    assert_eq!(br.value().as_str(), "ENTNAME");
    assert!(br.next().expect("read -5"));
    assert_eq!(br.code(), -5);
    assert_eq!(br.value().as_str(), "REACTOR");
    assert!(br.next().expect("read EOF"));
    assert_eq!(br.code(), 0);
}

#[test]
fn round6_polyline_spline_fit_heavyweight_and_polyface_metadata() {
    // 1. SPLINE_FIT PolygonMesh & Polyline3D bit-16 control-frame vs bit-8 fitted vertices
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        let ctrl_grid = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 1.0),
            Vector3::new(0.0, 10.0, 2.0),
            Vector3::new(10.0, 10.0, 3.0),
        ];
        let fit_grid = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 0.0, 0.5),
            Vector3::new(10.0, 0.0, 1.0),
            Vector3::new(0.0, 5.0, 1.0),
            Vector3::new(5.0, 5.0, 1.5),
            Vector3::new(10.0, 5.0, 2.0),
        ];
        let mut pm = PolygonMesh::new(2, 2, ctrl_grid.clone());
        pm.smooth_type = PolylineSmoothType::Quadratic;
        pm.is_spline_fit = true;
        pm.density_m = 2;
        pm.density_n = 3;
        pm.spline_fit_vertexes = fit_grid.clone();
        doc.add_entity(pm);

        // Control-frame-only SPLINE_FIT PolygonMesh (fitted vertices absent -> control vertices must never be wiped!)
        let mut pm_ctrl_only = PolygonMesh::new(2, 2, ctrl_grid.clone());
        pm_ctrl_only.smooth_type = PolylineSmoothType::Cubic;
        pm_ctrl_only.is_spline_fit = true;
        doc.add_entity(pm_ctrl_only);

        // SPLINE_FIT Polyline3D with both control and fitted vertices
        let mut pl3 = Polyline3D::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(5.0, 5.0, 2.0),
                Vector3::new(10.0, 0.0, 4.0),
            ],
            false,
        );
        pl3.smooth_type = PolylineSmoothType::Cubic;
        pl3.is_spline_fit = true;
        pl3.spline_fit_vertexes = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(2.5, 2.5, 1.0),
            Vector3::new(5.0, 4.0, 2.0),
            Vector3::new(10.0, 0.0, 4.0),
        ];
        doc.add_entity(pl3);

        // 2. Heavyweight 2D POLYLINE smooth/curve_fit/tangent/vertex_flags/SEQEND
        let mut pl2 = Polyline2D::new(
            vec![
                Polyline2DVertex::with_bulge(0.0, 0.0, 0.25),
                Polyline2DVertex::new(10.0, 5.0),
                Polyline2DVertex::new(20.0, 0.0),
            ],
            false,
        );
        pl2.is_heavyweight = true;
        pl2.is_curve_fit = true;
        pl2.smooth_type = PolylineSmoothType::Cubic;
        pl2.elevation = 3.5;
        pl2.thickness = 1.25;
        pl2.set_vertex_tangent(0, Some(30.0));
        pl2.set_vertex_flags(1, VertexTypeFlags::CURVE_FIT_VERTEX.bits());
        pl2.end_sequence_handle = Some("55A1".to_string());
        doc.add_entity(pl2);

        // 3. PolyfaceMeshFace per-face 6/370/430/440 & conditional group 8
        let mut face_styled = PolyfaceMeshFace::new(vec![1, 2, 3]);
        face_styled.face_layer = Some("FaceLayer".to_string());
        face_styled.face_linetype = Some("DASHED".to_string());
        face_styled.face_color = Some(AciColor::from_rgb(10, 120, 220));
        face_styled.face_color_name = Some("CUSTOM$BLUE".to_string());
        face_styled.face_lineweight = Some(Lineweight::W35);
        face_styled.face_transparency = Some(Transparency::new(40).expect("transparency"));
        let face_plain = PolyfaceMeshFace::new(vec![1, 3, 4]);
        let pf = PolyfaceMesh::new(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(4.0, 0.0, 0.0),
                Vector3::new(4.0, 4.0, 0.0),
                Vector3::new(0.0, 4.0, 0.0),
            ],
            vec![face_styled, face_plain],
        );
        doc.add_entity(pf);

        let bytes = doc.save_to_bytes(is_binary).expect("save round6 polyline/mesh");
        if !is_binary {
            let ascii = String::from_utf8_lossy(&bytes);
            assert!(ascii.contains("AcDb2dPolyline"), "heavyweight 2D polyline must emit AcDb2dPolyline");
            assert!(ascii.contains("AcDb2dVertex"), "heavyweight 2D polyline must emit AcDb2dVertex");
        }
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round6 polyline/mesh");

        let meshes: Vec<&PolygonMesh> = reloaded.entities.polygon_meshes().collect();
        assert_eq!(meshes.len(), 2);
        assert_eq!(meshes[0].m, 2);
        assert_eq!(meshes[0].n, 2);
        assert_eq!(meshes[0].vertexes.len(), 4, "m*n control grid must stay exact");
        assert_eq!(meshes[0].spline_fit_vertexes.len(), 6);
        assert!(meshes[0].is_spline_fit);
        assert_eq!(meshes[0].smooth_type, PolylineSmoothType::Quadratic);
        assert_eq!(meshes[1].vertexes.len(), 4, "control-only SPLINE_FIT mesh must never be wiped");
        assert!(meshes[1].spline_fit_vertexes.is_empty());
        assert!(meshes[1].is_spline_fit);

        let r_pl3 = reloaded.entities.polylines3d().next().expect("pl3");
        assert!(r_pl3.is_spline_fit);
        assert_eq!(r_pl3.smooth_type, PolylineSmoothType::Cubic);
        assert_eq!(r_pl3.vertexes.len(), 3);
        assert_eq!(r_pl3.spline_fit_vertexes.len(), 4);

        let r_pl2 = reloaded.entities.polylines2d().next().expect("pl2");
        assert!(r_pl2.is_heavyweight);
        assert!(r_pl2.is_curve_fit);
        assert!(r_pl2.is_spline_fit);
        assert_eq!(r_pl2.smooth_type, PolylineSmoothType::Cubic);
        assert!((r_pl2.elevation - 3.5).abs() < 1e-6);
        assert!((r_pl2.thickness - 1.25).abs() < 1e-6);
        assert!((r_pl2.vertex_tangent(0).expect("tangent") - 30.0).abs() < 1e-6);
        assert_ne!(
            r_pl2.vertex_flags_at(0) & VertexTypeFlags::CURVE_FIT_TANGENT_DEFINED.bits(),
            0
        );
        assert_ne!(
            r_pl2.vertex_flags_at(1) & VertexTypeFlags::CURVE_FIT_VERTEX.bits(),
            0
        );
        assert_eq!(r_pl2.end_sequence_handle.as_deref(), Some("55A1"));

        let r_pf = reloaded.entities.polyface_meshes().next().expect("pf");
        assert_eq!(r_pf.faces.len(), 2);
        let rf0 = &r_pf.faces[0];
        assert_eq!(rf0.face_layer.as_deref(), Some("FaceLayer"));
        assert_eq!(rf0.face_linetype.as_deref(), Some("DASHED"));
        assert_eq!(rf0.face_color_name.as_deref(), Some("CUSTOM$BLUE"));
        assert_eq!(rf0.face_lineweight, Some(Lineweight::W35));
        assert_eq!(rf0.face_transparency.map(|t| t.value()), Some(40));
        assert_eq!(r_pf.faces[1].face_layer, None, "None face_layer must stay None");
    }
}

#[test]
fn round6_xrecord_tolerance_encoding_insert_and_spline() {
    use netdxf::io::{decode_with_code_page, encode_with_code_page, resolve_dxf_encoding};
    use netdxf::objects::DxfXRecord;

    // 4. XRECORD unparseable numeric tags (ASCII preserves verbatim; Binary emits finite 0/0.0)
    {
        let mut xr_doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let root_h = xr_doc.object_database.root_handle().to_string();
        let mut xr = DxfXRecord::new();
        xr.entries.push(DxfTag::new(10, "NOT_A_DOUBLE"));
        xr.entries.push(DxfTag::new(40, "NaN"));
        xr.entries.push(DxfTag::new(70, "BAD_I16"));
        xr.entries.push(DxfTag::new(90, "BAD_I32"));
        xr.entries.push(DxfTag::new(160, "BAD_I64"));
        xr.entries.push(DxfTag::new(1, "KEEP_ME"));
        xr_doc
            .object_database
            .register(DxfDatabaseObjectPayload::XRecord(xr), Some(&root_h), Some("9A01"))
            .expect("register xrecord");

        let ascii_bytes = xr_doc.save_to_bytes(false).expect("save xrecord ascii");
        let ascii = String::from_utf8_lossy(&ascii_bytes);
        assert!(ascii.contains("NOT_A_DOUBLE"), "ASCII XRECORD must not drop unparseable double");
        assert!(ascii.contains("NaN"), "ASCII XRECORD must not drop non-finite double");
        assert!(ascii.contains("BAD_I16"), "ASCII XRECORD must not drop unparseable i16");
        assert!(ascii.contains("BAD_I32"), "ASCII XRECORD must not drop unparseable i32");
        assert!(ascii.contains("BAD_I64"), "ASCII XRECORD must not drop unparseable i64");
        assert!(ascii.contains("KEEP_ME"));

        let bin_bytes = xr_doc.save_to_bytes(true).expect("save xrecord binary");
        let bin_reloaded = DxfDocument::load_from_bytes(&bin_bytes).expect("reload xrecord binary");
        let r_xr = match &bin_reloaded.object_database.get("9A01").expect("xrecord").payload {
            DxfDatabaseObjectPayload::XRecord(x) => x,
            other => panic!("expected XRecord, got {other:?}"),
        };
        assert_eq!(r_xr.entries.len(), 6, "no Binary XRECORD tag may be silently dropped");
        assert_eq!(r_xr.entries.last().unwrap().value, "KEEP_ME");
    }

    // 5 & 8. Tolerance DSTYLE 178/340/140 + Fit-point-only Spline save flags (ASCII & Binary)
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);

        // 5. Tolerance DSTYLE 178 (TextColor) & 340 (TextStyle) + 140 (TextHeight)
        let ts = TextStyle::new("TolFont", "romans.shx").expect("ts");
        doc.text_styles.add(ts);
        let mut tol = Tolerance::new("{\\Fgdt;j}%%v0.05%%vA", Vector3::new(1.0, 2.0, 0.0));
        tol.text_height = 3.25;
        tol.style_overrides.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::TextColor,
            value: DimensionStyleOverrideValue::Color(AciColor::from_cad_index(5)),
        });
        tol.style_overrides.push(DimensionStyleOverride {
            override_type: DimensionStyleOverrideType::TextStyle,
            value: DimensionStyleOverrideValue::String("TolFont".to_string()),
        });
        doc.add_entity(tol);

        // 8. Fit-point-only Spline save flags (FIT_POINT_CREATION_METHOD + knot_parameterization)
        let mut sp = Spline::from_fit_points(
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(5.0, 8.0, 0.0),
                Vector3::new(10.0, 2.0, 0.0),
            ],
            3,
        );
        sp.knot_parameterization = SplineKnotParameterization::FitSqrtChord;
        assert!(sp.flags.contains(SplineTypeFlags::FIT_POINT_CREATION_METHOD));
        doc.add_entity(sp);

        let bytes = doc.save_to_bytes(is_binary).expect("save round6 part2");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round6 part2");

        let r_tol = reloaded.entities.tolerances().next().expect("tolerance");
        assert!((r_tol.text_height - 3.25).abs() < 1e-6);
        assert!(r_tol.style_overrides.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TextColor
                && o.value == DimensionStyleOverrideValue::Color(AciColor::from_cad_index(5))
        }));
        assert!(r_tol.style_overrides.iter().any(|o| {
            o.override_type == DimensionStyleOverrideType::TextStyle
                && o.value == DimensionStyleOverrideValue::String("TolFont".to_string())
        }));

        let r_sp = reloaded.entities.splines().next().expect("spline");
        assert_eq!(r_sp.creation_method, SplineCreationMethod::FitPoints);
        assert_eq!(r_sp.knot_parameterization, SplineKnotParameterization::FitSqrtChord);
        assert!(r_sp.flags.contains(SplineTypeFlags::FIT_POINT_CREATION_METHOD));
        assert!(r_sp.flags.contains(SplineTypeFlags::FIT_SQRT_CHORD));
    }

    // 6. dxf_encoding DOS_ aliases, WIN125x aliases, and all 12 exact DOS OEM tables
    assert_eq!(resolve_dxf_encoding("WIN1250").name(), "windows-1250");
    assert_eq!(resolve_dxf_encoding("WIN1252").name(), "windows-1252");
    assert_eq!(resolve_dxf_encoding("WIN1258").name(), "windows-1258");
    assert_eq!(resolve_dxf_encoding("DOS_866").name(), "IBM866");
    assert_eq!(resolve_dxf_encoding("DOS_932").name(), "Shift_JIS");
    assert_eq!(resolve_dxf_encoding("DOS_936").name(), "GBK");
    assert_eq!(resolve_dxf_encoding("DOS_949").name(), "EUC-KR");
    assert_eq!(resolve_dxf_encoding("DOS_950").name(), "Big5");
    assert_eq!(decode_with_code_page(&[0x80], "DOS_437"), "\u{00C7}");
    assert_eq!(decode_with_code_page(&[0xD5], "DOS_858"), "\u{20AC}");
    assert_eq!(decode_with_code_page(&[0xA4], "DOS_852"), "\u{0104}");
    let oem_samples: &[(&str, u8, char)] = &[
        ("DOS720", 0x9F, '\u{0627}'),
        ("DOS737", 0x80, '\u{0391}'),
        ("DOS775", 0x80, '\u{0106}'),
        ("DOS855", 0xA1, '\u{0410}'),
        ("DOS857", 0x9E, '\u{015E}'),
        ("DOS860", 0x84, '\u{00E3}'),
        ("DOS861", 0x8B, '\u{00D0}'),
        ("DOS862", 0x80, '\u{05D0}'),
        ("DOS863", 0x84, '\u{00C2}'),
        ("DOS864", 0xB0, '\u{0660}'),
        ("DOS865", 0x9B, '\u{00F8}'),
        ("DOS869", 0xA4, '\u{0391}'),
    ];
    for &(cp, byte, expected) in oem_samples {
        let decoded = decode_with_code_page(&[byte], cp);
        assert_eq!(decoded, expected.to_string(), "decode failed for {cp}");
        let encoded = encode_with_code_page(&decoded, cp, false);
        assert_eq!(encoded, vec![byte], "encode round-trip failed for {cp}");
    }

    // 7. Insert::explode attributes (Text + MText), thickness, metadata, and ByBlock inheritance
    let mut blk = Block::new("ExplodeBlk").expect("blk");
    let mut blk_line = Line::new(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0));
    blk_line.common.color = AciColor::BY_BLOCK;
    blk_line.common.linetype = Linetype::BY_BLOCK_NAME.to_string();
    blk_line.common.lineweight = Lineweight::ByBlock;
    blk_line.common.transparency = Transparency::BY_BLOCK;
    blk_line.common.layer = Layer::DEFAULT_NAME.to_string();
    blk.add_entity(blk_line);

    let mut ins = Insert::with_position("ExplodeBlk", Vector3::new(10.0, 20.0, 0.0));
    ins.common.layer = "InsLayer".to_string();
    ins.common.color = AciColor::from_cad_index(2);
    ins.common.linetype = "DASHED".to_string();
    ins.common.lineweight = Lineweight::W50;
    ins.common.transparency = Transparency::new(30).expect("transparency");

    let mut attr_txt = Attribute::new("TAG1", "Hello");
    attr_txt.position = Vector3::new(11.0, 22.0, 0.0);
    attr_txt.thickness = 2.25;
    attr_txt.layer = "AttrLayer".to_string();
    attr_txt.color = AciColor::BY_BLOCK;
    attr_txt.linetype = Linetype::BY_BLOCK_NAME.to_string();
    attr_txt.lineweight = Lineweight::ByBlock;
    attr_txt.transparency = Transparency::BY_BLOCK;
    let mut xd = XData::new("APP_ATTR");
    xd.x_data_record
        .push(XDataRecord::new(XDataCode::String, XDataValue::String("keep".to_string())));
    attr_txt.object.add_xdata(xd);
    ins.attributes.push(attr_txt);

    let mut attr_mt = Attribute::new("TAG2", "Line1\\PLine2");
    attr_mt.color = AciColor::BY_BLOCK;
    attr_mt.mtext = Some(AttributeMText::from_stored_fields(
        "Line1\\PLine2",
        Vector3::new(12.0, 24.0, 0.0),
        2.5,
    ));
    ins.attributes.push(attr_mt);

    let exploded = ins.explode(&blk);
    assert_eq!(exploded.len(), 3, "expected 1 block line + 1 Text + 1 MText");
    match &exploded[0] {
        EntityObject::Line(l) => {
            assert_eq!(l.common.layer, "InsLayer");
            assert_eq!(l.common.color, AciColor::from_cad_index(2));
            assert_eq!(l.common.linetype, "DASHED");
            assert_eq!(l.common.lineweight, Lineweight::W50);
            assert_eq!(l.common.transparency.value(), 30);
        }
        other => panic!("expected Line, got {other:?}"),
    }
    match &exploded[1] {
        EntityObject::Text(t) => {
            assert_eq!(t.value, "Hello");
            assert!((t.thickness - 2.25).abs() < 1e-9);
            assert_eq!(t.common.layer, "AttrLayer");
            assert_eq!(t.common.color, AciColor::from_cad_index(2));
            assert_eq!(t.common.linetype, "DASHED");
            assert_eq!(t.common.lineweight, Lineweight::W50);
            assert_eq!(t.common.transparency.value(), 30);
            assert!(t.common.object.x_data.contains_key("APP_ATTR"));
        }
        other => panic!("expected Text, got {other:?}"),
    }
    match &exploded[2] {
        EntityObject::MText(mt) => {
            assert_eq!(mt.value, "Line1\\PLine2");
            assert_eq!(mt.common.color, AciColor::from_cad_index(2));
        }
        other => panic!("expected MText, got {other:?}"),
    }
}

#[test]
fn round6_text_dim_dict_typed_objects_and_track_d_leftovers() {
    use netdxf::io::CodeValue;
    use netdxf::objects::{
        DxfCellStyleMap, DxfFieldList, DxfLayerFilter, DxfMaterial, DxfObjectPtr, DxfScale,
        DxfTableContent, DxfTableGeometry, DxfVisualStyle,
    };
    use netdxf::Matrix3;

    // 9 & 10 & 11 & 13b & 13c: raw DXF covering empty style, Aligned rotation, DIMDSEP=0,
    // deferred IMAGEDEF/PDFDEFINITION stem collision, private 100 subclass isolation, and out-of-order MLineStyle
    let raw_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$TEXTSTYLE\n7\nHeaderStyle\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nSTYLE\n70\n1\n",
        "0\nSTYLE\n5\n20\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n2\nHeaderStyle\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n",
        "0\nENDTAB\n",
        "0\nTABLE\n2\nDIMSTYLE\n70\n1\n",
        "0\nDIMSTYLE\n105\n21\n100\nAcDbSymbolTableRecord\n100\nAcDbDimStyleTableRecord\n2\nZeroSep\n278\n0\n",
        "0\nENDTAB\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\n30\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\nB_TXT\n70\n2\n10\n0\n20\n0\n30\n0\n",
        "0\nATTDEF\n5\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n10\n0.0\n20\n0.0\n30\n0.0\n40\n2.5\n1\nDEF\n7\n\n72\n3\n11\n0.0\n21\n10.0\n31\n0.0\n100\nAcDbAttributeDefinition\n3\nP\n2\nT_ALIGN\n70\n0\n",
        "0\nENDBLK\n5\n32\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nTEXT\n5\n40\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n10\n0.0\n20\n0.0\n30\n0.0\n40\n2.5\n1\nAlignMe\n7\n\n72\n3\n11\n10.0\n21\n10.0\n31\n0.0\n100\nAcDbText\n73\n0\n100\nMyPrivateTextSub\n10\n999.0\n1\nCORRUPT\n1001\nKEEP_APP\n1000\nTRAILING_OK\n",
        "0\nINSERT\n5\n41\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockReference\n66\n1\n2\nB_TXT\n10\n0\n20\n0\n30\n0\n",
        "0\nATTRIB\n5\n42\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n10\n0.0\n20\n0.0\n30\n0.0\n40\n2.5\n1\nVAL\n7\n\n72\n5\n11\n0.0\n21\n5.0\n31\n0.0\n100\nAcDbAttribute\n2\nT_ALIGN\n70\n0\n",
        "0\nSEQEND\n5\n43\n100\nAcDbEntity\n8\n0\n",
        "0\nLINE\n5\n44\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n10\n1.0\n20\n2.0\n30\n0.0\n11\n3.0\n21\n4.0\n31\n0.0\n100\nMyPrivateLineExt\n10\n999.0\n62\n1\n1001\nKEEP_LINE\n1000\nOK\n",
        "0\nARC\n5\n45\n100\nAcDbEntity\n8\n0\n100\nAcDbCircle\n10\n5.0\n20\n6.0\n30\n0.0\n40\n3.0\n100\nAcDbArc\n50\n10.0\n51\n90.0\n100\nMyPrivateArcExt\n40\n999.0\n50\n270.0\n1001\nKEEP_ARC\n1000\nOK\n",
        "0\nDIMENSION\n5\n46\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n2\n*D1\n10\n10.0\n20\n5.0\n30\n0.0\n70\n32\n3\nZeroSep\n100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n10.0\n24\n0.0\n34\n0.0\n100\nMyPrivateDimExt\n14\n999.0\n1001\nACAD\n1000\nDSTYLE\n1002\n{\n1070\n278\n1070\n0\n1002\n}\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nIMAGEDEF\n5\nA1\n100\nAcDbRasterImageDef\n1\ndir1/shared.png\n10\n100.0\n20\n100.0\n11\n1.0\n21\n1.0\n280\n1\n281\n0\n",
        "0\nIMAGEDEF\n5\nA2\n100\nAcDbRasterImageDef\n1\ndir2/shared.png\n10\n200.0\n20\n200.0\n11\n1.0\n21\n1.0\n280\n1\n281\n0\n",
        "0\nPDFDEFINITION\n5\nA3\n100\nAcDbUnderlayDefinition\n1\nfolder1/sheet.pdf\n2\nPage1\n",
        "0\nPDFDEFINITION\n5\nA4\n100\nAcDbUnderlayDefinition\n1\nfolder2/sheet.pdf\n2\nPage2\n",
        "0\nDICTIONARY\n5\nC\n100\nAcDbDictionary\n3\nACAD_IMAGE_DICT\n350\nD1\n3\nACAD_PDFDEFINITIONS\n350\nD2\n",
        "0\nDICTIONARY\n5\nD1\n330\nC\n100\nAcDbDictionary\n3\nIMG_ONE\n350\nA1\n3\nIMG_TWO\n350\nA2\n",
        "0\nDICTIONARY\n5\nD2\n330\nC\n100\nAcDbDictionary\n3\nPDF_ONE\n350\nA3\n3\nPDF_TWO\n350\nA4\n",
        "0\nMLINESTYLE\n5\nD3\n100\nAcDbMlineStyle\n2\nOutOfOrderML\n70\n0\n3\n\n62\n256\n51\n90.0\n52\n90.0\n71\n2\n62\n1\n420\n16711680\n6\nDASHED\n49\n0.5\n62\n3\n6\nCENTER\n49\n-0.5\n",
        "0\nENDSEC\n0\nEOF\n",
    );

    let loaded = DxfDocument::load_from_bytes(raw_dxf.as_bytes()).expect("load raw_dxf");
    assert_eq!(loaded.dimension_styles.get("ZeroSep").unwrap().decimal_separator, '.');

    let txt = loaded.entities.texts().next().expect("text");
    assert_eq!(txt.style, "HeaderStyle");
    assert_eq!(txt.value, "AlignMe", "private subclass must not overwrite text value");
    assert!((txt.rotation - 45.0).abs() < 1e-6, "Aligned text rotation must be derived from 11/21");
    assert!(txt.common.object.x_data.contains_key("KEEP_APP"));

    let attdef = loaded.blocks.get("B_TXT").unwrap().attribute_definitions.get("T_ALIGN").unwrap();
    assert_eq!(attdef.style, "HeaderStyle");
    assert!((attdef.rotation - 90.0).abs() < 1e-6);

    let ins = loaded.entities.inserts().next().expect("insert");
    assert_eq!(ins.attributes[0].style, "HeaderStyle");
    assert!((ins.attributes[0].rotation - 90.0).abs() < 1e-6);

    let line = loaded.entities.lines().next().expect("line");
    assert!((line.start_point.x - 1.0).abs() < 1e-9);
    assert!(line.common.object.x_data.contains_key("KEEP_LINE"));

    let arc = loaded.entities.arcs().next().expect("arc");
    assert!((arc.radius - 3.0).abs() < 1e-9);
    assert!((arc.start_angle - 10.0).abs() < 1e-9);
    assert!(arc.common.object.x_data.contains_key("KEEP_ARC"));

    let dim = loaded.entities.dimensions().next().expect("dim");
    assert!((dim.second_reference_point.x - 10.0).abs() < 1e-9);
    assert!(dim.style_overrides_list.iter().any(|o| {
        o.override_type == DimensionStyleOverrideType::DecimalSeparator
            && o.value == DimensionStyleOverrideValue::Char('.')
    }));

    // Deferred stem-collision check
    assert_eq!(loaded.image_definitions.get("IMG_ONE").unwrap().file, "dir1/shared.png");
    assert_eq!(loaded.image_definitions.get("IMG_TWO").unwrap().file, "dir2/shared.png");
    assert_eq!(loaded.underlay_pdf_definitions.get("PDF_ONE").unwrap().file, "folder1/sheet.pdf");
    assert_eq!(loaded.underlay_pdf_definitions.get("PDF_TWO").unwrap().file, "folder2/sheet.pdf");

    // Out-of-order MLineStyle elements
    let ms = loaded.mline_styles.get("OutOfOrderML").expect("OutOfOrderML");
    assert_eq!(ms.elements.len(), 2);
    assert!((ms.elements[0].offset - 0.5).abs() < 1e-9);
    assert!(ms.elements[0].color.use_true_color);
    assert_eq!(ms.elements[0].color.r, 255);
    assert_eq!(ms.elements[0].linetype, "DASHED");
    assert!((ms.elements[1].offset - (-0.5)).abs() < 1e-9);
    assert_eq!(ms.elements[1].color.index, 3);
    assert_eq!(ms.elements[1].linetype, "CENTER");

    // 10b. DIMADEC = -1 falls back to style.length_precision
    let mut ang_style = DimensionStyle::default_style();
    ang_style.angular_precision = -1;
    ang_style.length_precision = 3;
    let mut ang_dim = Dimension::linear(Vector2::ZERO, Vector2::new(10.0, 0.0), 5.0, 0.0);
    ang_dim.dimension_type = DimensionType::Angular3Point;
    ang_dim.measurement = 45.125;
    let ang_blk = DimensionBlock::build(&ang_dim, &ang_style, "*D_ANG");
    let ang_text = ang_blk
        .entities
        .iter()
        .find_map(|e| match e {
            EntityObject::MText(m) => Some(m.value.as_str()),
            EntityObject::Text(t) => Some(t.value.as_str()),
            _ => None,
        })
        .expect("angular dim text");
    assert_eq!(ang_text, "45.125°", "DIMADEC=-1 must fall back to length_precision=3");

    // 13a. Leader::transform_by OCS + block_offset/annotation_offset + zero-hdir fallback
    let mut ldr = Leader::new(vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0)]);
    ldr.elevation = 2.0;
    ldr.block_offset = Vector3::new(1.0, 0.0, 0.0);
    ldr.annotation_offset = Vector3::new(0.0, 2.0, 0.0);
    let rot_z90 = Matrix3::rotation_z(std::f64::consts::FRAC_PI_2);
    ldr.transform_by(rot_z90, Vector3::new(5.0, 0.0, 3.0));
    assert!((ldr.vertexes[1].x - 5.0).abs() < 1e-6);
    assert!((ldr.vertexes[1].y - 10.0).abs() < 1e-6);
    assert!((ldr.elevation - 5.0).abs() < 1e-6);
    assert!((ldr.block_offset.y - 1.0).abs() < 1e-6);
    assert!((ldr.annotation_offset.x - (-2.0)).abs() < 1e-6);

    // 12. Typed database objects (all 9 variants) + zero-hdir Leader round-trip in ASCII & Binary
    for is_binary in [false, true] {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let root_h = doc.object_database.root_handle().to_string();

        let mut zero_ldr = Leader::new(vec![Vector2::ZERO, Vector2::new(5.0, 5.0)]);
        zero_ldr.horizontal_direction = Vector3::ZERO;
        zero_ldr.direction = Vector2::ZERO;
        doc.add_entity(zero_ldr);

        let lf = DxfLayerFilter {
            layer_names: vec!["LayerA".to_string(), "LayerB".to_string()],
            extra_tags: vec![IoDxfTag::new(90, CodeValue::Int32(7))],
            ..Default::default()
        };
        doc.object_database
            .register(DxfDatabaseObjectPayload::LayerFilter(lf), Some(&root_h), Some("9101"))
            .expect("reg lf");

        let mut op = DxfObjectPtr::new();
        op.extra_tags.push(IoDxfTag::string(100, "CAseDLPNTableRecord"));
        op.extra_tags.push(IoDxfTag::new(1, CodeValue::String("PTR_DATA".to_string())));
        doc.object_database
            .register(DxfDatabaseObjectPayload::ObjectPtr(op), Some(&root_h), Some("9102"))
            .expect("reg op");

        let mut csm = DxfCellStyleMap::new();
        csm.cell_style_count = 3;
        csm.extra_tags.push(IoDxfTag::string(300, "TitleStyle"));
        doc.object_database
            .register(DxfDatabaseObjectPayload::CellStyleMap(csm), Some(&root_h), Some("9103"))
            .expect("reg csm");

        let mut tc = DxfTableContent::new("BOM", "Bill of Materials");
        tc.table_style_handle = Some("1A".to_string());
        tc.extra_tags.push(IoDxfTag::string(100, "AcDbLinkedTableData"));
        tc.extra_tags.push(IoDxfTag::new(90, CodeValue::Int32(4)));
        doc.object_database
            .register(DxfDatabaseObjectPayload::TableContent(tc), Some(&root_h), Some("9104"))
            .expect("reg tc");

        let mut tg = DxfTableGeometry::new(2, 3, 6);
        tg.extra_tags.push(IoDxfTag::new(40, CodeValue::Double(12.5)));
        doc.object_database
            .register(DxfDatabaseObjectPayload::TableGeometry(tg), Some(&root_h), Some("9105"))
            .expect("reg tg");

        let mut fl = DxfFieldList::new();
        fl.flags = 1;
        fl.field_handles = vec!["F1".to_string(), "F2".to_string()];
        doc.object_database
            .register(DxfDatabaseObjectPayload::FieldList(fl), Some(&root_h), Some("9106"))
            .expect("reg fl");

        let mut sc = DxfScale::new("1:50", 1.0, 50.0);
        sc.is_unit_scale = true;
        doc.object_database
            .register(DxfDatabaseObjectPayload::Scale(sc), Some(&root_h), Some("9107"))
            .expect("reg sc");

        let mut mat = DxfMaterial::new("BrushedSteel");
        mat.description = "Metallic finish".to_string();
        mat.diffuse_color_factor = Some(0.85);
        mat.opacity_percent = Some(1.0);
        mat.extra_tags.push(IoDxfTag::new(43, CodeValue::Double(0.4)));
        doc.object_database
            .register(DxfDatabaseObjectPayload::Material(mat), Some(&root_h), Some("9108"))
            .expect("reg mat");

        let mut vs = DxfVisualStyle::new("ConceptualCustom");
        vs.style_type = 4;
        vs.face_lighting_model = Some(2);
        vs.face_opacity = Some(0.75);
        vs.is_internal_only = true;
        doc.object_database
            .register(DxfDatabaseObjectPayload::VisualStyle(vs), Some(&root_h), Some("9109"))
            .expect("reg vs");

        let bytes = doc.save_to_bytes(is_binary).expect("save round6 typed objects");
        let reloaded = DxfDocument::load_from_bytes(&bytes).expect("reload round6 typed objects");

        let r_ldr = reloaded.entities.leaders().next().expect("leader");
        assert!(r_ldr.horizontal_direction.modulus() > 0.5, "zero-hdir must fall back to unit vector");

        match &reloaded.object_database.get("9101").expect("9101").payload {
            DxfDatabaseObjectPayload::LayerFilter(v) => {
                assert_eq!(v.layer_names, vec!["LayerA", "LayerB"]);
                assert_eq!(v.extra_tags.len(), 1);
            }
            other => panic!("expected LayerFilter, got {other:?}"),
        }
        match &reloaded.object_database.get("9102").expect("9102").payload {
            DxfDatabaseObjectPayload::ObjectPtr(v) => {
                assert!(v.extra_tags.iter().any(|t| t.value.as_str() == "PTR_DATA"));
            }
            other => panic!("expected ObjectPtr, got {other:?}"),
        }
        match &reloaded.object_database.get("9103").expect("9103").payload {
            DxfDatabaseObjectPayload::CellStyleMap(v) => {
                assert_eq!(v.cell_style_count, 3);
                assert!(v.extra_tags.iter().any(|t| t.value.as_str() == "TitleStyle"));
            }
            other => panic!("expected CellStyleMap, got {other:?}"),
        }
        match &reloaded.object_database.get("9104").expect("9104").payload {
            DxfDatabaseObjectPayload::TableContent(v) => {
                assert_eq!(v.name, "BOM");
                assert_eq!(v.description, "Bill of Materials");
                assert_eq!(v.table_style_handle.as_deref(), Some("1A"));
                assert!(v.extra_tags.iter().any(|t| t.code == 90 && t.value.as_i32() == 4));
            }
            other => panic!("expected TableContent, got {other:?}"),
        }
        match &reloaded.object_database.get("9105").expect("9105").payload {
            DxfDatabaseObjectPayload::TableGeometry(v) => {
                assert_eq!((v.num_rows, v.num_columns, v.num_cells), (2, 3, 6));
                assert!(v.extra_tags.iter().any(|t| t.code == 40 && (t.value.as_f64() - 12.5).abs() < 1e-6));
            }
            other => panic!("expected TableGeometry, got {other:?}"),
        }
        match &reloaded.object_database.get("9106").expect("9106").payload {
            DxfDatabaseObjectPayload::FieldList(v) => {
                assert_eq!(v.flags, 1);
                assert_eq!(v.field_handles, vec!["F1", "F2"]);
            }
            other => panic!("expected FieldList, got {other:?}"),
        }
        match &reloaded.object_database.get("9107").expect("9107").payload {
            DxfDatabaseObjectPayload::Scale(v) => {
                assert_eq!(v.name, "1:50");
                assert!((v.paper_units - 1.0).abs() < 1e-9);
                assert!((v.drawing_units - 50.0).abs() < 1e-9);
                assert!(v.is_unit_scale);
            }
            other => panic!("expected Scale, got {other:?}"),
        }
        match &reloaded.object_database.get("9108").expect("9108").payload {
            DxfDatabaseObjectPayload::Material(v) => {
                assert_eq!(v.name, "BrushedSteel");
                assert_eq!(v.description, "Metallic finish");
                assert!((v.diffuse_color_factor.unwrap() - 0.85).abs() < 1e-9);
                assert!((v.opacity_percent.unwrap() - 1.0).abs() < 1e-9);
                assert!(v.extra_tags.iter().any(|t| t.code == 43 && (t.value.as_f64() - 0.4).abs() < 1e-6));
            }
            other => panic!("expected Material, got {other:?}"),
        }
        match &reloaded.object_database.get("9109").expect("9109").payload {
            DxfDatabaseObjectPayload::VisualStyle(v) => {
                assert_eq!(v.description, "ConceptualCustom");
                assert_eq!(v.style_type, 4);
                assert_eq!(v.face_lighting_model, Some(2));
                assert!((v.face_opacity.unwrap() - 0.75).abs() < 1e-9);
                assert!(v.is_internal_only);
            }
            other => panic!("expected VisualStyle, got {other:?}"),
        }
    }
}

#[test]
fn round7_r12_block_skip_capacity_guards_and_handle_cleanup() {
    // 1. R12 block with unsupported entity must skip its body and read subsequent entities
    let r12_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\nBLK_SKIP\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n",
        "0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n",
        "0\nUNSUPPORTED_CUSTOM_ENT\n8\n0\n10\n1.0\n20\n2.0\n1\nSKIP_ME\n",
        "0\nCIRCLE\n8\n0\n10\n3.0\n20\n4.0\n30\n0.0\n40\n2.0\n",
        "0\nENDBLK\n8\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n",
    );
    let r12_doc = DxfDocument::load_from_bytes(r12_dxf.as_bytes()).expect("load r12 block");
    let blk = r12_doc.blocks.get("BLK_SKIP").expect("BLK_SKIP");
    assert_eq!(
        blk.entities.len(),
        2,
        "entities after unsupported R12 block entity must not be dropped"
    );

    // 2. Untrusted MESH huge face vertex count must not OOM
    let malicious_mesh_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nMESH\n5\n201\n100\nAcDbEntity\n8\n0\n100\nAcDbSubDMesh\n",
        "71\n2\n72\n0\n91\n0\n92\n3\n",
        "10\n0.0\n20\n0.0\n30\n0.0\n10\n1.0\n20\n0.0\n30\n0.0\n10\n0.0\n20\n1.0\n30\n0.0\n",
        "93\n4\n90\n2147483647\n90\n3\n90\n0\n90\n1\n90\n2\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let mesh_doc =
        DxfDocument::load_from_bytes(malicious_mesh_dxf.as_bytes()).expect("load malicious mesh");
    let mesh = mesh_doc.entities.meshes().next().expect("mesh");
    assert_eq!(mesh.vertexes.len(), 3);
    assert_eq!(mesh.faces.len(), 1);
    assert_eq!(mesh.faces[0], vec![0, 1, 2]);

    // 2 & 15. MINSERT 32767x32767 safety + paper-space propagation & handle clearing
    let mut blk_ins = Block::new_unchecked("TINY", false);
    let mut blk_line = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    blk_line.common.object.handle = Some("ABC1".to_string());
    blk_ins.add_entity(blk_line);
    let mut ins_small = Insert::new("TINY");
    ins_small.common.is_paper_space = true;
    ins_small.row_count = 2;
    ins_small.column_count = 2;
    let exploded_small = ins_small.explode(&blk_ins);
    assert_eq!(exploded_small.len(), 4);
    for e in &exploded_small {
        assert!(e.common().is_paper_space, "Insert::explode must propagate is_paper_space");
        assert_eq!(e.common().object.handle, None, "Insert::explode must clear cloned handles");
    }
    let mut ins_huge = Insert::new("TINY");
    ins_huge.row_count = i16::MAX;
    ins_huge.column_count = i16::MAX;
    let empty_blk = Block::new_unchecked("EMPTY", false);
    assert!(ins_huge.explode(&empty_blk).is_empty());

    // 3. Fallback handle collision ("D", "1A", "17") & deleted collection cleanup
    let mut doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    let mut l1 = Line::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    l1.common.object.handle = Some("D".to_string());
    let mut l2 = Line::new(Vector3::ZERO, Vector3::new(0.0, 1.0, 0.0));
    l2.common.object.handle = Some("1A".to_string());
    let mut l3 = Line::new(Vector3::ZERO, Vector3::new(0.0, 0.0, 1.0));
    l3.common.object.handle = Some("17".to_string());
    doc.add_entity(l1);
    doc.add_entity(l2);
    doc.add_entity(l3);
    let grp = netdxf::objects::Group::new("TempGrp").expect("group");
    doc.groups.add(grp);
    let idef = ImageDefinition::new("TempImg", "temp.png", 10, 10).expect("idef");
    doc.image_definitions.add(idef);

    let saved1 = doc.save_to_bytes(false).expect("save collision doc");
    let mut reloaded1 = DxfDocument::load_from_bytes(&saved1).expect("reload collision doc");
    assert_ne!(
        reloaded1.object_database.root_entry_handle("ACAD_GROUP"),
        Some("D"),
        "ACAD_GROUP must not collide with existing handle D"
    );
    assert_ne!(
        reloaded1.object_database.root_entry_handle("ACAD_LAYOUT"),
        Some("1A"),
        "ACAD_LAYOUT must not collide with existing handle 1A"
    );
    assert_ne!(
        reloaded1.object_database.root_entry_handle("ACAD_MLINESTYLE"),
        Some("17"),
        "ACAD_MLINESTYLE must not collide with existing handle 17"
    );

    // Delete group and all image definitions -> save -> must not emit dangling entries
    reloaded1.groups.remove("TempGrp").expect("remove TempGrp");
    reloaded1.image_definitions.remove("TempImg").expect("remove TempImg");
    let saved2 = reloaded1.save_to_bytes(false).expect("save cleaned doc");
    let reloaded2 = DxfDocument::load_from_bytes(&saved2).expect("reload cleaned doc");
    assert!(reloaded2.groups.get("TempGrp").is_none());
    let grp_dict_h = reloaded2.object_database.root_entry_handle("ACAD_GROUP").expect("ACAD_GROUP");
    if let DxfDatabaseObjectPayload::Dictionary(d) =
        &reloaded2.object_database.get(grp_dict_h).expect("grp dict").payload
    {
        assert!(
            !d.entries.iter().any(|e| e.name.eq_ignore_ascii_case("TempGrp")),
            "deleted group must not leave dangling ACAD_GROUP entry"
        );
    }
    assert_eq!(
        reloaded2.object_database.root_entry_handle("ACAD_IMAGE_DICT"),
        None,
        "emptied image_definitions must omit ACAD_IMAGE_DICT from root dictionary"
    );
}

#[test]
fn round7_deferred_styles_spline_fit_clone_and_subclasses() {
    use netdxf::objects::{
        DxfFieldList, DxfGeoData, DxfMLeaderStyle, DxfStoredSunStudy, DxfSun, DxfTableContent,
        DxfTableStyle,
    };
    use netdxf::Matrix3;
    use std::collections::HashMap;

    // 4. Deferred MLEADERSTYLE & TABLESTYLE with shared "Standard" description + unrelated dict hijack attempt
    let deferred_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nMLEADERSTYLE\n5\n501\n100\nAcDbMLeaderStyle\n300\nStandard\n45\n2.5\n",
        "0\nMLEADERSTYLE\n5\n502\n100\nAcDbMLeaderStyle\n300\nStandard\n45\n5.0\n",
        "0\nTABLESTYLE\n5\n601\n100\nAcDbTableStyle\n3\nStandard\n40\n1.0\n",
        "0\nTABLESTYLE\n5\n602\n100\nAcDbTableStyle\n3\nStandard\n40\n2.0\n",
        "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n",
        "3\nACAD_MLEADERSTYLE\n350\n500\n3\nACAD_TABLESTYLE\n350\n600\n3\nUNRELATED_DICT\n350\n700\n",
        "0\nDICTIONARY\n5\n500\n330\nC\n100\nAcDbDictionary\n3\nStandard\n350\n501\n3\nCustomML\n350\n502\n",
        "0\nDICTIONARY\n5\n600\n330\nC\n100\nAcDbDictionary\n3\nStandard\n350\n601\n3\nCustomTbl\n350\n602\n",
        "0\nDICTIONARY\n5\n700\n330\nC\n100\nAcDbDictionary\n3\nHIJACKED_ML\n350\n502\n3\nHIJACKED_TBL\n350\n602\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let d_doc = DxfDocument::load_from_bytes(deferred_dxf.as_bytes()).expect("load deferred");
    assert!((d_doc.mleader_styles.get("Standard").expect("Standard ML").text_height - 2.5).abs() < 1e-6);
    assert!((d_doc.mleader_styles.get("CustomML").expect("CustomML").text_height - 5.0).abs() < 1e-6);
    assert!(d_doc.mleader_styles.get("HIJACKED_ML").is_none());
    assert!((d_doc.table_styles.get("Standard").expect("Standard Tbl").horizontal_cell_margin - 1.0).abs() < 1e-6);
    assert!((d_doc.table_styles.get("CustomTbl").expect("CustomTbl").horizontal_cell_margin - 2.0).abs() < 1e-6);
    assert!(d_doc.table_styles.get("HIJACKED_TBL").is_none());

    // 5. SPLINE_FIT fitted-only (bit 8) PolygonMesh & Polyline3D round-trip + unflagged preservation
    let fit_only_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nPOLYLINE\n5\n301\n100\nAcDbEntity\n8\n0\n100\nAcDbPolygonMesh\n66\n1\n70\n20\n71\n2\n72\n2\n73\n2\n74\n2\n75\n5\n",
        "0\nVERTEX\n5\n302\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDbPolygonMeshVertex\n10\n0\n20\n0\n30\n0\n70\n72\n",
        "0\nVERTEX\n5\n303\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDbPolygonMeshVertex\n10\n1\n20\n0\n30\n0\n70\n72\n",
        "0\nVERTEX\n5\n304\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDbPolygonMeshVertex\n10\n0\n20\n1\n30\n0\n70\n72\n",
        "0\nVERTEX\n5\n305\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDbPolygonMeshVertex\n10\n1\n20\n1\n30\n0\n70\n72\n",
        "0\nSEQEND\n5\n306\n100\nAcDbEntity\n8\n0\n",
        "0\nPOLYLINE\n5\n310\n100\nAcDbEntity\n8\n0\n100\nAcDb3dPolyline\n66\n1\n70\n12\n75\n6\n",
        "0\nVERTEX\n5\n311\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDb3dPolylineVertex\n10\n0\n20\n0\n30\n0\n70\n40\n",
        "0\nVERTEX\n5\n312\n100\nAcDbEntity\n8\n0\n100\nAcDbVertex\n100\nAcDb3dPolylineVertex\n10\n5\n20\n5\n30\n1\n70\n40\n",
        "0\nSEQEND\n5\n313\n100\nAcDbEntity\n8\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let mut fit_doc = DxfDocument::load_from_bytes(fit_only_dxf.as_bytes()).expect("load fit-only");
    let fpm = fit_doc.entities.polygon_meshes().next().expect("fpm");
    assert!(fpm.vertexes.is_empty());
    assert_eq!(fpm.spline_fit_vertexes.len(), 4);
    assert_eq!(fpm.explode().len(), 1);
    assert!(fpm.bounding_rectangle().is_some());
    let fpl = fit_doc.entities.polylines3d().next().expect("fpl");
    assert!(fpl.vertexes.is_empty());
    assert_eq!(fpl.spline_fit_vertexes.len(), 2);
    assert_eq!(fpl.explode().len(), 1);
    assert!(fpl.bounding_rectangle().is_some());
    let fit_rt_bytes = fit_doc.save_to_bytes(false).expect("resave fit-only");
    let fit_rt = DxfDocument::load_from_bytes(&fit_rt_bytes).expect("reload fit-only");
    assert!(fit_rt.entities.polygon_meshes().next().unwrap().vertexes.is_empty());
    assert_eq!(fit_rt.entities.polygon_meshes().next().unwrap().spline_fit_vertexes.len(), 4);
    assert!(fit_rt.entities.polylines3d().next().unwrap().vertexes.is_empty());
    assert_eq!(fit_rt.entities.polylines3d().next().unwrap().spline_fit_vertexes.len(), 2);

    // 6. clone_subtree Opaque/TableContent/FieldList handle remap + DB-only TableStyle/MLeaderStyle/GeoData/Sun/SunStudy
    let mut db_doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    let root_h = db_doc.object_database.root_handle().to_string();
    let sub_h = db_doc
        .object_database
        .register(DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()), Some(&root_h), Some("8100"))
        .expect("reg sub");
    db_doc
        .object_database
        .add_dictionary_entry(&root_h, "ORIG_SUB", &sub_h, true)
        .expect("orig_sub");
    let opaque = DxfOpaqueObject::new(
        "MY_CUSTOM_OBJ",
        vec![
            IoDxfTag::string(5, "8101"),
            IoDxfTag::string(330, "8100"),
            IoDxfTag::string(100, "AcDbCustom"),
            IoDxfTag::string(340, "8100"),
        ],
    );
    db_doc
        .object_database
        .register(DxfDatabaseObjectPayload::Opaque(opaque), Some(&sub_h), Some("8101"))
        .expect("reg opaque");
    let mut tc_obj = DxfTableContent::new("T", "D");
    tc_obj.table_style_handle = Some("8101".to_string());
    db_doc
        .object_database
        .register(DxfDatabaseObjectPayload::TableContent(tc_obj), Some(&sub_h), Some("8102"))
        .expect("reg tc");
    let mut fl_obj = DxfFieldList::new();
    fl_obj.field_handles.push("8101".to_string());
    db_doc
        .object_database
        .register(DxfDatabaseObjectPayload::FieldList(fl_obj), Some(&sub_h), Some("8103"))
        .expect("reg fl");
    db_doc.object_database.add_dictionary_entry(&sub_h, "OP", "8101", true).expect("op");
    db_doc.object_database.add_dictionary_entry(&sub_h, "TC", "8102", true).expect("tc");
    db_doc.object_database.add_dictionary_entry(&sub_h, "FL", "8103", true).expect("fl");
    let cloned_sub = db_doc
        .object_database
        .clone_subtree(&sub_h, &root_h, "CLONED_SUB", &HashMap::new())
        .expect("clone_subtree");
    let cloned_dict = match &db_doc.object_database.get(&cloned_sub).unwrap().payload {
        DxfDatabaseObjectPayload::Dictionary(d) => d.clone(),
        other => panic!("expected dict, got {other:?}"),
    };
    let cloned_op_h = cloned_dict.try_get_value("OP").unwrap().to_string();
    let cloned_tc_h = cloned_dict.try_get_value("TC").unwrap().to_string();
    let cloned_fl_h = cloned_dict.try_get_value("FL").unwrap().to_string();
    assert_ne!(cloned_op_h, "8101");
    if let DxfDatabaseObjectPayload::Opaque(op) = &db_doc.object_database.get(&cloned_op_h).unwrap().payload {
        assert_eq!(op.object.handle.as_deref(), Some(cloned_op_h.as_str()));
        assert_eq!(op.tags[0].value.as_str(), cloned_op_h.as_str());
        assert_eq!(op.tags[1].value.as_str(), cloned_sub.as_str());
        assert_eq!(op.tags[3].value.as_str(), cloned_sub.as_str());
    }
    if let DxfDatabaseObjectPayload::TableContent(tc) = &db_doc.object_database.get(&cloned_tc_h).unwrap().payload {
        assert_eq!(tc.table_style_handle.as_deref(), Some(cloned_op_h.as_str()));
    }
    if let DxfDatabaseObjectPayload::FieldList(fl) = &db_doc.object_database.get(&cloned_fl_h).unwrap().payload {
        assert_eq!(fl.field_handles, vec![cloned_op_h.clone()]);
    }
    // DB-only TableStyle/MLeaderStyle/GeoData/Sun/SunStudy emission
    let db_ts = DxfTableStyle::new("DbOnlyTS").expect("db ts");
    let db_mls = DxfMLeaderStyle::new("DbOnlyMLS").expect("db mls");
    db_doc.object_database.register(DxfDatabaseObjectPayload::TableStyle(db_ts), Some(&root_h), Some("8201")).expect("ts");
    db_doc.object_database.register(DxfDatabaseObjectPayload::MLeaderStyle(db_mls), Some(&root_h), Some("8202")).expect("mls");
    db_doc.object_database.register(DxfDatabaseObjectPayload::GeoData(DxfGeoData::default()), Some(&root_h), Some("8203")).expect("geo");
    db_doc.object_database.register(DxfDatabaseObjectPayload::Sun(DxfSun::default()), Some(&root_h), Some("8204")).expect("sun");
    db_doc.object_database.register(DxfDatabaseObjectPayload::SunStudy(DxfStoredSunStudy::default()), Some(&root_h), Some("8205")).expect("ss");
    let db_ascii = String::from_utf8(db_doc.save_to_bytes(false).expect("save db-only")).expect("utf8");
    assert!(db_ascii.contains("8201"));
    assert!(db_ascii.contains("8202"));
    assert!(db_ascii.contains("8203"));
    assert!(db_ascii.contains("8204"));
    assert!(db_ascii.contains("8205"));

    // 7. AcDbRadialDimensionLarge & AcDbAngularDimension subclasses
    let dim_sub_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nDIMENSION\n5\n401\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n2\n*D10\n",
        "10\n1.0\n20\n2.0\n30\n0.0\n70\n36\n100\nAcDbRadialDimensionLarge\n13\n10.0\n23\n20.0\n33\n0.0\n40\n5.5\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let dim_doc = DxfDocument::load_from_bytes(dim_sub_dxf.as_bytes()).expect("load radial large");
    let dim_ent = dim_doc.entities.dimensions().next().expect("dim");
    assert!((dim_ent.first_reference_point.x - 10.0).abs() < 1e-6);
    assert!((dim_ent.leader_length - 5.5).abs() < 1e-6);

    // 8. TABLECONTENT & FIELDLIST with foreign subclasses round-trip cleanly
    let sub_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n",
        "0\nTABLECONTENT\n5\n701\n330\nC\n100\nAcDbLinkedData\n1\nTCName\n300\nTCDesc\n",
        "100\nAcDbTableContent\n340\n1A\n90\n7\n100\nAcDbForeignSub\n340\n99\n1\nKeepForeign\n",
        "0\nFIELDLIST\n5\n702\n330\nC\n100\nAcDbIdSet\n90\n1\n330\nF1\n",
        "100\nAcDbFieldList\n100\nAcDbForeignFL\n330\nF99\n90\n42\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let mut sub_doc = DxfDocument::load_from_bytes(sub_dxf.as_bytes()).expect("load sub_dxf");
    let sub_rt_bytes = sub_doc.save_to_bytes(false).expect("resave sub_dxf");
    let sub_rt = DxfDocument::load_from_bytes(&sub_rt_bytes).expect("reload sub_dxf");
    if let DxfDatabaseObjectPayload::TableContent(tc) = &sub_rt.object_database.get("701").unwrap().payload {
        assert_eq!(tc.table_style_handle.as_deref(), Some("1A"));
        assert!(tc.extra_tags.iter().any(|t| t.code == 340 && t.value.as_str() == "99"));
    } else {
        panic!("expected TableContent");
    }
    if let DxfDatabaseObjectPayload::FieldList(fl) = &sub_rt.object_database.get("702").unwrap().payload {
        assert_eq!(fl.field_handles, vec!["F1"]);
        assert!(fl.extra_tags.iter().any(|t| t.code == 330 && t.value.as_str() == "F99"));
    } else {
        panic!("expected FieldList");
    }

    // 11. Leader::transform_by non-uniform scale plane normal & OCS direction
    let mut ldr = Leader::new(vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0)]);
    ldr.common.normal = Vector3::normalize(Vector3::new(1.0, 1.0, 0.0));
    ldr.horizontal_direction = Vector3::normalize(Vector3::new(-1.0, 1.0, 0.0));
    let scale_m = Matrix3::scale(2.0, 1.0, 1.0);
    ldr.transform_by(scale_m, Vector3::ZERO);
    let expected_normal = Vector3::normalize(Vector3::new(1.0, 2.0, 0.0));
    assert!(
        Vector3::dot_product(ldr.common.normal, expected_normal).abs() > 0.999999,
        "Leader::transform_by must compute cofactor plane normal under non-uniform scale"
    );
    assert!(
        (ldr.direction.modulus() - 1.0).abs() < 1e-6,
        "Leader::transform_by must set unit OCS direction"
    );

    // 12. MLINE_STYLE out-of-order 420/62 no cross-element color bleed
    let ml_dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nMLINESTYLE\n5\n881\n100\nAcDbMlineStyle\n2\nNoBleed\n70\n0\n3\n\n62\n256\n51\n90\n52\n90\n71\n3\n",
        "49\n1.0\n62\n1\n",
        "62\n3\n420\n65280\n49\n0.0\n",
        "49\n-1.0\n420\n255\n62\n5\n",
        "49\n-2.0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let ml_doc = DxfDocument::load_from_bytes(ml_dxf.as_bytes()).expect("load ml_dxf");
    let ml = ml_doc.mline_styles.get("NoBleed").expect("NoBleed");
    assert_eq!(ml.elements.len(), 4);
    assert!(!ml.elements[0].color.use_true_color);
    assert_eq!(ml.elements[0].color.index, 1);
    assert!(ml.elements[1].color.use_true_color);
    assert_eq!(ml.elements[1].color.g, 255);
    assert!(ml.elements[2].color.use_true_color);
    assert_eq!(ml.elements[2].color.b, 255);
    assert!(!ml.elements[3].color.use_true_color);
    assert!(ml.elements[3].color.is_by_layer());

    // 13. DIMDSEP='\0' no NUL injection & DIMADEC=-1 accepted by DimensionStyleOverride::new
    let mut nul_style = DimensionStyle::default_style();
    nul_style.decimal_separator = '\0';
    let lin_dim = Dimension::linear(Vector2::ZERO, Vector2::new(12.5, 0.0), 5.0, 0.0);
    let nul_blk = DimensionBlock::build(&lin_dim, &nul_style, "*D_NUL");
    let nul_text = nul_blk
        .entities
        .iter()
        .find_map(|e| match e {
            EntityObject::MText(m) => Some(m.value.as_str()),
            EntityObject::Text(t) => Some(t.value.as_str()),
            _ => None,
        })
        .expect("dim text");
    assert!(!nul_text.contains('\0'), "DIMDSEP=0 must not inject NUL bytes");
    assert!(nul_text.contains('.'));
    assert!(DimensionStyleOverride::new(
        DimensionStyleOverrideType::AngularPrecision,
        DimensionStyleOverrideValue::Int16(-1),
    )
    .is_ok());

    // 9. XRECORD unparseable ASCII round-trip reloads cleanly
    {
        use netdxf::objects::DxfXRecord;
        let mut xdoc = DxfDocument::with_version(DxfVersion::AutoCad2018);
        let rh = xdoc.object_database.root_handle().to_string();
        let mut xr = DxfXRecord::new();
        xr.entries.push(DxfTag::new(10, "NOT_A_DOUBLE"));
        xr.entries.push(DxfTag::new(40, "NaN"));
        xr.entries.push(DxfTag::new(70, "BAD_I16"));
        xr.entries.push(DxfTag::new(290, "BAD_BOOL"));
        xdoc.object_database
            .register(DxfDatabaseObjectPayload::XRecord(xr), Some(&rh), Some("9B01"))
            .expect("reg xr");
        let ascii = xdoc.save_to_bytes(false).expect("save xr ascii");
        let reloaded = DxfDocument::load_from_bytes(&ascii).expect("reload xr ascii without parse error");
        if let DxfDatabaseObjectPayload::XRecord(rxr) = &reloaded.object_database.get("9B01").unwrap().payload {
            assert_eq!(rxr.entries.len(), 4);
            assert_eq!(rxr.entries[0].value, "NOT_A_DOUBLE");
        } else {
            panic!("expected XRecord");
        }
    }

    // 14 & 16. Heavyweight Polyline2D tangent transforms/reverse + Spline control-point flag clear & negative degree guard
    let mut p2 = Polyline2D::from_points([Vector2::ZERO, Vector2::new(10.0, 0.0)], false);
    p2.set_vertex_tangent(0, Some(30.0));
    assert!(p2.uses_heavyweight_format());
    p2.reverse();
    assert!((p2.vertex_tangent(1).unwrap() - 210.0).abs() < 1e-6);
    p2.set_vertex_tangent(1, None);
    assert_eq!(p2.vertex_flags_at(1) & VertexTypeFlags::CURVE_FIT_TANGENT_DEFINED.bits(), 0);
    assert!(!p2.uses_heavyweight_format());

    let mut sp = Spline::from_fit_points(vec![Vector3::ZERO, Vector3::new(5.0, 5.0, 0.0)], 3);
    sp.creation_method = SplineCreationMethod::ControlPoints;
    sp.control_points = vec![Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0), Vector3::new(2.0, 1.0, 0.0), Vector3::new(3.0, 0.0, 0.0)];
    sp.knots = Spline::default_clamped_knots(4, 3);
    let mut sp_doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    sp_doc.add_entity(sp);
    let sp_bytes = sp_doc.save_to_bytes(false).expect("save spline");
    let sp_rt = DxfDocument::load_from_bytes(&sp_bytes).expect("reload spline");
    let r_sp = sp_rt.entities.splines().next().expect("spline");
    assert!(!r_sp.flags.contains(SplineTypeFlags::FIT_POINT_CREATION_METHOD));
    let mut bad_sp = r_sp.clone();
    bad_sp.degree = -3;
    assert!(!bad_sp.insert_knot(0.5, 1));
    assert!(bad_sp.split(0.5).is_none());
    assert!(bad_sp.trim(0.2, 0.8).is_none());
    assert!(!bad_sp.elevate_degree());
    assert!(bad_sp.evaluate_derivatives(0.5, 1).is_none());

    // Round-7 second-pass: XRECORD unknown group code skipped in binary + non-hex 310 preserved in ASCII
    let mut xr_bin_doc = DxfDocument::with_version(DxfVersion::AutoCad2018);
    let xr_root = xr_bin_doc.object_database.root_handle().to_string();
    let mut xr_raw = netdxf::objects::XRecord::new();
    xr_raw.entries.push(DxfTag::new(500, "UNKNOWN_GROUP_CODE"));
    xr_raw.entries.push(DxfTag::new(310, "NOT_HEX_RAW"));
    xr_raw.entries.push(DxfTag::new(1, "KEEP_STR"));
    let xr_h = xr_bin_doc
        .object_database
        .register(
            DxfDatabaseObjectPayload::XRecord(xr_raw),
            Some(&xr_root),
            Some("9100"),
        )
        .expect("reg xr");
    xr_bin_doc
        .object_database
        .add_dictionary_entry(&xr_root, "MY_RAW_XR", &xr_h, true)
        .expect("dict xr");
    // Binary DXF must skip unknown code 500 and reload cleanly without InvalidBinary
    let xr_bin_bytes = xr_bin_doc.save_to_bytes(true).expect("save binary xr");
    let xr_bin_rt = DxfDocument::load_from_bytes(&xr_bin_bytes).expect("reload binary xr");
    if let DxfDatabaseObjectPayload::XRecord(rx) = &xr_bin_rt.object_database.get(&xr_h).unwrap().payload {
        assert!(!rx.entries.iter().any(|t| t.code == 500));
        assert!(rx.entries.iter().any(|t| t.code == 1 && t.value == "KEEP_STR"));
    } else {
        panic!("expected binary XRecord");
    }
    // ASCII DXF must preserve raw non-hex 310 string verbatim
    let xr_asc_bytes = xr_bin_doc.save_to_bytes(false).expect("save ascii xr");
    let xr_asc_rt = DxfDocument::load_from_bytes(&xr_asc_bytes).expect("reload ascii xr");
    if let DxfDatabaseObjectPayload::XRecord(rx) = &xr_asc_rt.object_database.get(&xr_h).unwrap().payload {
        assert!(rx.entries.iter().any(|t| t.code == 310 && t.value == "NOT_HEX_RAW"));
        assert!(rx.entries.iter().any(|t| t.code == 500 && t.value == "UNKNOWN_GROUP_CODE"));
    } else {
        panic!("expected ascii XRecord");
    }
}
