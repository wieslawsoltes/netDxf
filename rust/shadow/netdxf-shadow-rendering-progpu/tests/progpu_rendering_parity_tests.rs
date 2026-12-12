use netdxf_shadow::{Bounds2, ObjectId, Vec3};
use netdxf_shadow_geometry::CadFillRule;
use netdxf_shadow_rendering::{
    IRenderBackend, ITextLayoutEngine, RenderContour, RenderFrame, RenderHost, RenderItem,
    RenderPaint, RenderRegion, RenderScene, RichTextStyle, Viewport,
};
use netdxf_shadow_rendering_progpu::{
    clip_polygon_to_rect, ProGpuRenderBackend, ProGpuTextLayoutEngine,
    PROGPU_MAX_PATH_RASTER_EXTENT,
};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;

fn sample_scene() -> RenderScene {
    let mut item = RenderItem {
        key: "item-1".to_string(),
        entity: ObjectId::new("e1"),
        paint: RenderPaint {
            argb: 0xFF38_BDF8,
            lineweight: 1.5,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
        ..RenderItem::default()
    };
    item.contours.push(RenderContour {
        points: vec![
            Vec3::xy(0.0, 0.0),
            Vec3::xy(100.0, 0.0),
            Vec3::xy(100.0, 80.0),
            Vec3::xy(0.0, 80.0),
        ],
        closed: true,
    });
    item.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(10.0, 10.0),
                Vec3::xy(50.0, 10.0),
                Vec3::xy(50.0, 40.0),
                Vec3::xy(10.0, 40.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0xFF22_C55E),
        gradient: None,
        is_background_mask: false,
    });

    RenderScene {
        document_id: "test-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
    }
}

fn sample_frame(scene: &RenderScene) -> RenderFrame {
    let mut vp = Viewport {
        width: 320.0,
        height: 240.0,
        ..Viewport::default()
    };
    vp.fit(scene.bounds, 0.1);
    RenderFrame {
        viewport: vp,
        background_argb: 0xFF20_272F,
        background: 0xFF20_272F,
        selection_color: 0xFF38_BDF8,
        device_pixel_ratio: 1.0,
        scene: None,
        selection: Vec::new(),
        visible_items: Vec::new(),
    }
}

#[test]
fn progpu_and_skia_backends_have_full_render_and_svg_parity() {
    let scene = sample_scene();
    let frame = sample_frame(&scene);

    let progpu = ProGpuRenderBackend::new();
    let skia = SkiaRenderBackend::new();

    assert_eq!(progpu.id(), "progpu");
    assert_eq!(skia.id(), "skia");

    // 1. SVG output parity
    assert_eq!(progpu.render_svg(&scene, &frame), skia.render_svg(&scene, &frame));

    // 2. RGBA8 raster parity (dimensions, format, non-background drawn pixels)
    let p_img = progpu.render(&scene, &frame).expect("progpu render");
    let s_img = skia.render(&scene, &frame).expect("skia render");
    assert_eq!(p_img.width, s_img.width);
    assert_eq!(p_img.height, s_img.height);
    assert_eq!(p_img.format, s_img.format);
    assert_eq!(p_img.bytes.len(), (p_img.width * p_img.height * 4) as usize);

    let p_non_bg = p_img
        .bytes
        .chunks_exact(4)
        .filter(|px| px[0] != 0x20 || px[1] != 0x27 || px[2] != 0x2F)
        .count();
    let s_non_bg = s_img
        .bytes
        .chunks_exact(4)
        .filter(|px| px[0] != 0x20 || px[1] != 0x27 || px[2] != 0x2F)
        .count();
    assert!(p_non_bg > 500, "ProGPU should draw filled & stroked geometry, got {p_non_bg}");
    assert!(s_non_bg > 500, "Skia should draw filled & stroked geometry, got {s_non_bg}");

    // 3. RenderHost lists both progpu and skia alongside svg
    let host = RenderHost::new(Box::new(ProGpuRenderBackend::new()));
    assert_eq!(host.backend().id(), "progpu");
    let backends = host.backends();
    assert!(backends.contains(&"progpu"));
    assert!(backends.contains(&"skia"));
    assert!(backends.contains(&"svg"));
}

#[test]
fn progpu_batch_compiler_clips_oversized_fills_within_atlas_limit() {
    let scene = sample_scene();
    let mut frame = sample_frame(&scene);
    // Zoom deeply so the 40x30 fill spans > 4092px on screen (40 * 200 = 8000px).
    frame.viewport.center = Vec3::xy(30.0, 25.0);
    frame.viewport.zoom = 200.0;

    let progpu = ProGpuRenderBackend::new();
    let batches = progpu.compile_batches(&scene, &frame);
    assert_eq!(batches.stats.oversized_fills_clipped, 1);
    assert_eq!(batches.fills.len(), 1);
    assert!(batches.fills[0].was_viewport_clipped);
    for contour in &batches.fills[0].contours {
        for &(x, y) in contour {
            assert!(
                x >= -4.1 && x <= frame.viewport.width + 4.1,
                "clipped x out of viewport: {x}"
            );
            assert!(
                y >= -4.1 && y <= frame.viewport.height + 4.1,
                "clipped y out of viewport: {y}"
            );
        }
    }
    const _: () = assert!(PROGPU_MAX_PATH_RASTER_EXTENT < 4092.0);
}

#[test]
fn sutherland_hodgman_clips_huge_square_cleanly() {
    let huge = vec![
        (-50_000.0, -50_000.0),
        (50_000.0, -50_000.0),
        (50_000.0, 50_000.0),
        (-50_000.0, 50_000.0),
    ];
    let clipped = clip_polygon_to_rect(&huge, 0.0, 0.0, 800.0, 600.0);
    assert_eq!(clipped.len(), 4);
    for (x, y) in clipped {
        assert!((0.0..=800.0).contains(&x));
        assert!((0.0..=600.0).contains(&y));
    }
}

#[test]
fn progpu_text_layout_engine_caches_metrics() {
    let engine = ProGpuTextLayoutEngine::new();
    let style = RichTextStyle::default();
    let m1 = engine.measure_run("PIPING-A101", &style);
    let m2 = engine.measure_run("PIPING-A101", &style);
    assert_eq!(m1, m2);
    assert!(m1.width > 0.0);
    let stats = engine.statistics();
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.entries, 1);
}

#[test]
fn progpu_and_skia_render_gradients_item_filled_and_concave_even_odd_regions() {
    use netdxf_shadow::Affine3;
    use netdxf_shadow_geometry::CadGradient;

    let grad = CadGradient {
        kind: "Spherical".to_string(),
        color1: 0xFFFF_CC00,
        color2: 0xFF00_66FF,
        shift: 0.0,
        frame: Affine3 {
            x: Vec3::new(60.0, 0.0, 0.0),
            y: Vec3::new(0.0, 60.0, 0.0),
            z: Vec3::new(0.0, 0.0, 1.0),
            translation: Vec3::xy(10.0, 10.0),
        },
    };

    // Concave outer polygon with inner hole (EvenOdd) + gradient + item.filled solid triangle
    let mut item = RenderItem {
        key: "grad-hole".to_string(),
        entity: ObjectId::new("gh1"),
        paint: RenderPaint {
            argb: 0xFFEF_4444,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        filled: true,
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
        ..RenderItem::default()
    };
    item.contours.push(RenderContour {
        points: vec![
            Vec3::xy(75.0, 10.0),
            Vec3::xy(95.0, 10.0),
            Vec3::xy(85.0, 70.0),
        ],
        closed: true,
    });
    item.regions.push(RenderRegion {
        contours: vec![
            RenderContour {
                points: vec![
                    Vec3::xy(10.0, 10.0),
                    Vec3::xy(70.0, 10.0),
                    Vec3::xy(70.0, 70.0),
                    Vec3::xy(10.0, 70.0),
                ],
                closed: true,
            },
            RenderContour {
                points: vec![
                    Vec3::xy(25.0, 25.0),
                    Vec3::xy(55.0, 25.0),
                    Vec3::xy(55.0, 55.0),
                    Vec3::xy(25.0, 55.0),
                ],
                closed: true,
            },
        ],
        fill_rule: CadFillRule::EvenOdd,
        argb: None,
        gradient: Some(grad),
        is_background_mask: false,
    });

    let scene = RenderScene {
        document_id: "grad-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
    };
    let frame = sample_frame(&scene);

    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    // Verify center of the EvenOdd hole stays background color in both backends
    let cx = (frame.viewport.world_to_screen(Vec3::xy(40.0, 40.0)).x as u32).min(p_img.width - 1);
    let cy = (frame.viewport.world_to_screen(Vec3::xy(40.0, 40.0)).y as u32).min(p_img.height - 1);
    let idx = ((cy * p_img.width + cx) * 4) as usize;
    assert_eq!(&p_img.bytes[idx..idx + 3], &[0x20, 0x27, 0x2F], "ProGPU EvenOdd hole must stay background");
    assert_eq!(&s_img.bytes[idx..idx + 3], &[0x20, 0x27, 0x2F], "Skia EvenOdd hole must stay background");

    // Verify gradient ring pixel (18, 40) is non-background in both backends
    let gx = (frame.viewport.world_to_screen(Vec3::xy(18.0, 40.0)).x as u32).min(p_img.width - 1);
    let gy = (frame.viewport.world_to_screen(Vec3::xy(18.0, 40.0)).y as u32).min(p_img.height - 1);
    let gidx = ((gy * p_img.width + gx) * 4) as usize;
    assert_ne!(&p_img.bytes[gidx..gidx + 3], &[0x20, 0x27, 0x2F], "ProGPU gradient ring must render");
    assert_ne!(&s_img.bytes[gidx..gidx + 3], &[0x20, 0x27, 0x2F], "Skia gradient ring must render");

    // Verify item.filled triangle interior (85, 30) is red in both backends
    let tx = (frame.viewport.world_to_screen(Vec3::xy(85.0, 30.0)).x as u32).min(p_img.width - 1);
    let ty = (frame.viewport.world_to_screen(Vec3::xy(85.0, 30.0)).y as u32).min(p_img.height - 1);
    let tidx = ((ty * p_img.width + tx) * 4) as usize;
    assert_eq!(&p_img.bytes[tidx..tidx + 3], &[0xEF, 0x44, 0x44], "ProGPU item.filled triangle must fill red");
    assert_eq!(&s_img.bytes[tidx..tidx + 3], &[0xEF, 0x44, 0x44], "Skia item.filled triangle must fill red");
}

#[test]
fn round3_clip_polygon_into_matches_allocating_version() {
    let poly = [
        (-50.0, 20.0),
        (120.0, -30.0),
        (160.0, 140.0),
        (10.0, 130.0),
    ];
    let expected = clip_polygon_to_rect(&poly, 0.0, 0.0, 100.0, 100.0);
    let mut a = Vec::new();
    let mut b = Vec::new();
    let ok = netdxf_shadow_rendering_progpu::clip_polygon_to_rect_into(
        &poly, 0.0, 0.0, 100.0, 100.0, &mut a, &mut b,
    );
    assert!(ok);
    assert_eq!(a, expected);
}

#[test]
fn round4_progpu_screen_space_stroke_width_inverted_clip_and_text_raster() {
    use netdxf_shadow_geometry::CadText;
    use netdxf_shadow_rendering::RenderClip;

    // 1. Stroke width is screen-space mm-to-px, NOT multiplied by viewport zoom!
    let mut item = RenderItem {
        key: "stroke-zoom".to_string(),
        entity: ObjectId::new("sz1"),
        paint: RenderPaint {
            argb: 0xFFFF_0000,
            lineweight: 0.35,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    item.contours.push(RenderContour {
        points: vec![Vec3::xy(0.0, 50.0), Vec3::xy(100.0, 50.0)],
        closed: false,
    });
    let scene = RenderScene {
        document_id: "lw-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
    };
    let mut frame_lo = sample_frame(&scene);
    frame_lo.viewport.zoom = 1.0;
    let mut frame_hi = sample_frame(&scene);
    frame_hi.viewport.zoom = 50.0;

    let progpu = ProGpuRenderBackend::new();
    let b_lo = progpu.compile_batches(&scene, &frame_lo);
    let b_hi = progpu.compile_batches(&scene, &frame_hi);
    assert_eq!(b_lo.strokes.len(), 1);
    assert_eq!(b_hi.strokes.len(), 1);
    let expected_px = ((0.35_f64 * 96.0 / 25.4).clamp(1.0, 6.0) * 10.0).round() * 0.1;
    assert!((b_lo.strokes[0].stroke_width - expected_px).abs() < 1e-6);
    assert!(
        (b_hi.strokes[0].stroke_width - expected_px).abs() < 1e-6,
        "stroke width must stay invariant under zoom"
    );

    // 2. Inverted polygonal clip cuts out the interior while drawing outside it in both ProGPU & Skia
    let mut clipped_fill = RenderItem {
        key: "inv-clip".to_string(),
        entity: ObjectId::new("ic1"),
        paint: RenderPaint {
            argb: 0xFF22_C55E,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    clipped_fill.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(0.0, 0.0),
                Vec3::xy(100.0, 0.0),
                Vec3::xy(100.0, 100.0),
                Vec3::xy(0.0, 100.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0xFF22_C55E),
        gradient: None,
        is_background_mask: false,
    });
    clipped_fill.clips.push(RenderClip {
        bounds: Bounds2::new(30.0, 30.0, 70.0, 70.0),
        polygon: vec![
            Vec3::xy(30.0, 30.0),
            Vec3::xy(70.0, 30.0),
            Vec3::xy(70.0, 70.0),
            Vec3::xy(30.0, 70.0),
        ],
        inverted: true,
    });
    let inv_scene = RenderScene {
        document_id: "inv-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![clipped_fill],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
    };
    let inv_frame = sample_frame(&inv_scene);
    let p_img = progpu.render(&inv_scene, &inv_frame).expect("progpu inv");
    let s_img = SkiaRenderBackend::new()
        .render(&inv_scene, &inv_frame)
        .expect("skia inv");

    // Center (50, 50) is inside the inverted hole -> must remain background
    let cx = (inv_frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).x as u32)
        .min(p_img.width - 1);
    let cy = (inv_frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).y as u32)
        .min(p_img.height - 1);
    let cidx = ((cy * p_img.width + cx) * 4) as usize;
    assert_eq!(&p_img.bytes[cidx..cidx + 3], &[0x20, 0x27, 0x2F]);
    assert_eq!(&s_img.bytes[cidx..cidx + 3], &[0x20, 0x27, 0x2F]);

    // Outer corner (10, 10) is outside the inverted hole -> must be filled green
    let ox = (inv_frame.viewport.world_to_screen(Vec3::xy(10.0, 10.0)).x as u32)
        .min(p_img.width - 1);
    let oy = (inv_frame.viewport.world_to_screen(Vec3::xy(10.0, 10.0)).y as u32)
        .min(p_img.height - 1);
    let oidx = ((oy * p_img.width + ox) * 4) as usize;
    assert_eq!(&p_img.bytes[oidx..oidx + 3], &[0x22, 0xC5, 0x5E]);
    assert_eq!(&s_img.bytes[oidx..oidx + 3], &[0x22, 0xC5, 0x5E]);

    // 3. ProGPU vector text rasterizer draws pixels for text_runs
    let text_item = RenderItem {
        key: "txt-1".to_string(),
        entity: ObjectId::new("t1"),
        paint: RenderPaint {
            argb: 0xFFFF_FFFF,
            lineweight: 0.25,
            ..RenderPaint::default()
        },
        text: Some("ABC123".to_string()),
        cad_text: Some(CadText {
            content: "ABC123".to_string(),
            origin: Vec3::xy(10.0, 40.0),
            x_axis: Vec3::UNIT_X,
            y_axis: Vec3::UNIT_Y,
            height: 15.0,
            width_factor: 1.0,
            ..CadText::default()
        }),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
        ..RenderItem::default()
    };
    let text_scene = RenderScene {
        document_id: "txt-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![text_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
    };
    let text_frame = sample_frame(&text_scene);
    let t_img = progpu.render(&text_scene, &text_frame).expect("progpu text");
    let lit = t_img
        .bytes
        .chunks_exact(4)
        .filter(|px| px[0] != 0x20 || px[1] != 0x27 || px[2] != 0x2F)
        .count();
    assert!(lit > 20, "ProGPU text fallback must draw glyph strokes, got {lit} px");
}

#[test]
fn round4_skia_renders_cad_image_quad_with_clip_outside_and_filter() {
    use netdxf_shadow_geometry::CadImage;

    let img_item = RenderItem {
        key: "img-1".to_string(),
        entity: ObjectId::new("img1"),
        paint: RenderPaint {
            argb: 0xFFAA_BBCC,
            lineweight: 0.25,
            ..RenderPaint::default()
        },
        cad_image: Some(CadImage {
            file_name: "plan.png".to_string(),
            corners: vec![
                Vec3::xy(10.0, 10.0),
                Vec3::xy(90.0, 10.0),
                Vec3::xy(90.0, 70.0),
                Vec3::xy(10.0, 70.0),
            ],
            clip_polygon: vec![
                Vec3::xy(35.0, 25.0),
                Vec3::xy(65.0, 25.0),
                Vec3::xy(65.0, 55.0),
                Vec3::xy(35.0, 55.0),
            ],
            clip_outside: true,
            brightness: 65,
            contrast: 60,
            fade: 10,
            visible: true,
        }),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
        ..RenderItem::default()
    };
    let scene = RenderScene {
        document_id: "img-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![img_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 80.0),
    };
    struct StaticImgResolver;
    impl netdxf_shadow_rendering_skia::ISkiaImageResolver for StaticImgResolver {
        fn resolve_rgba(&self, file_name: &str) -> Option<(u32, u32, Vec<u8>)> {
            if file_name == "plan.png" {
                let mut rgba = Vec::with_capacity(4 * 4 * 4);
                for _ in 0..16 {
                    rgba.extend_from_slice(&[0xEE, 0x66, 0x22, 0xFF]);
                }
                Some((4, 4, rgba))
            } else {
                None
            }
        }
    }

    let frame = sample_frame(&scene);
    let out = SkiaRenderBackend::new()
        .with_image_resolver(Box::new(StaticImgResolver))
        .render(&scene, &frame)
        .expect("skia cad_image render");
    let non_bg = out
        .bytes
        .chunks_exact(4)
        .filter(|px| px[0] != 0x20 || px[1] != 0x27 || px[2] != 0x2F)
        .count();
    assert!(non_bg > 100, "Skia backend should draw cad_image quad, got {non_bg} px");
}
