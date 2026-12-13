use netdxf::DxfDocument;
use netdxf_shadow_geometry::{CadSceneBuilder, SceneOptions};
use netdxf_shadow_netdxf::{ShadowCaptureOptions, ShadowSession};
use netdxf_shadow_rendering::{
    ApproximateTextLayoutEngine, IRenderBackend, RenderCompileOptions, RenderCompiler, RenderFrame,
    RichText, RichTextLayout, RichTextParseOptions, RichTextStyle, SvgRenderBackend,
};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;

#[test]
fn shadow_pipeline_preserves_bylayer_ocs_hatch_dimension_and_rich_text() {
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nLAYER\n",
        "0\nLAYER\n5\n10\n2\n0\n70\n0\n62\n7\n6\nContinuous\n",
        "0\nLAYER\n5\n11\n2\nWALLS\n70\n0\n62\n1\n6\nContinuous\n",
        "0\nLAYER\n5\n12\n2\nHIDDEN_FROZEN\n70\n1\n62\n5\n6\nContinuous\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n5\n20\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n30\n0\n",
        "0\nLINE\n5\n21\n8\n0\n10\n0\n20\n-10\n30\n0\n11\n100\n21\n-10\n31\n0\n",
        "0\nENDBLK\n5\n22\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        // 1. Visible ByLayer red line on WALLS + frozen line on HIDDEN_FROZEN
        "0\nLINE\n5\n100\n8\nWALLS\n62\n256\n10\n0\n20\n0\n30\n0\n11\n100\n21\n0\n31\n0\n",
        "0\nLINE\n5\n101\n8\nHIDDEN_FROZEN\n62\n256\n10\n0\n20\n500\n30\n0\n11\n100\n21\n500\n31\n0\n",
        // 2. Circle with OCS Normal = (0, 0, -1): OCS (25, 10) mirrors to WCS (-25, 10), radius 5 -> min_x = -30
        "0\nCIRCLE\n5\n102\n8\n0\n10\n25\n20\n10\n30\n0\n40\n5\n210\n0\n220\n0\n230\n-1\n",
        // 3. Solid Hatch rectangle (0,0)-(20,10)
        "0\nHATCH\n5\n103\n8\n0\n10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n",
        "91\n1\n92\n1\n93\n4\n",
        "72\n1\n10\n0\n20\n0\n11\n20\n21\n0\n",
        "72\n1\n10\n20\n20\n0\n11\n20\n21\n10\n",
        "72\n1\n10\n20\n20\n10\n11\n0\n21\n10\n",
        "72\n1\n10\n0\n20\n10\n11\n0\n21\n0\n",
        "97\n0\n75\n0\n76\n1\n98\n0\n",
        // 4. Dimension referencing anonymous *D1 block
        "0\nDIMENSION\n5\n104\n8\n0\n2\n*D1\n10\n0\n20\n-10\n30\n0\n11\n50\n21\n-10\n31\n0\n70\n0\n13\n0\n23\n0\n33\n0\n14\n100\n24\n0\n34\n0\n",
        // 5. Text with %%u underline code
        "0\nTEXT\n5\n105\n8\n0\n10\n10\n20\n20\n30\n0\n40\n4\n1\n%%uFLOOR PLAN%%u\n",
        "0\nENDSEC\n0\nEOF\n"
    );

    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("parity DXF should parse");
    let snap = ShadowSession::capture(&doc, "parity-test", ShadowCaptureOptions::default());
    let scene = CadSceneBuilder::new().build(&snap, &SceneOptions::default());
    let render_scene = RenderCompiler::new().compile(&scene, &RenderCompileOptions::default());

    // Frozen layer line at y=500 must NOT appear
    assert!(
        render_scene.bounds.max_y < 100.0,
        "Frozen layer entity at y=500 must be filtered out, got max_y={}",
        render_scene.bounds.max_y
    );

    // WALLS ByLayer red line must resolve to ACI 1 (#FF0000)
    assert!(
        render_scene
            .items
            .iter()
            .any(|i| i.paint.argb == 0xFFFF_0000),
        "WALLS ByLayer line should resolve to red 0xFFFF0000"
    );

    // OCS Normal=(0,0,-1) circle should mirror to x=-25 (r=5 => min_x=-30)
    assert!(
        render_scene.bounds.min_x <= -29.5,
        "OCS Normal=(0,0,-1) circle should mirror to min_x=-30, got {}",
        render_scene.bounds.min_x
    );

    // Solid hatch should compile into filled RenderRegion
    assert!(
        render_scene.items.iter().any(|i| !i.regions.is_empty()),
        "Solid hatch should compile into filled RenderRegion"
    );

    // Dimension anonymous block *D1 should expand its line at y=-10
    assert!(
        render_scene.bounds.min_y <= -9.9,
        "Dimension *D1 block should expand geometry at y=-10, got min_y={}",
        render_scene.bounds.min_y
    );

    // Text entity carries CadText metadata and parses %%u into underline TextRule
    let txt_item = render_scene
        .items
        .iter()
        .find_map(|i| i.cad_text.as_ref())
        .expect("Text entity should carry CadText metadata");
    let base_style = RichTextStyle {
        height: txt_item.height,
        width_factor: txt_item.width_factor,
        ..RichTextStyle::default()
    };
    let rt_doc = RichText::parse(&txt_item.content, base_style, &RichTextParseOptions::default());
    let layout = RichTextLayout::layout_aligned(
        &rt_doc,
        &ApproximateTextLayoutEngine,
        txt_item.line_spacing.factor,
        txt_item.width,
        &txt_item.alignment,
    );
    assert!(
        !layout.rules.is_empty(),
        "%%u text should emit underline TextRule geometry"
    );
    assert!(
        layout.runs.iter().all(|r| !r.text.contains("%%")),
        "Raw %%u control codes must never remain in laid-out text"
    );

    // Both SVG and Skia backends render cleanly
    let mut frame = RenderFrame::default();
    frame.viewport.width = 640.0;
    frame.viewport.height = 480.0;
    frame.viewport.fit(render_scene.bounds, 0.08);
    let svg = SvgRenderBackend.render_svg_string(&render_scene, &frame);
    assert!(svg.contains("FLOOR PLAN"), "SVG should contain parsed text");
    assert!(!svg.contains("%%u"), "SVG must not contain raw %%u");

    let img = SkiaRenderBackend::default()
        .render(&render_scene, &frame)
        .expect("Skia backend render should succeed");
    assert_eq!(img.width, 640);
    assert_eq!(img.height, 480);
    assert!(img.bytes.len() >= 640 * 480 * 4);
}

#[test]
fn round2_shadow_parity_dimensions_units_hatch_islands_paperspace_and_singleline_text() {
    use netdxf_shadow_rendering::{PaperSpaceCompiler, PaperSpaceOptions};
    use netdxf_shadow_studio_core::Studio;

    // 1. Single-line TEXT preserves literal braces and \P without MText stripping
    let single_doc = RichText::parse_with_mode(
        "{A+B}\\Pliteral",
        RichTextStyle::default(),
        &RichTextParseOptions::default(),
        false,
    );
    let single_layout = RichTextLayout::layout(&single_doc, &ApproximateTextLayoutEngine, 1.0);
    let single_text: String = single_layout.runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(single_text, "{A+B}\\Pliteral");

    // 2. Dimension without *D anonymous block regenerates geometry via DimensionEntityProjector in Studio
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nDIMSTYLE\n",
        "0\nDIMSTYLE\n105\n40\n2\nARCH\n40\n1.0\n140\n2.5\n41\n1.5\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nBLOCKS\n",
        // Block in Millimeters (70/units=4) inserted into Inches ($INSUNITS=1) => scale factor 1/25.4
        "0\nBLOCK\n5\n20\n8\n0\n2\nMM_PART\n70\n0\n10\n0\n20\n0\n30\n0\n",
        "0\nLINE\n5\n21\n8\n0\n10\n0\n20\n0\n30\n0\n11\n25.4\n21\n0\n31\n0\n",
        "0\nENDBLK\n5\n22\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        // Dimension with NO block name (regenerated by DimensionEntityProjector)
        "0\nDIMENSION\n5\n100\n8\n0\n3\nARCH\n10\n10\n20\n20\n30\n0\n11\n5\n21\n20\n31\n0\n70\n0\n13\n0\n23\n0\n33\n0\n14\n10\n24\n0\n34\n0\n",
        // Insert of MM_PART into Inches drawing
        "0\nINSERT\n5\n101\n8\n0\n2\nMM_PART\n10\n0\n20\n0\n30\n0\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let mut studio = Studio::from_dxf_bytes("round2-parity", dxf.as_bytes()).expect("studio load");
    let scene = studio.compile_render_scene("Model");
    assert!(
        scene.items.len() >= 2,
        "Dimension without *D block must be synthesized by DimensionEntityProjector, got {} items",
        scene.items.len()
    );
    assert!(
        scene.items.iter().any(|i| !i.contours.is_empty() && i.entity.as_str().contains("100")),
        "Synthesized dimension must emit contours"
    );

    // 3. PaperSpaceCompiler::compose_for_layout skips stacking<=1 and compiles active layout viewport
    let ps_dxf = concat!(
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
        "0\nLINE\n5\n100\n330\n1F\n67\n0\n8\n0\n10\n0\n20\n0\n30\n0\n11\n100\n21\n50\n31\n0\n",
        "0\nVIEWPORT\n5\n101\n330\n1B\n67\n1\n8\n0\n10\n50\n20\n50\n30\n0\n40\n100\n41\n80\n68\n2\n69\n2\n12\n50\n22\n25\n45\n100\n90\n0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nOBJECTS\n",
        "0\nLAYOUT\n5\n300\n100\nAcDbLayout\n1\nModel\n71\n0\n330\n1F\n",
        "0\nLAYOUT\n5\n301\n100\nAcDbLayout\n1\nLayout1\n71\n1\n330\n1B\n",
        "0\nENDSEC\n0\nEOF\n"
    );
    let ps_doc = DxfDocument::load_from_bytes(ps_dxf.as_bytes()).expect("paper space DXF");
    let ps_snap = ShadowSession::capture(&ps_doc, "ps-test", ShadowCaptureOptions::default());
    let mut b = CadSceneBuilder::new();
    let mut c = RenderCompiler::new();
    let model_cad = b.build(&ps_snap, &SceneOptions::default());
    let model_render = c.compile(&model_cad, &RenderCompileOptions::default());
    let paper_cad = b.build(
        &ps_snap,
        &SceneOptions {
            layout: "Layout1".into(),
            ..Default::default()
        },
    );
    let mut composed = c.compile(&paper_cad, &RenderCompileOptions::default());
    PaperSpaceCompiler.compose_for_layout(
        &ps_snap,
        "Layout1",
        &model_render,
        &mut composed,
        &PaperSpaceOptions::default(),
    );
    assert!(
        composed.items.iter().any(|i| i.clip.is_some()),
        "PaperSpaceCompiler must project model-space geometry clipped into the active viewport"
    );

    // 4. SkiaRenderBackend::render_svg delegates to SvgRenderBackend with data-layer & rules
    let mut frame = RenderFrame::default();
    frame.viewport.width = 400.0;
    frame.viewport.height = 300.0;
    frame.viewport.fit(composed.bounds, 0.05);
    let svg_str = SkiaRenderBackend::default().render_svg(&composed, &frame);
    assert!(
        svg_str.contains("<clipPath"),
        "SVG from SkiaRenderBackend should include viewport clipPath"
    );
}

#[test]
fn round2_extended_cad_entities_gradients_stacked_fractions_and_hit_testing() {
    use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
    use netdxf_shadow_geometry::{CadFillRule, CadGradient};
    use netdxf_shadow_rendering::{
        GradientPlan, RenderContour, RenderHitTesting, RenderItem, RenderPaint, RenderRegion,
        RenderScene,
    };

    // 1. Point ($PDMODE=35, $PDSIZE=4), Wipeout (WIPEOUTFRAME=1), Leader with arrowhead,
    //    locked layer 50% alpha fade, and MText with background mask + stacked fraction \S1/2;
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n",
        "9\n$ACADVER\n1\nAC1018\n",
        "9\n$PDMODE\n70\n35\n",
        "9\n$PDSIZE\n40\n4.0\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nTABLES\n",
        "0\nTABLE\n2\nLAYER\n",
        "0\nLAYER\n5\n10\n2\n0\n70\n0\n62\n7\n6\nContinuous\n",
        "0\nLAYER\n5\n11\n2\nLOCKED_LAYER\n70\n4\n62\n1\n6\nContinuous\n",
        "0\nENDTAB\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        // Point at (10, 10) -> PDMODE=35 (X + circle) emits multiple contours
        "0\nPOINT\n5\n200\n8\n0\n10\n10\n20\n10\n30\n0\n",
        // Locked-layer diagonal line (0,0)-(100,100) -> 50% alpha fade + diagonal hit testing
        "0\nLINE\n5\n201\n8\nLOCKED_LAYER\n62\n256\n10\n0\n20\n0\n30\n0\n11\n100\n21\n100\n31\n0\n",
        // Leader from (20, 20) to (40, 20) to (50, 30) with arrowhead (71=1)
        "0\nLEADER\n5\n202\n8\n0\n71\n1\n72\n0\n75\n1\n76\n3\n",
        "10\n20\n20\n20\n30\n0\n",
        "10\n40\n20\n20\n30\n0\n",
        "10\n50\n20\n30\n30\n0\n",
        // MText with stacked fraction \S1/2; and background fill (90=3)
        "0\nMTEXT\n5\n203\n8\n0\n10\n60\n20\n10\n30\n0\n40\n5\n41\n40\n71\n1\n1\nDIM \\S1/2; IN\n90\n3\n45\n1.25\n",
        "0\nENDSEC\n0\nEOF\n"
    );

    let doc = DxfDocument::load_from_bytes(dxf.as_bytes()).expect("extended DXF should parse");
    let snap = ShadowSession::capture(&doc, "extended-test", ShadowCaptureOptions::default());
    let scene = CadSceneBuilder::new().build(&snap, &SceneOptions::default());
    let compile_opts = RenderCompileOptions {
        background_argb: 0xFF10_1820,
        ..RenderCompileOptions::default()
    };
    let render_scene = RenderCompiler::new().compile(&scene, &compile_opts);

    // Point PDMODE=35 emits circle + X marker contours (3 contours)
    let point_item = render_scene
        .items
        .iter()
        .find(|i| i.entity.as_str().contains("200"))
        .expect("POINT entity should compile");
    assert!(
        point_item.contours.len() >= 3,
        "PDMODE=35 point should emit X + circle contours, got {}",
        point_item.contours.len()
    );

    // Locked layer line should have ~50% alpha (<= 0x88)
    let locked_line = render_scene
        .items
        .iter()
        .find(|i| i.entity.as_str().contains("201"))
        .expect("LOCKED_LAYER line should compile");
    let locked_alpha = (locked_line.paint.argb >> 24) & 0xFF;
    assert!(
        (0x70..=0x88).contains(&locked_alpha),
        "Locked layer line should fade to ~50% alpha, got 0x{locked_alpha:02X}"
    );

    // Exact hit testing on diagonal line (0,0)-(100,100): hits midpoint (50,50), misses corner (0,100)
    assert!(
        RenderHitTesting::contains(locked_line, Vec3::xy(50.0, 50.0), 1.0),
        "Diagonal line midpoint (50,50) must hit"
    );
    assert!(
        !RenderHitTesting::contains(locked_line, Vec3::xy(0.0, 100.0), 1.0),
        "Diagonal line empty AABB corner (0,100) must NOT hit"
    );

    // Leader with arrowhead emits filled arrowhead region
    let leader_item = render_scene
        .items
        .iter()
        .find(|i| i.entity.as_str().contains("202"))
        .expect("LEADER entity should compile");
    assert!(
        !leader_item.regions.is_empty(),
        "Leader with arrowhead should emit filled arrowhead triangle region"
    );

    // MText background mask resolves BACKGROUND_MASK_ARGB -> compile_opts.background_argb
    let mtext_item = render_scene
        .items
        .iter()
        .find(|i| i.entity.as_str().contains("203"))
        .expect("MTEXT entity should compile");
    assert!(
        mtext_item
            .regions
            .iter()
            .any(|r| r.argb == Some(0xFF10_1820)),
        "MText background fill mask should resolve to compile background_argb"
    );

    // Stacked fraction \S1/2; parses into numerator + denominator runs and emits a fraction bar rule
    let stacked_doc = RichText::parse(
        "DIM \\S1/2; IN",
        RichTextStyle {
            height: 5.0,
            ..RichTextStyle::default()
        },
        &RichTextParseOptions::default(),
    );
    let stacked_layout =
        RichTextLayout::layout(&stacked_doc, &ApproximateTextLayoutEngine, 1.0);
    assert!(
        !stacked_layout.rules.is_empty(),
        "Stacked fraction \\S1/2; should emit a horizontal fraction bar rule"
    );
    assert!(
        stacked_layout.runs.iter().any(|r| r.text == "1")
            && stacked_layout.runs.iter().any(|r| r.text == "2"),
        "Stacked fraction should lay out numerator '1' and denominator '2'"
    );

    // GradientPlan::from_cad_gradient + SVG <linearGradient>/<radialGradient>
    let lin_grad = CadGradient {
        kind: "Linear".to_string(),
        color1: 0xFFFF_0000,
        color2: 0xFF00_00FF,
        shift: 0.0,
        frame: Affine3 {
            x: Vec3::new(100.0, 0.0, 0.0),
            y: Vec3::new(0.0, 50.0, 0.0),
            z: Vec3::new(0.0, 0.0, 1.0),
            translation: Vec3::xy(0.0, 0.0),
        },
    };
    let plan = GradientPlan::from_cad_gradient(&lin_grad, 255);
    assert_eq!(plan.colors.len(), 2);

    let grad_scene = RenderScene {
        document_id: "grad".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 50.0),
        diagnostics: Vec::new(),
        items: vec![RenderItem {
            key: "g1".to_string(),
            entity: ObjectId::new("g1"),
            paint: RenderPaint::default(),
            bounds: Bounds2::new(0.0, 0.0, 100.0, 50.0),
            regions: vec![RenderRegion {
                contours: vec![RenderContour {
                    points: vec![
                        Vec3::xy(0.0, 0.0),
                        Vec3::xy(100.0, 0.0),
                        Vec3::xy(100.0, 50.0),
                        Vec3::xy(0.0, 50.0),
                    ],
                    closed: true,
                }],
                fill_rule: CadFillRule::EvenOdd,
                argb: None,
                gradient: Some(lin_grad),
                is_background_mask: false,
            }],
            ..RenderItem::default()
        }],
        scene_generation: 0,
    };
    let mut gframe = RenderFrame::default();
    gframe.viewport.width = 200.0;
    gframe.viewport.height = 100.0;
    gframe.viewport.fit(grad_scene.bounds, 0.05);
    let svg = SvgRenderBackend.render_svg_string(&grad_scene, &gframe);
    assert!(
        svg.contains("<linearGradient"),
        "SVG backend should emit <linearGradient> for CadGradient regions"
    );
}

#[test]
fn round3_multi_text_tolerance_sortents_masks_and_rich_text_parity() {
    use netdxf::entities::{
        EntityObject, Line, MText, MTextBackgroundFill, MTextBackgroundFillFlags, Tolerance,
        Wipeout,
    };
    use netdxf::objects::{DxfDatabaseObjectPayload, DxfSortOrderEntry, DxfSortentsTable};
    use netdxf::{AciColor, ClippingBoundary, DxfDocument, Vector2, Vector3};
    use netdxf_shadow_geometry::{CadSceneBuilder, SceneOptions};
    use netdxf_shadow_netdxf::{ShadowCaptureOptions, ShadowSession};
    use netdxf_shadow_rendering::{
        RenderCompileOptions, RenderCompiler, RichText, RichTextParseOptions, RichTextStyle,
    };

    // 1. Combined %%u%%o decoration bitflags and non-breaking \~
    let rt = RichText::parse(
        r"%%u%%oBOTH%%uONLY_OVER%%o A\~B",
        RichTextStyle::default(),
        &RichTextParseOptions::default(),
    );
    assert!(rt
        .inlines
        .iter()
        .any(|i| i.text == "BOTH" && i.style.has_underline() && i.style.has_overline()));
    assert!(rt
        .inlines
        .iter()
        .any(|i| i.text == "ONLY_OVER" && !i.style.has_underline() && i.style.has_overline()));
    assert!(rt.inlines.iter().any(|i| i.text.contains('\u{00A0}')));

    // 2. Multi-text Tolerance renders ALL cells + MText TextFrame + Wipeout background mask + SORTENTSTABLE
    let mut doc = DxfDocument::new();
    let mut l1 = Line::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    l1.common.object.handle = Some("A1".into());
    let mut l2 = Line::new(Vector3::new(0.0, 5.0, 0.0), Vector3::new(10.0, 5.0, 0.0));
    l2.common.object.handle = Some("A2".into());
    doc.add_entity(EntityObject::Line(Box::new(l1)));
    doc.add_entity(EntityObject::Line(Box::new(l2)));
    let mut st = DxfSortentsTable::new();
    st.entries = vec![
        DxfSortOrderEntry {
            entity_handle: "A2".into(),
            sort_handle: "10".into(),
        },
        DxfSortOrderEntry {
            entity_handle: "A1".into(),
            sort_handle: "20".into(),
        },
    ];
    doc.object_database
        .register(
            DxfDatabaseObjectPayload::SortentsTable(st),
            Some("C"),
            Some("S1"),
        )
        .expect("register sortents");

    let mut tol = Tolerance::new("{\\Fgdt;j}%%v0.05%%vA%%vB", Vector3::new(20.0, 20.0, 0.0));
    tol.text_height = 2.5;
    doc.add_entity(EntityObject::Tolerance(Box::new(tol)));

    let mut mt = MText::new("Framed Note", Vector3::new(50.0, 20.0, 0.0), 3.0);
    mt.background_fill = Some(MTextBackgroundFill {
        flags: MTextBackgroundFillFlags::USE_DRAWING_WINDOW_COLOR
            | MTextBackgroundFillFlags::TEXT_FRAME,
        scale_factor: 1.5,
        color: Some(AciColor::from_cad_index(1)),
        color_name: None,
        transparency: None,
    });
    doc.add_entity(EntityObject::MText(Box::new(mt)));

    let wo = Wipeout::new(ClippingBoundary::rectangular(
        Vector2::new(0.0, 0.0),
        Vector2::new(8.0, 8.0),
    ));
    doc.add_entity(EntityObject::Wipeout(Box::new(wo)));

    let snap = ShadowSession::capture(&doc, "round3", ShadowCaptureOptions::default());
    let mut builder = CadSceneBuilder::new();
    let cad_scene = builder.build(&snap, &SceneOptions::default());

    // SORTENTSTABLE puts A2 before A1
    let pos_a2 = cad_scene
        .occurrences
        .iter()
        .position(|o| o.entity.as_str() == "H:A2")
        .expect("A2");
    let pos_a1 = cad_scene
        .occurrences
        .iter()
        .position(|o| o.entity.as_str() == "H:A1")
        .expect("A1");
    assert!(pos_a2 < pos_a1, "SORTENTSTABLE must order H:A2 before H:A1");

    let mut compiler = RenderCompiler::new();
    let rscene = compiler.compile(&cad_scene, &RenderCompileOptions::default());

    // All 4 tolerance cells emitted (not just the first!)
    let tol_texts: Vec<&str> = rscene
        .items
        .iter()
        .filter_map(|i| i.text.as_deref())
        .filter(|t| matches!(*t, "⌖" | "0.05" | "A" | "B"))
        .collect();
    assert_eq!(
        tol_texts.len(),
        4,
        "RenderCompiler must emit all 4 Tolerance cell texts, got: {tol_texts:?}"
    );

    // Wipeout & MText background mask regions flagged with is_background_mask
    let mask_count = rscene
        .items
        .iter()
        .flat_map(|i| i.regions.iter())
        .filter(|r| r.is_background_mask)
        .count();
    assert!(
        mask_count >= 2,
        "Wipeout + MText background mask must both set is_background_mask, got {mask_count}"
    );

    // MText TextFrame emits a closed frame contour
    let framed_mtext = rscene
        .items
        .iter()
        .find(|i| i.text.as_deref() == Some("Framed Note"))
        .expect("Framed Note MText");
    assert!(
        !framed_mtext.contours.is_empty(),
        "MText with TEXT_FRAME flag must emit border contour"
    );
}

#[test]
fn round4_perf_curve_bounds_sweep_line_hatch_and_render_compiler_cache() {
    use netdxf::entities::{EntityObject, Line};
    use netdxf::Vector3;
    use netdxf_shadow::Vec3;
    use netdxf_shadow_geometry::{
        CadPatternLine, Curve3, EllipseCurve, HatchPatternGenerator, HatchPatternOptions,
        LineCurve, NurbsCurve,
    };

    // 1. Analytical Curve3::bounds() on Line, Ellipse (cardinal extrema), and NURBS (stack blend)
    let line_b = Curve3::Line(LineCurve {
        a: Vec3::xy(-5.0, 2.0),
        b: Vec3::xy(10.0, -3.0),
    })
    .bounds();
    assert!((line_b.min_x - (-5.0)).abs() < 1e-9 && (line_b.max_x - 10.0).abs() < 1e-9);
    assert!((line_b.min_y - (-3.0)).abs() < 1e-9 && (line_b.max_y - 2.0).abs() < 1e-9);

    let arc_b = Curve3::Ellipse(EllipseCurve {
        center: Vec3::xy(10.0, 20.0),
        u: Vec3::xy(5.0, 0.0),
        v: Vec3::xy(0.0, 3.0),
        start_angle: 0.0,
        sweep: std::f64::consts::PI, // top half: includes (15,20), (10,23), (5,20)
    })
    .bounds();
    assert!((arc_b.min_x - 5.0).abs() < 1e-6 && (arc_b.max_x - 15.0).abs() < 1e-6);
    assert!((arc_b.min_y - 20.0).abs() < 1e-6 && (arc_b.max_y - 23.0).abs() < 1e-6);

    let nurbs = NurbsCurve {
        degree: 3,
        control_points: vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(2.0, 8.0),
            Vec3::xy(8.0, 8.0),
            Vec3::xy(10.0, 0.0),
        ],
        knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        weights: vec![1.0; 4],
    };
    let mid = nurbs.at(0.5);
    assert!((mid.x - 5.0).abs() < 1e-6 && mid.y > 5.0);
    let nb = Curve3::Nurbs(nurbs).bounds();
    assert!((nb.min_x - 0.0).abs() < 1e-9 && (nb.max_x - 10.0).abs() < 1e-9);
    assert!((nb.max_y - 8.0).abs() < 1e-9);

    // 2. Active-edge sweep-line HatchPatternGenerator::generate_clipped with outer loop + inner hole
    let outer = vec![
        Vec3::xy(0.0, 0.0),
        Vec3::xy(20.0, 0.0),
        Vec3::xy(20.0, 20.0),
        Vec3::xy(0.0, 20.0),
    ];
    let hole = vec![
        Vec3::xy(6.0, 6.0),
        Vec3::xy(14.0, 6.0),
        Vec3::xy(14.0, 14.0),
        Vec3::xy(6.0, 14.0),
    ];
    let pat = CadPatternLine {
        origin: Vec3::ZERO,
        angle: 0.0,
        delta: Vec3::xy(0.0, 2.0),
        dashes: Vec::new(),
    };
    let segs = HatchPatternGenerator::generate_clipped(
        &[outer, hole],
        &pat,
        0.0,
        &HatchPatternOptions::default(),
    );
    assert!(segs.len() >= 10, "expected clipped scanlines split by hole");
    // Row at y = 10.0 must be split into two segments: (0..6) and (14..20), never crossing (6..14)
    let row10: Vec<_> = segs
        .iter()
        .filter(|(a, b)| (a.y - 10.0).abs() < 1e-6 && (b.y - 10.0).abs() < 1e-6)
        .collect();
    assert_eq!(row10.len(), 2, "y=10 scanline must split around inner hole, got {row10:?}");

    // 3. RenderCompiler caches unchanged occurrences across repeated compile() calls
    let mut doc = DxfDocument::new();
    for i in 0..8 {
        doc.add_entity(EntityObject::Line(Box::new(Line::new(
            Vector3::new(0.0, i as f64 * 5.0, 0.0),
            Vector3::new(50.0, i as f64 * 5.0, 0.0),
        ))));
    }
    let snap = ShadowSession::capture(&doc, "cache-doc", ShadowCaptureOptions::default());
    let cad_scene = CadSceneBuilder::new().build(&snap, &SceneOptions::default());
    let mut compiler = RenderCompiler::new();
    let opts = RenderCompileOptions::default();
    let r1 = compiler.compile(&cad_scene, &opts);
    assert_eq!(r1.items.len(), 8);
    assert_eq!(compiler.statistics.item_hits, 0);
    let r2 = compiler.compile(&cad_scene, &opts);
    assert_eq!(r2.items.len(), 8);
    assert_eq!(compiler.statistics.item_hits, 8);
    assert_eq!(compiler.statistics.items_reused, 8);
}

#[test]
fn round4_complex_linetype_svg_image_entities_and_paper_overrides() {
    use netdxf::entities::{EntityObject, Line, Polyline2D, Polyline2DVertex, Spline};
    use netdxf::tables::{Linetype, LinetypeSegment, LinetypeSegmentRotationType};
    use netdxf::{Vector2, Vector3};
    use netdxf_shadow::{Bounds2, ObjectId, ShadowObject, ShadowObjectKind, ShadowValue, Vec3};
    use netdxf_shadow_geometry::{
        CadContour, CadHatchIslandStyle, CadImage, CadTextProjection, Curve3,
        HatchIslandOptions, HatchIslandResolver, IEntityProjector, LineCurve,
        StandardEntityProjector,
    };
    use netdxf_shadow_rendering::{
        ISvgImageResolver, PaperSpaceCompiler, PaperSpaceOptions, RenderContour, RenderItem,
        RenderPaint, RenderScene, ResolvedSvgRenderBackend, SvgImageData, Viewport,
        ViewportLayerOverride,
    };
    use std::collections::BTreeMap;
    use std::sync::Arc;

    // 1. Complex linetype with text segment expands decoration RenderItems
    let mut doc = DxfDocument::new();
    let mut lt = Linetype::new("GAS_LINE").expect("valid linetype");
    lt.segments.push(LinetypeSegment::Simple { length: 10.0 });
    lt.segments.push(LinetypeSegment::Simple { length: -2.0 });
    lt.segments.push(LinetypeSegment::Text {
        length: -4.0,
        text: "GAS".to_string(),
        style: "Standard".to_string(),
        offset: Vector2::ZERO,
        rotation_type: LinetypeSegmentRotationType::Upright,
        rotation: 0.0,
        scale: 1.5,
    });
    lt.segments.push(LinetypeSegment::Simple { length: -2.0 });
    doc.linetypes.add(lt);

    let mut line = Line::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(80.0, 0.0, 0.0));
    line.common.linetype = "GAS_LINE".to_string();
    doc.add_entity(EntityObject::Line(Box::new(line)));

    // Wide L-shaped Polyline2D with convex-hull bevel join + LinetypeGeneration
    let make_wide_v = |x: f64, y: f64| Polyline2DVertex {
        position: Vector2::new(x, y),
        start_width: 4.0,
        end_width: 4.0,
        bulge: 0.0,
        identifier: 0,
    };
    let mut pl = Polyline2D::new(
        vec![
            make_wide_v(0.0, 20.0),
            make_wide_v(30.0, 20.0),
            make_wide_v(30.0, 50.0),
        ],
        false,
    );
    pl.linetype_generation = true;
    doc.add_entity(EntityObject::Polyline2D(Box::new(pl)));

    // Fit-points-only Spline -> cubic NURBS interpolation
    let sp = Spline::from_fit_points(
        vec![
            Vector3::new(0.0, 60.0, 0.0),
            Vector3::new(10.0, 70.0, 0.0),
            Vector3::new(20.0, 65.0, 0.0),
            Vector3::new(30.0, 75.0, 0.0),
        ],
        3,
    );
    doc.add_entity(EntityObject::Spline(Box::new(sp)));

    let snap = ShadowSession::capture(&doc, "r4-complex", ShadowCaptureOptions::default());
    let cad_scene = CadSceneBuilder::new().build(&snap, &SceneOptions::default());
    let mut compiler = RenderCompiler::new();
    let rscene = compiler.compile(&cad_scene, &RenderCompileOptions::default());

    let gas_labels = rscene
        .items
        .iter()
        .filter(|i| i.text.as_deref() == Some("GAS"))
        .count();
    assert!(
        gas_labels >= 2,
        "complex linetype GAS_LINE must emit GAS text decorations along line, got {gas_labels}"
    );

    // Verify fit-points-only spline projected as Curve3::Nurbs
    let has_nurbs = cad_scene.occurrences.iter().any(|occ| {
        occ.geometry
            .contours
            .iter()
            .flat_map(|c| c.curves.iter())
            .any(|cv| matches!(cv, Curve3::Nurbs(_)))
    });
    assert!(has_nurbs, "fit-points-only spline must interpolate as NURBS");

    // Verify wide L-polyline emitted 2 segment strips + 1 convex-hull bevel join = 3 regions
    let poly_occ = cad_scene
        .occurrences
        .iter()
        .find(|o| o.geometry.regions.len() >= 3);
    assert!(
        poly_occ.is_some(),
        "wide L-polyline should emit strip regions plus convex-hull bevel join"
    );

    // 2. SvgRenderBackend with ISvgImageResolver, clip_outside, and feColorMatrix
    struct DummyResolver;
    impl ISvgImageResolver for DummyResolver {
        fn resolve(&self, file_name: &str) -> Option<SvgImageData> {
            (file_name == "site.png").then(|| SvgImageData {
                mime_type: "image/png".to_string(),
                bytes: vec![0x89, 0x50, 0x4E, 0x47],
            })
        }
    }
    let img_item = RenderItem {
        key: "svg-img".to_string(),
        entity: ObjectId::new("si1"),
        cad_image: Some(CadImage {
            file_name: "site.png".to_string(),
            corners: vec![
                Vec3::xy(0.0, 0.0),
                Vec3::xy(40.0, 0.0),
                Vec3::xy(40.0, 30.0),
                Vec3::xy(0.0, 30.0),
            ],
            clip_polygon: vec![
                Vec3::xy(10.0, 10.0),
                Vec3::xy(20.0, 10.0),
                Vec3::xy(20.0, 20.0),
                Vec3::xy(10.0, 20.0),
            ],
            clip_outside: true,
            brightness: 70,
            contrast: 65,
            fade: 0,
            visible: true,
        }),
        bounds: Bounds2::new(0.0, 0.0, 40.0, 30.0),
        ..RenderItem::default()
    };
    let img_scene = RenderScene {
        document_id: "svg-img-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![img_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 40.0, 30.0),
        scene_generation: 0,
    };
    let mut vp = Viewport {
        width: 200.0,
        height: 150.0,
        ..Viewport::default()
    };
    vp.fit(img_scene.bounds, 0.1);
    let frame = RenderFrame {
        viewport: vp,
        background_argb: 0xFF18_1A1F,
        background: 0xFF18_1A1F,
        selection_color: 0xFF38_BDF8,
        device_pixel_ratio: 1.0,
        scene: None,
        selection: Vec::new(),
        visible_items: Vec::new(),
    };
    let svg = ResolvedSvgRenderBackend::new(Arc::new(DummyResolver))
        .render_svg_string(&img_scene, &frame);
    assert!(svg.contains("data:image/png;base64,"), "SVG must embed data URI via ISvgImageResolver");
    assert!(svg.contains("clip-rule=\"evenodd\""), "SVG clip_outside must emit evenodd clipPath");
    assert!(svg.contains("<feColorMatrix"), "SVG non-default brightness/contrast must emit feColorMatrix");

    // 3. HatchIslandResolver::select_contours (3 concentric squares: Outer keeps 2, Ignore keeps 1)
    let make_sq = |a: f64, b: f64| CadContour {
        curves: vec![
            Curve3::Line(LineCurve { a: Vec3::xy(a, a), b: Vec3::xy(b, a) }),
            Curve3::Line(LineCurve { a: Vec3::xy(b, a), b: Vec3::xy(b, b) }),
            Curve3::Line(LineCurve { a: Vec3::xy(b, b), b: Vec3::xy(a, b) }),
            Curve3::Line(LineCurve { a: Vec3::xy(a, b), b: Vec3::xy(a, a) }),
        ],
        closed: true,
        restart_linetype_at_curves: false,
    };
    let loops = vec![make_sq(0.0, 100.0), make_sq(10.0, 90.0), make_sq(25.0, 75.0)];
    assert_eq!(
        HatchIslandResolver::select_contours(&loops, CadHatchIslandStyle::Ignore, &HatchIslandOptions::default()),
        vec![0]
    );
    assert_eq!(
        HatchIslandResolver::select_contours(&loops, CadHatchIslandStyle::Outer, &HatchIslandOptions::default()),
        vec![0, 1]
    );

    // 4. TextStyle inheritance (WidthFactor, ObliqueAngle, IsBackward) + AttributeDefinition Tag
    let mut style_snap = ShadowSession::capture(&DxfDocument::new(), "style-inh", ShadowCaptureOptions::default());
    let ts_id = ObjectId::new("O:TextStyle:NARROW");
    let mut ts = ShadowObject::new(ts_id.clone(), "netDxf.Tables.TextStyle");
    ts.properties.insert("Name".into(), ShadowValue::from_string("NARROW"));
    ts.properties.insert("WidthFactor".into(), ShadowValue::from_f64(0.75));
    ts.properties.insert("ObliqueAngle".into(), ShadowValue::from_f64(15.0));
    ts.properties.insert("IsBackward".into(), ShadowValue::from_bool(true));
    style_snap.objects.insert(ts_id.clone(), Arc::new(ts));
    let ad_id = ObjectId::new("E:ATTDEF:1");
    let mut ad = ShadowObject::new(ad_id.clone(), "netDxf.Entities.AttributeDefinition");
    ad.kind = ShadowObjectKind::ENTITY;
    ad.properties.insert("Tag".into(), ShadowValue::from_string("DOOR_NO"));
    ad.properties.insert("Value".into(), ShadowValue::from_string("D-01"));
    ad.properties.insert("Height".into(), ShadowValue::from_f64(3.0));
    ad.properties.insert("Style".into(), ShadowValue::reference(ts_id));
    style_snap.objects.insert(ad_id.clone(), Arc::new(ad));
    let src = CadTextProjection::read_display_source(&style_snap, &ad_id).expect("attdef src");
    assert_eq!(src.text.content, "DOOR_NO");
    assert!((src.text.width_factor - 0.75).abs() < 1e-6);
    assert!((src.text.oblique_angle - 15.0).abs() < 1e-6);
    assert!(src.text.x_axis.x < 0.0, "IsBackward from TextStyle must mirror x_axis");

    // 5. StoredTable sparse cells, merge spans, and cell background fill
    let tbl_id = ObjectId::new("E:TBL:1");
    let mut tbl = ShadowObject::new(tbl_id.clone(), "netDxf.Entities.StoredTable");
    tbl.kind = ShadowObjectKind::ENTITY;
    tbl.properties.insert("Position".into(), ShadowValue::from_vec3(Vec3::ZERO, false));
    tbl.properties.insert("RowHeights".into(), ShadowValue::sequence(vec![ShadowValue::from_f64(10.0), ShadowValue::from_f64(10.0)]));
    tbl.properties.insert("ColumnWidths".into(), ShadowValue::sequence(vec![ShadowValue::from_f64(20.0), ShadowValue::from_f64(20.0)]));
    let mut c00 = BTreeMap::new();
    c00.insert("Row".into(), ShadowValue::from_f64(0.0));
    c00.insert("Column".into(), ShadowValue::from_f64(0.0));
    c00.insert("ColumnSpan".into(), ShadowValue::from_f64(2.0));
    c00.insert("Text".into(), ShadowValue::from_string("TITLE"));
    c00.insert("BackgroundColorArgb".into(), ShadowValue::from_f64(0xFF33_4455u32 as f64));
    c00.insert("Alignment".into(), ShadowValue::from_string("TopLeft"));
    tbl.properties.insert(
        "Cells".into(),
        ShadowValue::sequence(vec![ShadowValue::Structure(netdxf_shadow::Structure {
            type_name: "TableCell".to_string(),
            fields: c00,
        })]),
    );
    style_snap.objects.insert(tbl_id.clone(), Arc::new(tbl));
    let tbl_geom = StandardEntityProjector.project(&style_snap, &tbl_id).expect("table geom");
    assert_eq!(tbl_geom.regions.len(), 1, "merged title cell should emit 1 background fill region");
    assert_eq!(tbl_geom.texts.len(), 1);
    assert_eq!(tbl_geom.texts[0].alignment, "TopLeft");

    // 6. PaperSpaceCompiler perspective viewport + per-viewport layer color override
    let mut vp_snap = ShadowSession::capture(&DxfDocument::new(), "vp-persp", ShadowCaptureOptions::default());
    let vp_id = ObjectId::new("E:VP:1");
    let mut vp_obj = ShadowObject::new(vp_id.clone(), "netDxf.Entities.Viewport");
    vp_obj.kind = ShadowObjectKind::ENTITY;
    vp_obj.properties.insert("Stacking".into(), ShadowValue::from_f64(2.0));
    vp_obj.properties.insert("Id".into(), ShadowValue::from_f64(2.0));
    vp_obj.properties.insert("Status".into(), ShadowValue::from_f64(1.0)); // PerspectiveMode = 1
    vp_obj.properties.insert("Center".into(), ShadowValue::from_vec3(Vec3::xy(100.0, 100.0), false));
    vp_obj.properties.insert("Width".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("Height".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("ViewHeight".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("ViewDirection".into(), ShadowValue::from_vec3(Vec3::new(0.0, 0.0, 100.0), false));
    vp_snap.objects.insert(vp_id, Arc::new(vp_obj));

    let model_item = RenderItem {
        key: "m1".to_string(),
        entity: ObjectId::new("me1"),
        layer: "WALLS".to_string(),
        paint: RenderPaint { argb: 0xFFFF_FFFF, lineweight: 0.25, ..RenderPaint::default() },
        contours: vec![RenderContour { points: vec![Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0)], closed: false }],
        bounds: Bounds2::new(-10.0, 0.0, 10.0, 0.0),
        ..RenderItem::default()
    };
    let model_scene = RenderScene {
        document_id: "vp-persp".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![model_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(-10.0, 0.0, 10.0, 0.0),
        scene_generation: 0,
    };
    let mut paper_scene = RenderScene {
        document_id: "vp-persp".to_string(),
        revision: 1,
        layout: String::new(),
        items: Vec::new(),
        diagnostics: Vec::new(),
        bounds: Bounds2::EMPTY,
        scene_generation: 0,
    };
    let mut ov_map = BTreeMap::new();
    ov_map.insert(
        "WALLS".to_string(),
        ViewportLayerOverride {
            layer: "WALLS".to_string(),
            rgb: Some(0x0000_FF00),
            ..Default::default()
        },
    );
    PaperSpaceCompiler::new().compose_with_overrides(
        &vp_snap,
        "",
        &model_scene,
        &mut paper_scene,
        &PaperSpaceOptions {
            respect_layer_overrides: true,
            perspective: true,
            ..Default::default()
        },
        None,
        &ov_map,
    );
    assert_eq!(paper_scene.items.len(), 1);
    assert_eq!(paper_scene.items[0].projection.as_deref(), Some("Perspective"));
    assert_eq!(paper_scene.items[0].paint.argb, 0xFF00_FF00);
}

#[test]
fn review_fixes_clips_cache_projection_svg_hit_testing_and_geometry_safety() {
    use netdxf_shadow::{Affine3, Bounds2, ObjectId, ShadowObject, ShadowObjectKind, ShadowSnapshot, ShadowValue, Vec3};
    use netdxf_shadow_geometry::{
        CadContour, CadFillRule, CadGeometry, CadHatchIslandStyle, CadImage, CadOccurrence,
        CadPatternLine, CadScene, CadStyle, CadText, Curve3, HatchIslandOptions,
        HatchIslandResolver, HatchPatternGenerator, HatchPatternOptions, IEntityProjector,
        LineCurve, SpatialIndex, StandardEntityProjector,
    };
    use netdxf_shadow_rendering::{
        ITextLayoutEngine, PaperItemProjection, PaperSpaceCompiler, PaperSpaceOptions,
        PaperViewportProjection, PerspectiveCamera, PerspectiveFieldOfView,
        PerspectiveItemProjection, PerspectiveOptions, RenderClip, RenderCompileOptions,
        RenderCompiler, RenderContour, RenderFrame, RenderHitTesting, RenderItem, RenderPaint,
        RenderRegion, RenderScene, RichText, RichTextLayoutResult, RichTextParseOptions,
        RichTextStyle, StrokePattern, SvgRenderBackend, TextRunMetrics, Viewport,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    // 1. Multi-contour clip: SVG emits single evenodd path and hit-testing honors disjoint island + hole
    let outer = vec![
        Vec3::xy(0.0, 0.0),
        Vec3::xy(100.0, 0.0),
        Vec3::xy(100.0, 100.0),
        Vec3::xy(0.0, 100.0),
    ];
    let hole = vec![
        Vec3::xy(30.0, 30.0),
        Vec3::xy(70.0, 30.0),
        Vec3::xy(70.0, 70.0),
        Vec3::xy(30.0, 70.0),
    ];
    let island = vec![
        Vec3::xy(120.0, 0.0),
        Vec3::xy(150.0, 0.0),
        Vec3::xy(150.0, 50.0),
        Vec3::xy(120.0, 50.0),
    ];
    let multi_clip = RenderClip {
        bounds: Bounds2::new(0.0, 0.0, 150.0, 100.0),
        polygon: outer.clone(),
        contours: vec![
            RenderContour { points: outer, closed: true },
            RenderContour { points: hole, closed: true },
            RenderContour { points: island, closed: true },
        ],
        inverted: false,
    };
    assert!(RenderHitTesting::contains_clip(&multi_clip, Vec3::xy(10.0, 10.0)));
    assert!(!RenderHitTesting::contains_clip(&multi_clip, Vec3::xy(50.0, 50.0)));
    assert!(RenderHitTesting::contains_clip(&multi_clip, Vec3::xy(135.0, 25.0)));

    let clip_scene = RenderScene {
        document_id: "mc".into(),
        revision: 1,
        layout: "Model".into(),
        items: vec![RenderItem {
            key: "mc1".into(),
            entity: ObjectId::new("E:mc1"),
            paint: RenderPaint { argb: 0xFFFF_0000, lineweight: 0.25, ..Default::default() },
            contours: vec![RenderContour {
                points: vec![Vec3::xy(0.0, 25.0), Vec3::xy(150.0, 25.0)],
                closed: false,
            }],
            clips: vec![multi_clip],
            bounds: Bounds2::new(0.0, 25.0, 150.0, 25.0),
            ..Default::default()
        }],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 150.0, 100.0),
        scene_generation: 0,
    };
    let clip_frame = RenderFrame {
        viewport: Viewport { width: 200.0, height: 200.0, center: Vec3::xy(75.0, 50.0), zoom: 1.0, rotation: 0.0 },
        ..Default::default()
    };
    let clip_svg = SvgRenderBackend.render_svg_string(&clip_scene, &clip_frame);
    assert_eq!(clip_svg.matches("<clipPath ").count(), 1);
    assert!(clip_svg.contains("clip-rule=\"evenodd\""));

    // 2. RenderCompiler cache: engine_id/revision invalidation, non-caching of truncated items, monotonic generation
    struct CustomTextEngine {
        id: &'static str,
        rev: i64,
        scale: f64,
    }
    impl ITextLayoutEngine for CustomTextEngine {
        fn engine_id(&self) -> &'static str { self.id }
        fn revision(&self) -> i64 { self.rev }
        fn measure_run(&self, text: &str, style: &RichTextStyle) -> TextRunMetrics {
            TextRunMetrics {
                width: text.chars().count() as f64 * style.height * self.scale,
                ascent: style.height * 0.8,
                descent: style.height * 0.2,
            }
        }
    }
    let multi_text_occ = CadOccurrence {
        key: "occ-mt".into(),
        entity: ObjectId::new("E:mt"),
        insert_path: Vec::new(),
        transform: Affine3::IDENTITY,
        style: CadStyle { layer: "0".into(), argb: 0xFFFF_FFFF, lineweight: 0.25, visible: true, ..Default::default() },
        geometry: CadGeometry {
            texts: vec![
                CadText { content: "FIRST".into(), origin: Vec3::ZERO, x_axis: Vec3::UNIT_X, y_axis: Vec3::UNIT_Y, height: 10.0, width_factor: 1.0, ..Default::default() },
                CadText { content: "SECOND".into(), origin: Vec3::xy(0.0, 20.0), x_axis: Vec3::UNIT_X, y_axis: Vec3::UNIT_Y, height: 10.0, width_factor: 1.0, ..Default::default() },
            ],
            ..Default::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 50.0, 30.0),
        components: Vec::new(),
        clip_polygons: Vec::new(),
        clip_inversions: Vec::new(),
    };
    let cad_scene = CadScene {
        document_id: "cache-test".into(),
        revision: 1,
        layout: "Model".into(),
        occurrences: vec![multi_text_occ],
        bounds: Bounds2::new(0.0, 0.0, 50.0, 30.0),
    };
    let mut rc = RenderCompiler::new();
    let e1 = CustomTextEngine { id: "engine-a", rev: 1, scale: 0.5 };
    let e2 = CustomTextEngine { id: "engine-b", rev: 1, scale: 1.0 };
    // First compile with maximum_items=1 truncates the second sibling text; must NOT be cached
    let trunc_opts = RenderCompileOptions { maximum_items: 1, ..Default::default() };
    let s_trunc = rc.compile_with_text_engine(&cad_scene, &trunc_opts, &e1);
    assert_eq!(s_trunc.items.len(), 1);
    // Next compile with full budget must return BOTH items (not stale truncated 1-item entry)
    let full_opts = RenderCompileOptions::default();
    let s_full1 = rc.compile_with_text_engine(&cad_scene, &full_opts, &e1);
    assert_eq!(s_full1.items.len(), 2);
    let w1 = s_full1.items[0].text_layout.as_ref().unwrap().bounds.width();
    // Switching text engine id must invalidate cache and re-measure wider bounds
    let s_full2 = rc.compile_with_text_engine(&cad_scene, &full_opts, &e2);
    let w2 = s_full2.items[0].text_layout.as_ref().unwrap().bounds.width();
    assert!(w2 > w1 * 1.5, "engine_id change must invalidate cached text layout");
    assert!(s_full2.scene_generation > s_full1.scene_generation && s_full1.scene_generation > s_trunc.scene_generation);

    // 3. PaperSpaceCompiler respects options.perspective=false, ViewHeight default, and film_height_millimeters
    let root_id = ObjectId::new("O:Document");
    let vp_id = ObjectId::new("E:VP:P");
    let mut doc_obj = ShadowObject::new(root_id.clone(), "netDxf.DxfDocument");
    doc_obj.kind = ShadowObjectKind::DOCUMENT;
    let mut vp_obj = ShadowObject::new(vp_id.clone(), "netDxf.Entities.Viewport");
    vp_obj.kind = ShadowObjectKind::ENTITY;
    vp_obj.properties.insert("Stacking".into(), ShadowValue::from_f64(2.0));
    vp_obj.properties.insert("Id".into(), ShadowValue::from_f64(2.0));
    vp_obj.properties.insert("Status".into(), ShadowValue::from_f64(1.0));
    vp_obj.properties.insert("Center".into(), ShadowValue::from_vec3(Vec3::xy(50.0, 50.0), false));
    vp_obj.properties.insert("Width".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("Height".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("ViewHeight".into(), ShadowValue::from_f64(100.0));
    vp_obj.properties.insert("LensLength".into(), ShadowValue::from_f64(50.0));
    vp_obj.properties.insert("ViewDirection".into(), ShadowValue::from_vec3(Vec3::new(0.0, 0.0, 100.0), false));
    let mut objs = BTreeMap::new();
    objs.insert(root_id.clone(), Arc::new(doc_obj));
    objs.insert(vp_id.clone(), Arc::new(vp_obj));
    let mut eids = BTreeSet::new();
    eids.insert(vp_id);
    let vp_snap = ShadowSnapshot::new("p-opt", 1, root_id, objs, eids, Vec::new());

    let ortho_vps = PaperSpaceCompiler::new().read_layout_viewports_with_options(
        &vp_snap, "", 4, &PaperSpaceOptions::default(),
    );
    assert!(ortho_vps[0].projection.perspective.is_none(), "options.perspective=false must disable perspective");
    let def_persp_vps = PaperSpaceCompiler::new().read_layout_viewports_with_options(
        &vp_snap, "", 4, &PaperSpaceOptions { perspective: true, ..Default::default() },
    );
    assert!((def_persp_vps[0].projection.scale - 1.0).abs() < 1e-6, "default perspective_fov must honor ViewHeight");
    let film36_vps = PaperSpaceCompiler::new().read_layout_viewports_with_options(
        &vp_snap, "", 4, &PaperSpaceOptions {
            perspective: true,
            perspective_fov: PerspectiveFieldOfView::LensLength,
            film_height_millimeters: 36.0,
            ..Default::default()
        },
    );
    // eye_dist=100, film=36, lens=50 -> view_height=72 -> scale=100/72
    assert!((film36_vps[0].projection.scale - (100.0 / 72.0)).abs() < 1e-6);

    // 4. PerspectiveItemProjection rejects behind-eye image corners & honors principal_point
    let persp_proj = PaperViewportProjection {
        viewport_entity: Some(ObjectId::new("E:VP:1")),
        transform: Affine3::IDENTITY,
        model_to_paper: Affine3::IDENTITY,
        paper_to_model: Affine3::IDENTITY,
        scale: 1.0,
        perspective: Some(PerspectiveCamera {
            eye: Vec3::new(0.0, 0.0, 10.0),
            target: Vec3::ZERO,
            up: Vec3::UNIT_Y,
            options: PerspectiveOptions::default(),
        }),
        principal_point: Some(Vec3::xy(20.0, 10.0)),
        clip: RenderClip {
            bounds: Bounds2::new(-100.0, -100.0, 100.0, 100.0),
            polygon: vec![Vec3::xy(-100.0, -100.0), Vec3::xy(100.0, -100.0), Vec3::xy(100.0, 100.0), Vec3::xy(-100.0, 100.0)],
            contours: Vec::new(),
            inverted: false,
        },
        clip_contours: Vec::new(),
    };
    let behind_eye_img = RenderItem {
        key: "img-behind".into(),
        entity: ObjectId::new("E:img"),
        cad_image: Some(CadImage {
            file_name: "a.png".into(),
            corners: vec![
                Vec3::new(-5.0, -5.0, 0.0),
                Vec3::new(5.0, -5.0, 0.0),
                Vec3::new(5.0, 5.0, 12.0), // behind eye at z=10
                Vec3::new(-5.0, 5.0, 12.0),
            ],
            visible: true,
            ..Default::default()
        }),
        bounds: Bounds2::new(-5.0, -5.0, 5.0, 5.0),
        ..Default::default()
    };
    assert!(
        PerspectiveItemProjection::project(&behind_eye_img, &persp_proj, f64::NEG_INFINITY, f64::INFINITY, false).is_none(),
        "image with corners behind the eye must be rejected instead of exploding"
    );

    // 5. PaperItemProjection computes non-point text bounds & emits text_clip on depth clipping
    let ortho_proj = PaperViewportProjection {
        viewport_entity: Some(ObjectId::new("E:VP:2")),
        transform: Affine3::IDENTITY,
        model_to_paper: Affine3::IDENTITY,
        paper_to_model: Affine3::IDENTITY,
        scale: 1.0,
        perspective: None,
        principal_point: None,
        clip: RenderClip {
            bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
            polygon: vec![Vec3::xy(0.0, 0.0), Vec3::xy(100.0, 0.0), Vec3::xy(100.0, 100.0), Vec3::xy(0.0, 100.0)],
            contours: Vec::new(),
            inverted: false,
        },
        clip_contours: Vec::new(),
    };
    let tilted_text_item = RenderItem {
        key: "txt-depth".into(),
        entity: ObjectId::new("E:t1"),
        text: Some("HELLO".into()),
        cad_text: Some(CadText {
            content: "HELLO".into(),
            origin: Vec3::new(10.0, 10.0, 0.0),
            x_axis: Vec3::new(1.0, 0.0, 1.0), // rises in Z across text width
            y_axis: Vec3::UNIT_Y,
            height: 5.0,
            width_factor: 1.0,
            ..Default::default()
        }),
        text_layout: Some(RichTextLayoutResult {
            bounds: Bounds2::new(0.0, 0.0, 20.0, 5.0),
            ..Default::default()
        }),
        bounds: Bounds2::new(10.0, 10.0, 30.0, 15.0),
        ..Default::default()
    };
    let proj_txt = PaperItemProjection::project(&tilted_text_item, &ortho_proj, -1.0, 10.0)
        .expect("partially depth-clipped text must project");
    assert!(proj_txt.bounds.width() > 5.0, "text bounds must not collapse to a single point");
    assert!(proj_txt.text_clip.is_some(), "depth-clipped text must emit text_clip");

    // 6. SVG dash pattern fallback & phase + XML 1.0 illegal control char stripping
    let dash_scene = RenderScene {
        document_id: "dash".into(),
        revision: 1,
        layout: "Model".into(),
        items: vec![
            RenderItem {
                key: "odd-dash".into(),
                entity: ObjectId::new("E:d1"),
                paint: RenderPaint {
                    argb: 0xFFFF_FFFF,
                    lineweight: 0.25,
                    pattern: Some(StrokePattern { dashes: vec![5.0, 5.0], phase: 0.0 }), // all-positive!
                    gradient: None,
                },
                contours: vec![RenderContour { points: vec![Vec3::xy(0.0, 0.0), Vec3::xy(20.0, 0.0)], closed: false }],
                bounds: Bounds2::new(0.0, 0.0, 20.0, 0.0),
                ..Default::default()
            },
            RenderItem {
                key: "phase-dash".into(),
                entity: ObjectId::new("E:d2"),
                paint: RenderPaint {
                    argb: 0xFFFF_FFFF,
                    lineweight: 0.25,
                    pattern: Some(StrokePattern { dashes: vec![4.0, -2.0], phase: 1.5 }),
                    gradient: None,
                },
                contours: vec![RenderContour { points: vec![Vec3::xy(0.0, 5.0), Vec3::xy(20.0, 5.0)], closed: false }],
                bounds: Bounds2::new(0.0, 5.0, 20.0, 5.0),
                ..Default::default()
            },
            RenderItem {
                key: "ctrl-text".into(),
                entity: ObjectId::new("E:t2"),
                text: Some("A\u{0000}\u{0007}B".into()),
                bounds: Bounds2::new(0.0, 10.0, 10.0, 15.0),
                ..Default::default()
            },
        ],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 20.0, 15.0),
        scene_generation: 0,
    };
    let dash_svg = SvgRenderBackend.render_svg_string(&dash_scene, &clip_frame);
    assert!(dash_svg.contains("stroke-dashoffset=\"-1.50\""), "SVG must emit stroke-dashoffset for pattern phase");
    assert!(dash_svg.contains(">AB</text>"), "SVG must strip XML 1.0 illegal control characters");

    // 7. RenderHitTesting: NonZero fill rule + inverted bounds-only clip
    let cw_outer = vec![Vec3::xy(0.0, 0.0), Vec3::xy(20.0, 0.0), Vec3::xy(20.0, 20.0), Vec3::xy(0.0, 20.0)];
    let cw_inner = vec![Vec3::xy(5.0, 5.0), Vec3::xy(15.0, 5.0), Vec3::xy(15.0, 15.0), Vec3::xy(5.0, 15.0)];
    let nonzero_item = RenderItem {
        key: "nz".into(),
        entity: ObjectId::new("E:nz"),
        regions: vec![RenderRegion {
            contours: vec![
                RenderContour { points: cw_outer, closed: true },
                RenderContour { points: cw_inner, closed: true },
            ],
            fill_rule: CadFillRule::NonZero,
            argb: Some(0xFFFF_0000),
            gradient: None,
            is_background_mask: false,
        }],
        bounds: Bounds2::new(0.0, 0.0, 20.0, 20.0),
        ..Default::default()
    };
    assert!(RenderHitTesting::contains(&nonzero_item, Vec3::xy(10.0, 10.0), 0.1), "NonZero same-winding inner square must be hit");
    let inv_bounds_clip = RenderClip {
        bounds: Bounds2::new(0.0, 0.0, 10.0, 10.0),
        polygon: Vec::new(),
        contours: Vec::new(),
        inverted: true,
    };
    assert!(!RenderHitTesting::contains_clip(&inv_bounds_clip, Vec3::xy(5.0, 5.0)));
    assert!(RenderHitTesting::contains_clip(&inv_bounds_clip, Vec3::xy(15.0, 5.0)));

    // 8. RichText \HNaN / %%000 & strip_mtext_formatting \p...;
    let parsed = RichText::parse_with_mode(
        r"\HNaN;\Hinf;%%000OK",
        RichTextStyle { height: 5.0, ..Default::default() },
        &RichTextParseOptions::default(),
        true,
    );
    assert!(parsed.inlines.iter().all(|inl| inl.style.height.is_finite()));
    let txt_out: String = parsed.inlines.iter().map(|i| i.text.as_str()).collect();
    assert_eq!(txt_out, "OK");
    assert_eq!(netdxf_shadow_geometry::cad_text_projection::strip_mtext_formatting(r"\pxqc;CENTER\PLINE2"), "CENTER\nLINE2");

    // 9. HatchPatternGenerator negative delta.y stagger & huge bounds overflow safety
    let pat = CadPatternLine { origin: Vec3::ZERO, angle: 0.0, delta: Vec3::xy(2.0, -5.0), dashes: vec![3.0, -3.0] };
    let huge_segs = HatchPatternGenerator::generate_line_rows(
        Bounds2::new(0.0, 0.0, 1e30, 1e30),
        &pat,
        &HatchPatternOptions::default(),
    );
    assert!(huge_segs.is_empty());

    // 10. SpatialIndex NaN guard & HatchIslandResolver NaN vertices
    let idx = SpatialIndex::from_bounds([
        (Bounds2::new(f64::NAN, 0.0, 10.0, 10.0), 0),
        (Bounds2::new(0.0, 0.0, 10.0, 10.0), 1),
    ]);
    assert_eq!(idx.len(), 1);
    assert_eq!(idx.query(Bounds2::new(1.0, 1.0, 2.0, 2.0)), vec![1]);
    let nan_contour = CadContour::new(
        vec![
            Curve3::Line(LineCurve { a: Vec3::xy(f64::NAN, 0.0), b: Vec3::xy(10.0, 0.0) }),
            Curve3::Line(LineCurve { a: Vec3::xy(10.0, 0.0), b: Vec3::xy(10.0, 10.0) }),
            Curve3::Line(LineCurve { a: Vec3::xy(10.0, 10.0), b: Vec3::xy(0.0, 10.0) }),
        ],
        true,
    );
    let ok_contour = CadContour::new(
        vec![
            Curve3::Line(LineCurve { a: Vec3::xy(0.0, 0.0), b: Vec3::xy(20.0, 0.0) }),
            Curve3::Line(LineCurve { a: Vec3::xy(20.0, 0.0), b: Vec3::xy(20.0, 20.0) }),
            Curve3::Line(LineCurve { a: Vec3::xy(20.0, 20.0), b: Vec3::xy(0.0, 20.0) }),
            Curve3::Line(LineCurve { a: Vec3::xy(0.0, 20.0), b: Vec3::xy(0.0, 0.0) }),
        ],
        true,
    );
    let _ = HatchIslandResolver::select_contours(&[nan_contour, ok_contour], CadHatchIslandStyle::Outer, &HatchIslandOptions::default());

    // 11. Ole2Frame fallback contour parity (border + 2 diagonal cross lines = 3 contours)
    let ole_id = ObjectId::new("E:OLE1");
    let mut ole_obj = ShadowObject::new(ole_id.clone(), "netDxf.Entities.Ole2Frame");
    ole_obj.kind = ShadowObjectKind::ENTITY;
    ole_obj.properties.insert("UpperLeftCorner".into(), ShadowValue::from_vec3(Vec3::xy(0.0, 10.0), false));
    ole_obj.properties.insert("LowerRightCorner".into(), ShadowValue::from_vec3(Vec3::xy(20.0, 0.0), false));
    let mut ole_objs = BTreeMap::new();
    let ole_root = ObjectId::new("O:Doc");
    ole_objs.insert(ole_root.clone(), Arc::new(ShadowObject::new(ole_root.clone(), "netDxf.DxfDocument")));
    ole_objs.insert(ole_id.clone(), Arc::new(ole_obj));
    let mut ole_eids = BTreeSet::new();
    ole_eids.insert(ole_id.clone());
    let ole_snap = ShadowSnapshot::new("ole", 1, ole_root, ole_objs, ole_eids, Vec::new());
    let ole_geom = StandardEntityProjector.project(&ole_snap, &ole_id).expect("ole fallback geom");
    assert_eq!(ole_geom.contours.len(), 3, "Ole2Frame fallback must emit border + 2 diagonal cross contours");
}

#[test]
fn second_pass_perspective_clip_svg_and_mtext_margin_fixes() {
    use netdxf::entities::{
        EntityObject, MText, MTextBackgroundFill, MTextBackgroundFillFlags,
    };
    use netdxf::{AciColor, DxfDocument, Vector3};
    use netdxf_shadow::{Affine3, Bounds2, ObjectId, Vec3};
    use netdxf_shadow_geometry::{CadImage, CadSceneBuilder, SceneOptions};
    use netdxf_shadow_netdxf::{ShadowCaptureOptions, ShadowSession};
    use netdxf_shadow_rendering::{
        PaperViewportProjection, PerspectiveCamera, PerspectiveItemProjection, PerspectiveOptions,
        RenderClip, RenderCompileOptions, RenderCompiler, RenderContour, RenderFrame, RenderItem,
        RenderPaint, RenderScene, SvgRenderBackend, Viewport,
    };

    let persp_proj = PaperViewportProjection {
        viewport_entity: Some(ObjectId::new("E:VP:P2")),
        transform: Affine3::IDENTITY,
        model_to_paper: Affine3::IDENTITY,
        paper_to_model: Affine3::IDENTITY,
        scale: 1.0,
        perspective: Some(PerspectiveCamera {
            eye: Vec3::new(0.0, 0.0, 10.0),
            target: Vec3::ZERO,
            up: Vec3::UNIT_Y,
            options: PerspectiveOptions::default(),
        }),
        principal_point: Some(Vec3::ZERO),
        clip: RenderClip {
            bounds: Bounds2::new(-100.0, -100.0, 100.0, 100.0),
            polygon: vec![
                Vec3::xy(-100.0, -100.0),
                Vec3::xy(100.0, -100.0),
                Vec3::xy(100.0, 100.0),
                Vec3::xy(-100.0, 100.0),
            ],
            contours: Vec::new(),
            inverted: false,
        },
        clip_contours: Vec::new(),
    };

    // 1. Perspective frustum-clipped raster image: non-inverted clip outside frustum discards image
    let out_of_frustum_poly = vec![
        Vec3::xy(200.0, 200.0),
        Vec3::xy(250.0, 200.0),
        Vec3::xy(250.0, 250.0),
        Vec3::xy(200.0, 250.0),
    ];
    let clipped_img_item = RenderItem {
        key: "img-clipped".into(),
        entity: ObjectId::new("E:img-clip"),
        cad_image: Some(CadImage {
            file_name: "a.png".into(),
            corners: vec![
                Vec3::xy(-10.0, -10.0),
                Vec3::xy(10.0, -10.0),
                Vec3::xy(10.0, 10.0),
                Vec3::xy(-10.0, 10.0),
            ],
            clip_polygon: out_of_frustum_poly.clone(),
            clip_outside: false,
            visible: true,
            ..Default::default()
        }),
        bounds: Bounds2::new(-10.0, -10.0, 10.0, 10.0),
        ..Default::default()
    };
    assert!(
        PerspectiveItemProjection::project(
            &clipped_img_item,
            &persp_proj,
            f64::NEG_INFINITY,
            f64::INFINITY,
            false
        )
        .is_none(),
        "raster image whose non-inverted clip_polygon falls completely outside frustum must be discarded"
    );

    // Inverted image clip outside frustum still preserves the visible image
    let mut inv_img_item = clipped_img_item.clone();
    inv_img_item.cad_image.as_mut().unwrap().clip_outside = true;
    let inv_img_proj = PerspectiveItemProjection::project(
        &inv_img_item,
        &persp_proj,
        f64::NEG_INFINITY,
        f64::INFINITY,
        false,
    )
    .expect("inverted image clip outside frustum must keep visible image");
    assert!(inv_img_proj.cad_image.is_some());

    // 2. Perspective non-inverted XCLIP outside frustum discards the item immediately
    let xclipped_line = RenderItem {
        key: "xclip-line".into(),
        entity: ObjectId::new("E:xl1"),
        contours: vec![RenderContour {
            points: vec![Vec3::xy(-10.0, 0.0), Vec3::xy(10.0, 0.0)],
            closed: false,
        }],
        clips: vec![RenderClip {
            bounds: Bounds2::new(200.0, 200.0, 250.0, 250.0),
            polygon: out_of_frustum_poly.clone(),
            contours: Vec::new(),
            inverted: false,
        }],
        bounds: Bounds2::new(-10.0, 0.0, 10.0, 0.0),
        ..Default::default()
    };
    assert!(
        PerspectiveItemProjection::project(
            &xclipped_line,
            &persp_proj,
            f64::NEG_INFINITY,
            f64::INFINITY,
            false
        )
        .is_none(),
        "item with non-inverted XCLIP completely outside frustum must be discarded"
    );

    let mut inv_xclipped_line = xclipped_line.clone();
    inv_xclipped_line.clips[0].inverted = true;
    assert!(
        PerspectiveItemProjection::project(
            &inv_xclipped_line,
            &persp_proj,
            f64::NEG_INFINITY,
            f64::INFINITY,
            false
        )
        .is_some(),
        "item with inverted XCLIP outside frustum must remain visible"
    );

    // 3. Degenerate RenderClip.contours (<3 pts) falls back to valid RenderClip.polygon in SvgRenderBackend without panicking
    let fallback_clip = RenderClip {
        bounds: Bounds2::new(0.0, 0.0, 50.0, 50.0),
        polygon: vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(50.0, 0.0),
            Vec3::xy(50.0, 50.0),
            Vec3::xy(0.0, 50.0),
        ],
        contours: vec![RenderContour {
            points: vec![Vec3::xy(0.0, 0.0), Vec3::xy(10.0, 0.0)],
            closed: false,
        }],
        inverted: false,
    };
    assert!(fallback_clip.has_polygon_geometry());
    let resolved_contours = fallback_clip.contours();
    assert_eq!(resolved_contours.len(), 1);
    assert_eq!(resolved_contours[0].points.len(), 4);

    let svg_scene = RenderScene {
        document_id: "degen-clip".into(),
        revision: 1,
        layout: "Model".into(),
        items: vec![RenderItem {
            key: "dc1".into(),
            entity: ObjectId::new("E:dc1"),
            paint: RenderPaint {
                argb: 0xFFFF_FFFF,
                lineweight: 0.25,
                ..Default::default()
            },
            contours: vec![RenderContour {
                points: vec![Vec3::xy(0.0, 25.0), Vec3::xy(50.0, 25.0)],
                closed: false,
            }],
            clips: vec![fallback_clip],
            bounds: Bounds2::new(0.0, 25.0, 50.0, 25.0),
            ..Default::default()
        }],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 50.0, 50.0),
        scene_generation: 0,
    };
    let svg_frame = RenderFrame {
        viewport: Viewport {
            width: 100.0,
            height: 100.0,
            center: Vec3::xy(25.0, 25.0),
            zoom: 1.0,
            rotation: 0.0,
        },
        ..Default::default()
    };
    let svg = SvgRenderBackend.render_svg_string(&svg_scene, &svg_frame);
    assert!(
        svg.contains("<clipPath ") && svg.contains("<polygon points="),
        "SvgRenderBackend must fall back to RenderClip.polygon when RenderClip.contours are degenerate"
    );

    // 4. MText ScaleFactor = 1.0 produces tight border and increases monotonically with 1.2 and 3.0
    let mut doc = DxfDocument::new();
    for (handle, y, scale_factor) in [("MT10", 0.0, 1.0), ("MT12", 20.0, 1.2), ("MT30", 40.0, 3.0)] {
        let mut mt = MText::new("MASK", Vector3::new(0.0, y, 0.0), 4.0);
        mt.common.object.handle = Some(handle.into());
        mt.background_fill = Some(MTextBackgroundFill {
            flags: MTextBackgroundFillFlags::USE_DRAWING_WINDOW_COLOR,
            scale_factor,
            color: Some(AciColor::from_cad_index(1)),
            color_name: None,
            transparency: None,
        });
        doc.add_entity(EntityObject::MText(Box::new(mt)));
    }
    let snap = ShadowSession::capture(&doc, "mt-scale", ShadowCaptureOptions::default());
    let cad_scene = CadSceneBuilder::new().build(&snap, &SceneOptions::default());
    let rscene = RenderCompiler::new().compile(&cad_scene, &RenderCompileOptions::default());
    let mask_width = |handle: &str| -> f64 {
        let item = rscene
            .items
            .iter()
            .find(|i| i.entity.as_str() == format!("H:{handle}"))
            .expect("mtext item");
        let pts = &item.regions[0].contours[0].points;
        let min_x = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        max_x - min_x
    };
    let w10 = mask_width("MT10");
    let w12 = mask_width("MT12");
    let w30 = mask_width("MT30");
    assert!(
        w10 < w12 && w12 < w30,
        "MText mask width must increase monotonically from ScaleFactor=1.0 ({w10:.3}) < 1.2 ({w12:.3}) < 3.0 ({w30:.3})"
    );
    assert!(
        ((w12 - w10) - 0.8).abs() < 1e-6,
        "height=4.0, ScaleFactor 1.0->1.2 should add 2 * (4 * 0.2 * 0.5) = 0.8 width, got {:.6}",
        w12 - w10
    );
    assert!(
        ((w30 - w10) - 8.0).abs() < 1e-6,
        "height=4.0, ScaleFactor 1.0->3.0 should add 2 * (4 * 2.0 * 0.5) = 8.0 width, got {:.6}",
        w30 - w10
    );
}
