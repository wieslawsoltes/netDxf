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
