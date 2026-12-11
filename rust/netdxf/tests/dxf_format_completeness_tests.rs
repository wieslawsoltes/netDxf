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
    Layer, Linetype, LinetypeSegment, LinetypeSegmentRotationType, ShapeStyle, TextStyle,
    UcsOrthographicType, VPort, View, UCS,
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
