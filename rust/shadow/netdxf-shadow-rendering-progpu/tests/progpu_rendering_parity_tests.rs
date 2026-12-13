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
        scene_generation: 0,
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
        scene_generation: 0,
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
        scene_generation: 0,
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
        contours: Vec::new(),
        inverted: true,
    });
    let inv_scene = RenderScene {
        document_id: "inv-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![clipped_fill],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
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
        scene_generation: 0,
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
        scene_generation: 0,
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

#[test]
fn progpu_and_skia_preserve_transparent_background_and_fade_to_transparent_gradient() {
    use netdxf_shadow::Affine3;
    use netdxf_shadow_geometry::CadGradient;

    let grad = CadGradient {
        kind: "Linear".to_string(),
        color1: 0xFFFF_0000,
        color2: 0x00FF_0000,
        shift: 0.0,
        frame: Affine3 {
            x: Vec3::new(50.0, 0.0, 0.0),
            y: Vec3::new(0.0, 100.0, 0.0),
            z: Vec3::new(0.0, 0.0, 1.0),
            translation: Vec3::xy(0.0, 0.0),
        },
    };
    let mut grad_item = RenderItem {
        key: "fade-grad".to_string(),
        entity: ObjectId::new("fg1"),
        paint: RenderPaint {
            argb: 0xFFFF_FFFF,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    grad_item.regions.push(RenderRegion {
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
        argb: None,
        gradient: Some(grad),
        is_background_mask: false,
    });
    // Legacy 24-bit non-zero RGB stroke should still be promoted to opaque
    let mut rgb24_item = RenderItem {
        key: "rgb24".to_string(),
        entity: ObjectId::new("r24"),
        paint: RenderPaint {
            argb: 0x0000_FF00,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(10.0, 10.0, 90.0, 10.0),
        ..RenderItem::default()
    };
    rgb24_item.contours.push(RenderContour {
        points: vec![Vec3::xy(10.0, 10.0), Vec3::xy(90.0, 10.0)],
        closed: false,
    });

    let scene = RenderScene {
        document_id: "trans-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![grad_item, rgb24_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let mut frame = sample_frame(&scene);
    frame.background_argb = 0x0000_0000;
    frame.background = 0x0000_0000;

    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    // Top-left corner outside geometry must stay fully transparent [0, 0, 0, 0]
    assert_eq!(&p_img.bytes[0..4], &[0, 0, 0, 0]);
    assert_eq!(&s_img.bytes[0..4], &[0, 0, 0, 0]);

    // Right half of fade-to-transparent gradient (x=80, y=50, t=1.0 clamped) must stay fully transparent
    let rx = (frame.viewport.world_to_screen(Vec3::xy(80.0, 50.0)).x as u32).min(p_img.width - 1);
    let ry = (frame.viewport.world_to_screen(Vec3::xy(80.0, 50.0)).y as u32).min(p_img.height - 1);
    let ridx = ((ry * p_img.width + rx) * 4) as usize;
    assert_eq!(p_img.bytes[ridx + 3], 0, "ProGPU fade-to-transparent stop must stay alpha=0");
    assert_eq!(s_img.bytes[ridx + 3], 0, "Skia fade-to-transparent stop must stay alpha=0");

    // Legacy 24-bit green line at (50, 10) must be visible opaque green
    let gx = (frame.viewport.world_to_screen(Vec3::xy(50.0, 10.0)).x as u32).min(p_img.width - 1);
    let gy = (frame.viewport.world_to_screen(Vec3::xy(50.0, 10.0)).y as u32).min(p_img.height - 1);
    let gidx = ((gy * p_img.width + gx) * 4) as usize;
    assert_eq!(&p_img.bytes[gidx..gidx + 4], &[0x00, 0xFF, 0x00, 0xFF]);
    assert_eq!(&s_img.bytes[gidx..gidx + 4], &[0x00, 0xFF, 0x00, 0xFF]);
}

#[test]
fn progpu_and_skia_background_mask_uses_live_opaque_background_argb() {
    let mut red_bg_fill = RenderItem {
        key: "red-under".to_string(),
        entity: ObjectId::new("ru1"),
        paint: RenderPaint {
            argb: 0xFFFF_0000,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    red_bg_fill.regions.push(RenderRegion {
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
        argb: Some(0xFFFF_0000),
        gradient: None,
        is_background_mask: false,
    });

    // Translucent item (locked layer alpha=0x80) with stale compile-time #181A1F background mask
    let mut mask_item = RenderItem {
        key: "wipeout".to_string(),
        entity: ObjectId::new("w1"),
        paint: RenderPaint {
            argb: 0x80FF_FFFF,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(20.0, 20.0, 80.0, 80.0),
        ..RenderItem::default()
    };
    mask_item.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(20.0, 20.0),
                Vec3::xy(80.0, 20.0),
                Vec3::xy(80.0, 80.0),
                Vec3::xy(20.0, 80.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0xFF18_1A1F),
        gradient: None,
        is_background_mask: true,
    });

    let scene = RenderScene {
        document_id: "mask-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![red_bg_fill, mask_item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let mut frame = sample_frame(&scene);
    frame.background_argb = 0xFF33_4455;
    frame.background = 0xFF33_4455;

    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    let cx = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).x as u32).min(p_img.width - 1);
    let cy = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).y as u32).min(p_img.height - 1);
    let idx = ((cy * p_img.width + cx) * 4) as usize;
    assert_eq!(
        &p_img.bytes[idx..idx + 4],
        &[0x33, 0x44, 0x55, 0xFF],
        "ProGPU mask must paint opaque live background_argb"
    );
    assert_eq!(
        &s_img.bytes[idx..idx + 4],
        &[0x33, 0x44, 0x55, 0xFF],
        "Skia mask must paint opaque live background_argb"
    );
}

#[test]
fn progpu_rasterize_obeys_painters_order_and_deterministic_stroke_batches() {
    // Item 0: red horizontal stroke across y=50
    let mut early_stroke = RenderItem {
        key: "early-stroke".to_string(),
        entity: ObjectId::new("es1"),
        paint: RenderPaint {
            argb: 0xFFFF_0000,
            lineweight: 2.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 45.0, 100.0, 55.0),
        ..RenderItem::default()
    };
    early_stroke.contours.push(RenderContour {
        points: vec![Vec3::xy(0.0, 50.0), Vec3::xy(100.0, 50.0)],
        closed: false,
    });

    // Item 1: opaque green square covering (20..80, 20..80) on TOP of early_stroke
    let mut middle_fill = RenderItem {
        key: "middle-fill".to_string(),
        entity: ObjectId::new("mf1"),
        paint: RenderPaint {
            argb: 0xFF00_FF00,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(20.0, 20.0, 80.0, 80.0),
        ..RenderItem::default()
    };
    middle_fill.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(20.0, 20.0),
                Vec3::xy(80.0, 20.0),
                Vec3::xy(80.0, 80.0),
                Vec3::xy(20.0, 80.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0xFF00_FF00),
        gradient: None,
        is_background_mask: false,
    });

    // Item 2: blue vertical stroke across x=50 on TOP of middle_fill
    let mut late_stroke = RenderItem {
        key: "late-stroke".to_string(),
        entity: ObjectId::new("ls1"),
        paint: RenderPaint {
            argb: 0xFF00_00FF,
            lineweight: 2.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(45.0, 0.0, 55.0, 100.0),
        ..RenderItem::default()
    };
    late_stroke.contours.push(RenderContour {
        points: vec![Vec3::xy(50.0, 0.0), Vec3::xy(50.0, 100.0)],
        closed: false,
    });

    let scene = RenderScene {
        document_id: "order-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![early_stroke, middle_fill, late_stroke],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let frame = sample_frame(&scene);
    let progpu = ProGpuRenderBackend::new();

    // compile_batches stroke ordering must be deterministic (first-seen insertion order)
    let b1 = progpu.compile_batches(&scene, &frame);
    let b2 = progpu.compile_batches(&scene, &frame);
    assert_eq!(b1.strokes.len(), 2);
    assert_eq!(b1.strokes[0].argb, 0xFFFF_0000);
    assert_eq!(b1.strokes[1].argb, 0xFF00_00FF);
    assert_eq!(b1.strokes, b2.strokes);

    let p_img = progpu.render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    // At (30, 50), middle_fill must cover early_stroke -> green!
    let gx = (frame.viewport.world_to_screen(Vec3::xy(30.0, 50.0)).x as u32).min(p_img.width - 1);
    let gy = (frame.viewport.world_to_screen(Vec3::xy(30.0, 50.0)).y as u32).min(p_img.height - 1);
    let gidx = ((gy * p_img.width + gx) * 4) as usize;
    assert_eq!(&p_img.bytes[gidx..gidx + 3], &[0x00, 0xFF, 0x00]);
    assert_eq!(&s_img.bytes[gidx..gidx + 3], &[0x00, 0xFF, 0x00]);

    // At (50, 50), late_stroke must cover middle_fill -> blue!
    let bx = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).x as u32).min(p_img.width - 1);
    let by = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).y as u32).min(p_img.height - 1);
    let bidx = ((by * p_img.width + bx) * 4) as usize;
    assert_eq!(&p_img.bytes[bidx..bidx + 3], &[0x00, 0x00, 0xFF]);
    assert_eq!(&s_img.bytes[bidx..bidx + 3], &[0x00, 0x00, 0xFF]);
}

#[test]
fn text_layout_engines_respect_width_factor_tracking_and_engine_id() {
    use netdxf_shadow_rendering_skia::SkiaTextLayoutEngine;

    let p_engine = ProGpuTextLayoutEngine::new();
    let s_engine = SkiaTextLayoutEngine::new();
    assert_eq!(p_engine.engine_id(), "progpu");
    assert_eq!(s_engine.engine_id(), "skia");

    let base = RichTextStyle {
        height: 10.0,
        width_factor: 1.0,
        tracking: 1.0,
        ..RichTextStyle::default()
    };
    let wide = RichTextStyle {
        height: 10.0,
        width_factor: 2.0,
        tracking: 1.5,
        ..RichTextStyle::default()
    };

    let pm1 = p_engine.measure_run("ABCD", &base);
    let pm2 = p_engine.measure_run("ABCD", &wide);
    assert!(
        (pm2.width - pm1.width * 3.0).abs() < 1e-6,
        "ProGPU text width must scale by width_factor * tracking"
    );
    assert_eq!(p_engine.statistics().misses, 2);

    let sm1 = s_engine.measure_run("ABCD", &base);
    let sm2 = s_engine.measure_run("ABCD", &wide);
    assert!(
        (sm2.width - sm1.width * 3.0).abs() < 1e-6,
        "Skia text width must scale by width_factor * tracking"
    );
    assert_eq!(s_engine.statistics().misses, 2);
}

#[test]
fn progpu_and_skia_support_multi_contour_even_odd_render_clip() {
    use netdxf_shadow_rendering::RenderClip;

    let mut item = RenderItem {
        key: "multi-clip".to_string(),
        entity: ObjectId::new("mc1"),
        paint: RenderPaint {
            argb: 0xFF22_C55E,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    item.regions.push(RenderRegion {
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
    // Multi-contour clip (outer 10..90, inner hole 35..65) with empty bounds
    item.clips.push(RenderClip {
        bounds: Bounds2::EMPTY,
        polygon: Vec::new(),
        contours: vec![
            RenderContour {
                points: vec![
                    Vec3::xy(10.0, 10.0),
                    Vec3::xy(90.0, 10.0),
                    Vec3::xy(90.0, 90.0),
                    Vec3::xy(10.0, 90.0),
                ],
                closed: true,
            },
            RenderContour {
                points: vec![
                    Vec3::xy(35.0, 35.0),
                    Vec3::xy(65.0, 35.0),
                    Vec3::xy(65.0, 65.0),
                    Vec3::xy(35.0, 65.0),
                ],
                closed: true,
            },
        ],
        inverted: false,
    });

    let scene = RenderScene {
        document_id: "mc-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let frame = sample_frame(&scene);
    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    // Center (50, 50) is inside inner hole -> background
    let cx = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).x as u32).min(p_img.width - 1);
    let cy = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).y as u32).min(p_img.height - 1);
    let cidx = ((cy * p_img.width + cx) * 4) as usize;
    assert_eq!(&p_img.bytes[cidx..cidx + 3], &[0x20, 0x27, 0x2F]);
    assert_eq!(&s_img.bytes[cidx..cidx + 3], &[0x20, 0x27, 0x2F]);

    // Ring point (20, 50) is inside outer and outside hole -> green
    let rx = (frame.viewport.world_to_screen(Vec3::xy(20.0, 50.0)).x as u32).min(p_img.width - 1);
    let ry = (frame.viewport.world_to_screen(Vec3::xy(20.0, 50.0)).y as u32).min(p_img.height - 1);
    let ridx = ((ry * p_img.width + rx) * 4) as usize;
    assert_eq!(&p_img.bytes[ridx..ridx + 3], &[0x22, 0xC5, 0x5E]);
    assert_eq!(&s_img.bytes[ridx..ridx + 3], &[0x22, 0xC5, 0x5E]);
}

#[test]
fn nonzero_translucent_overlap_has_no_double_blended_interior_seam() {
    let mut item = RenderItem {
        key: "nz-overlap".to_string(),
        entity: ObjectId::new("nz1"),
        paint: RenderPaint {
            argb: 0xFFFF_0000,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    // Two overlapping CW rectangles with NonZero fill rule -> interior seam at x=40 and x=60
    item.regions.push(RenderRegion {
        contours: vec![
            RenderContour {
                points: vec![
                    Vec3::xy(10.0, 20.0),
                    Vec3::xy(60.0, 20.0),
                    Vec3::xy(60.0, 80.0),
                    Vec3::xy(10.0, 80.0),
                ],
                closed: true,
            },
            RenderContour {
                points: vec![
                    Vec3::xy(40.0, 20.0),
                    Vec3::xy(90.0, 20.0),
                    Vec3::xy(90.0, 80.0),
                    Vec3::xy(40.0, 80.0),
                ],
                closed: true,
            },
        ],
        fill_rule: CadFillRule::NonZero,
        argb: Some(0x80FF_0000),
        gradient: None,
        is_background_mask: false,
    });
    let scene = RenderScene {
        document_id: "nz-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let frame = sample_frame(&scene);
    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    let sy = (frame.viewport.world_to_screen(Vec3::xy(50.0, 50.0)).y as u32).min(p_img.height - 1);
    let x_left = (frame.viewport.world_to_screen(Vec3::xy(20.0, 50.0)).x as u32).min(p_img.width - 1);
    let x_right = (frame.viewport.world_to_screen(Vec3::xy(80.0, 50.0)).x as u32).min(p_img.width - 1);
    let ref_idx = ((sy * p_img.width + x_left) * 4) as usize;
    let p_ref = &p_img.bytes[ref_idx..ref_idx + 4];
    let s_ref = &s_img.bytes[ref_idx..ref_idx + 4];
    for px in x_left..=x_right {
        let idx = ((sy * p_img.width + px) * 4) as usize;
        assert_eq!(
            &p_img.bytes[idx..idx + 4],
            p_ref,
            "ProGPU translucent NonZero fill must have uniform pixels across interior seams (x={px})"
        );
        assert_eq!(
            &s_img.bytes[idx..idx + 4],
            s_ref,
            "Skia translucent NonZero fill must have uniform pixels across interior seams (x={px})"
        );
    }
}

#[test]
fn aet_half_open_scanline_has_no_dropout_at_half_integer_vertex_y() {
    let vp = Viewport {
        width: 100.0,
        height: 100.0,
        center: Vec3::xy(50.0, 50.0),
        zoom: 1.0,
        rotation: 0.0,
    };
    // Screen-space triangle with left vertex at exact scanline center y = 20.5:
    // (80, 10) -> (10, 20.5) -> (80, 50)
    let mut item = RenderItem {
        key: "half-y-tri".to_string(),
        entity: ObjectId::new("hy1"),
        paint: RenderPaint {
            argb: 0xFF22_C55E,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        ..RenderItem::default()
    };
    item.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(80.0, 90.0),
                Vec3::xy(10.0, 79.5),
                Vec3::xy(80.0, 50.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0xFF22_C55E),
        gradient: None,
        is_background_mask: false,
    });
    let scene = RenderScene {
        document_id: "half-y-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let frame = RenderFrame {
        viewport: vp,
        background_argb: 0xFF20_272F,
        background: 0xFF20_272F,
        selection_color: 0xFF38_BDF8,
        device_pixel_ratio: 1.0,
        scene: None,
        selection: Vec::new(),
        visible_items: Vec::new(),
    };
    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    // Verify scanline py = 20 (center y = 20.5) has no horizontal dropout streak across interior
    let py = 20u32;
    for px in 10u32..=79u32 {
        let idx = ((py * p_img.width + px) * 4) as usize;
        assert_eq!(
            &p_img.bytes[idx..idx + 4],
            &[0x22, 0xC5, 0x5E, 0xFF],
            "ProGPU horizontal dropout at ({px}, {py}) on vertex scanline y=20.5"
        );
        assert_eq!(
            &s_img.bytes[idx..idx + 4],
            &[0x22, 0xC5, 0x5E, 0xFF],
            "Skia software horizontal dropout at ({px}, {py}) on vertex scanline y=20.5"
        );
    }
}

#[test]
fn translucent_solid_fill_on_transparent_background_uses_straight_src_over_alpha() {
    let vp = Viewport {
        width: 100.0,
        height: 100.0,
        center: Vec3::xy(50.0, 50.0),
        zoom: 1.0,
        rotation: 0.0,
    };
    let mut item = RenderItem {
        key: "trans-fill".to_string(),
        entity: ObjectId::new("tf1"),
        paint: RenderPaint {
            argb: 0xFFFF_0000,
            lineweight: 1.0,
            ..RenderPaint::default()
        },
        bounds: Bounds2::new(20.0, 20.0, 80.0, 80.0),
        ..RenderItem::default()
    };
    item.regions.push(RenderRegion {
        contours: vec![RenderContour {
            points: vec![
                Vec3::xy(20.0, 20.0),
                Vec3::xy(80.0, 20.0),
                Vec3::xy(80.0, 80.0),
                Vec3::xy(20.0, 80.0),
            ],
            closed: true,
        }],
        fill_rule: CadFillRule::EvenOdd,
        argb: Some(0x80FF_0000),
        gradient: None,
        is_background_mask: false,
    });
    let scene = RenderScene {
        document_id: "trans-doc".to_string(),
        revision: 1,
        layout: "Model".to_string(),
        items: vec![item],
        diagnostics: Vec::new(),
        bounds: Bounds2::new(0.0, 0.0, 100.0, 100.0),
        scene_generation: 0,
    };
    let frame = RenderFrame {
        viewport: vp,
        background_argb: 0x0000_0000,
        background: 0x0000_0000,
        selection_color: 0xFF38_BDF8,
        device_pixel_ratio: 1.0,
        scene: None,
        selection: Vec::new(),
        visible_items: Vec::new(),
    };
    let p_img = ProGpuRenderBackend::new().render(&scene, &frame).expect("progpu");
    let s_img = SkiaRenderBackend::new().render(&scene, &frame).expect("skia");

    let center_idx = ((50 * p_img.width + 50) * 4) as usize;
    assert_eq!(&p_img.bytes[center_idx..center_idx + 4], &[255, 0, 0, 128]);
    assert_eq!(&s_img.bytes[center_idx..center_idx + 4], &[255, 0, 0, 128]);

    let bg_idx = ((5 * p_img.width + 5) * 4) as usize;
    assert_eq!(&p_img.bytes[bg_idx..bg_idx + 4], &[0, 0, 0, 0]);
    assert_eq!(&s_img.bytes[bg_idx..bg_idx + 4], &[0, 0, 0, 0]);
}
