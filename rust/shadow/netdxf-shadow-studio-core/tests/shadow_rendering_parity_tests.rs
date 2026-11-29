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
