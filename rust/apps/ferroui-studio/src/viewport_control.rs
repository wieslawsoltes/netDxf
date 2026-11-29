use crate::state::{StudioAppState, StudioModal};
use ferroui_base::input::{
    InputElementImpl, Key, KeyEventArgs, KeyModifiers, MouseButton, PointerEventArgs,
    PointerPressedEventArgs, PointerReleasedEventArgs, PointerWheelEventArgs,
};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::imaging::WriteableBitmap;
use ferroui_base::media::immutable::{ImmutableDashStyle, ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{
    Color, DrawingContext, FlowDirection, FormattedText, Geometry, IBrush, IImmutableBrush, IPen,
    PenLineCap, PenLineJoin, StreamGeometry, Typeface,
};
use ferroui_base::platform::{AlphaFormat, IGeometryContext, PixelFormat};
use ferroui_base::utilities::locale;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, PixelSize,
    Point, Rect, Ref, StyledElementImpl, Vector, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use netdxf_shadow::Vec3;
use netdxf_shadow_studio_ui::{CadMouseButton, RenderBackendMode, ViewportFrameData};
use std::cell::RefCell;
use std::rc::Rc;

/// Custom hardware-accelerated FerroUI CAD Viewport control.
///
/// Renders the live `RenderScene` either directly via FerroUI's Skia-backed `DrawingContext`
/// (`FerroVector`) or through `SkiaRenderBackend` → `WriteableBitmap` (`SkiaRaster`), together
/// with grid lines, world axes, filled hatch polygons, dashed linetypes, entity text, selection
/// halos, entity grips, topology graph overlays, rubber-band drafting previews, drag marquee box,
/// OSNAP markers, crosshair, UCS triad, compass, and dynamic HUD.
#[repr(C)]
pub struct CadViewportControl {
    base: Control,
    state: RefCell<Option<Rc<StudioAppState>>>,
    raster_bitmap: RefCell<Option<(u32, u32, WriteableBitmap)>>,
}

ferro_class!(CadViewportControl: Control);
ferro_impl_classes!(
    CadViewportControl: FerroObjectImpl,
    StyledElementImpl,
    LayoutableImpl,
    InteractiveImpl,
    ControlImpl
);
ferro_class_info!(CadViewportControl { new: CadViewportControl::new_empty });

impl CadViewportControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            state: RefCell::new(None),
            raster_bitmap: RefCell::new(None),
        }
    }

    pub fn new_empty() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_focusable(true);
        this
    }

    pub fn with_state(state: Rc<StudioAppState>) -> Ref<Self> {
        let this = Self::new_empty();
        *this.state.borrow_mut() = Some(state);
        this
    }
}

impl InputElementImpl for CadViewportControl {
    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let pos = e.get_position(Some(this));
        let mb = e.properties().pointer_update_kind.get_mouse_button();
        let btn = match mb {
            MouseButton::Middle => CadMouseButton::Middle,
            MouseButton::Right => CadMouseButton::Right,
            _ => CadMouseButton::Left,
        };
        let shift = e.key_modifiers().contains(KeyModifiers::SHIFT);
        let double_click = e.click_count() >= 2 && mb == MouseButton::Middle;
        {
            let mut ctrl = state.controller.borrow_mut();
            if double_click {
                ctrl.zoom_extents();
            } else {
                ctrl.pointer_down(pos.x, pos.y, btn, shift);
            }
        }
        state.update_cursor_hud();
        state.refresh();
    }

    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let pos = e.get_position(Some(this));
        state.controller.borrow_mut().pointer_move(pos.x, pos.y);
        state.update_cursor_hud();
        this.invalidate_visual();
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let pos = e.get_position(Some(this));
        let btn = match e.initial_press_mouse_button() {
            MouseButton::Middle => CadMouseButton::Middle,
            MouseButton::Right => CadMouseButton::Right,
            _ => CadMouseButton::Left,
        };
        state.controller.borrow_mut().pointer_up(pos.x, pos.y, btn);
        state.refresh();
    }

    fn on_pointer_wheel_changed(this: &Self, e: &PointerWheelEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let pos = e.get_position(Some(this));
        let dy = e.delta().y;
        state
            .controller
            .borrow_mut()
            .pointer_wheel(pos.x, pos.y, dy);
        state.update_cursor_hud();
        this.invalidate_visual();
    }

    fn on_key_down(this: &Self, e: &KeyEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let mods = e.key_modifiers;
        let ctrl_mod = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
        let shift_mod = mods.contains(KeyModifiers::SHIFT);

        if ctrl_mod && e.key == Key::K {
            state.modal.set(StudioModal::CommandSearch);
            return;
        }
        if e.key == Key::F1 {
            state.modal.set(StudioModal::Help);
            return;
        }
        let key_name = match e.key {
            Key::Escape => "Escape",
            Key::Return => "Return",
            Key::Delete => "Delete",
            Key::Back => "BackSpace",
            Key::Z => "Z",
            Key::Y => "Y",
            Key::N => "N",
            Key::D0 => "D0",
            Key::D1 => "D1",
            Key::D9 => "D9",
            Key::H => "H",
            Key::F2 => "F2",
            Key::F3 => "F3",
            Key::F7 => "F7",
            Key::F8 => "F8",
            Key::F10 => "F10",
            Key::Space => "Space",
            _ => return,
        };
        if state
            .controller
            .borrow_mut()
            .handle_key(key_name, ctrl_mod, shift_mod)
        {
            state.refresh();
        }
    }
}

impl VisualImpl for CadViewportControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let bounds = this.bounds();
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let clip_rect = Rect::new(0.0, 0.0, w, h);
        let clip = context.push_clip(clip_rect);

        let Some(state) = this.state.borrow().clone() else {
            let bg = make_brush(0xFF16_1920);
            context.fill_rectangle(&bg, clip_rect, 0.0);
            context.pop(clip);
            return;
        };

        let (backend_mode, frame) = {
            let mut ctrl = state.controller.borrow_mut();
            let mode = ctrl.render_backend;
            let f = ctrl.viewport_frame_data(w, h);
            (mode, f)
        };

        // 1. Background fill
        let bg_brush = make_brush(frame.background_argb);
        context.fill_rectangle(&bg_brush, clip_rect, 0.0);

        // 2. Grid & World Origin Axes
        if frame.aids.grid {
            draw_grid(context, &frame, w, h);
        }

        // 3. CAD Scene (either FerroUI Direct Vector or Skia Raster WriteableBitmap)
        if backend_mode == RenderBackendMode::SkiaRaster {
            let rw = (w as u32).clamp(1, 2048);
            let rh = (h as u32).clamp(1, 2048);
            let rgba = state.controller.borrow_mut().render_active_rgba8(rw, rh);
            draw_rgba_bitmap(this, context, rw, rh, &rgba, clip_rect);
        } else {
            draw_vector_scene(context, &frame);
        }

        // 4. Topology Graph Overlay (when enabled)
        if !frame.graph_edges.is_empty() {
            let edge_pen = make_pen(0xBB38_BDF8, 1.25, None);
            let node_brush = make_brush(0xFF0E_A5E9);
            for &((x0, y0), (x1, y1)) in &frame.graph_edges {
                context.draw_line(&edge_pen, Point::new(x0, y0), Point::new(x1, y1));
                context.draw_ellipse(
                    Some(&node_brush),
                    None,
                    Rect::new(x0 - 3.0, y0 - 3.0, 6.0, 6.0),
                );
                context.draw_ellipse(
                    Some(&node_brush),
                    None,
                    Rect::new(x1 - 3.0, y1 - 3.0, 6.0, 6.0),
                );
            }
        }

        // 5. Rubber-band drafting preview
        if !frame.preview_segments.is_empty() || !frame.preview_circles.is_empty() {
            let dash = Rc::new(ImmutableDashStyle::new(Some(&[5.0, 4.0]), 0.0));
            let preview_pen = make_pen(0xFF38_BDF8, 1.5, Some(dash));
            for &((x0, y0), (x1, y1)) in &frame.preview_segments {
                context.draw_line(&preview_pen, Point::new(x0, y0), Point::new(x1, y1));
            }
            for &((cx, cy), r) in &frame.preview_circles {
                context.draw_ellipse(
                    None,
                    Some(&preview_pen),
                    Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
                );
            }
        }

        // 6. Selected entity grips
        if !frame.grips.is_empty() {
            let grip_fill = make_brush(0xFF3B_82F6);
            let grip_pen = make_pen(0xFFFF_FFFF, 1.0, None);
            for &(_, _, gx, gy) in &frame.grips {
                let r = Rect::new(gx - 4.0, gy - 4.0, 8.0, 8.0);
                context.fill_rectangle(&grip_fill, r, 0.0);
                context.draw_rectangle_outline(&grip_pen, r, 0.0);
            }
        }

        // 7. Drag Marquee Selection Rectangle (blue enclosed / green crossing)
        if let Some(m) = frame.marquee {
            let rx = m.start_x.min(m.end_x);
            let ry = m.start_y.min(m.end_y);
            let rw = (m.end_x - m.start_x).abs();
            let rh = (m.end_y - m.start_y).abs();
            if rw > 1.0 && rh > 1.0 {
                let rect = Rect::new(rx, ry, rw, rh);
                let (fill_argb, stroke_argb, dashed) = if m.crossing {
                    (0x2822_C55E, 0xFF22_C55E, true)
                } else {
                    (0x283B_82F6, 0xFF3B_82F6, false)
                };
                let fill = make_brush(fill_argb);
                let dash = if dashed {
                    Some(Rc::new(ImmutableDashStyle::new(Some(&[4.0, 3.0]), 0.0)))
                } else {
                    None
                };
                let pen = make_pen(stroke_argb, 1.2, dash);
                context.fill_rectangle(&fill, rect, 0.0);
                context.draw_rectangle_outline(&pen, rect, 0.0);
            }
        }

        // 8. Active OSNAP Geometric Marker + Tooltip
        if let Some(snap) = frame.active_snap {
            let snap_pen = make_pen(0xFF4A_DE80, 2.0, None);
            let sx = snap.screen_x;
            let sy = snap.screen_y;
            match snap.kind {
                "Center" => {
                    context.draw_ellipse(
                        None,
                        Some(&snap_pen),
                        Rect::new(sx - 6.0, sy - 6.0, 12.0, 12.0),
                    );
                }
                "Midpoint" => {
                    context.draw_line(&snap_pen, Point::new(sx, sy - 6.0), Point::new(sx + 6.0, sy + 5.0));
                    context.draw_line(&snap_pen, Point::new(sx + 6.0, sy + 5.0), Point::new(sx - 6.0, sy + 5.0));
                    context.draw_line(&snap_pen, Point::new(sx - 6.0, sy + 5.0), Point::new(sx, sy - 6.0));
                }
                _ => {
                    context.draw_rectangle_outline(
                        &snap_pen,
                        Rect::new(sx - 5.0, sy - 5.0, 10.0, 10.0),
                        0.0,
                    );
                }
            }
            draw_label(context, snap.kind, sx + 9.0, sy - 16.0, 11.0, 0xFF4A_DE80);
        }

        // 9. CAD Crosshair Cursor & Dynamic Input HUD
        if let Some((cx, cy)) = frame.cursor_screen {
            let cross_pen = make_pen(0x70E2_E8F0, 1.0, None);
            context.draw_line(&cross_pen, Point::new(cx - 18.0, cy), Point::new(cx + 18.0, cy));
            context.draw_line(&cross_pen, Point::new(cx, cy - 18.0), Point::new(cx, cy + 18.0));
            if let Some(ref hud) = frame.dynamic_hud {
                let hud_bg = make_brush(0xD81E_293B);
                let hud_border = make_pen(0xFF38_BDF8, 1.0, None);
                let box_w = (hud.len() as f64 * 6.8 + 14.0).clamp(110.0, 360.0);
                let rect = Rect::new(cx + 14.0, cy + 14.0, box_w, 22.0);
                context.fill_rectangle(&hud_bg, rect, 3.0);
                context.draw_rectangle_outline(&hud_border, rect, 3.0);
                draw_label(context, hud, cx + 20.0, cy + 18.0, 11.0, 0xFFF1_F5F9);
            }
        }

        // 10. Viewport Overlays: Heading ([Top] [2D Wireframe]), Compass, UCS Triad, Block Editor Banner
        draw_viewport_overlays(context, &frame, w, h, backend_mode);

        context.pop(clip);
    }
}

fn draw_rgba_bitmap(
    this: &CadViewportControl,
    context: &mut DrawingContext,
    w: u32,
    h: u32,
    rgba: &[u8],
    dest: Rect,
) {
    let mut slot = this.raster_bitmap.borrow_mut();
    let needs_new = match slot.as_ref() {
        Some((cw, ch, _)) => *cw != w || *ch != h,
        None => true,
    };
    if needs_new {
        if let Some((_, _, old)) = slot.take() {
            old.dispose();
        }
        let wb = WriteableBitmap::new(
            PixelSize::new(w as i32, h as i32),
            Vector::new(96.0, 96.0),
            Some(PixelFormat::RGBA8888),
            Some(AlphaFormat::Premul),
        );
        *slot = Some((w, h, wb));
    }
    if let Some((_, _, ref wb)) = *slot {
        let fb = wb.lock();
        fb.with_data(&mut |dst| {
            let n = dst.len().min(rgba.len());
            dst[..n].copy_from_slice(&rgba[..n]);
        });
        fb.dispose();
        context.draw_image(wb, dest);
    }
}

fn draw_grid(context: &mut DrawingContext, frame: &ViewportFrameData, w: f64, h: f64) {
    let vp = frame.viewport;
    let base_step = frame.aids.grid_spacing.max(1.0);
    // Adapt grid spacing dynamically so grid lines stay between 16px and 120px apart
    let mut step = base_step;
    while step * vp.zoom < 18.0 {
        step *= 5.0;
    }
    while step * vp.zoom > 140.0 && step > 0.05 {
        step /= 5.0;
    }

    let tl = vp.screen_to_world(Vec3::xy(0.0, 0.0));
    let br = vp.screen_to_world(Vec3::xy(w, h));
    let min_x = tl.x.min(br.x);
    let max_x = tl.x.max(br.x);
    let min_y = tl.y.min(br.y);
    let max_y = tl.y.max(br.y);

    let minor_pen = make_pen(0xFF21_2632, 1.0, None);
    let major_pen = make_pen(0xFF2B_3242, 1.0, None);

    let ix0 = (min_x / step).floor() as i64;
    let ix1 = (max_x / step).ceil() as i64;
    if ix1 - ix0 < 400 {
        for ix in ix0..=ix1 {
            let wx = (ix as f64) * step;
            let sx = vp.world_to_screen(Vec3::xy(wx, 0.0)).x;
            let pen = if ix % 5 == 0 { &major_pen } else { &minor_pen };
            context.draw_line(pen, Point::new(sx, 0.0), Point::new(sx, h));
        }
    }

    let iy0 = (min_y / step).floor() as i64;
    let iy1 = (max_y / step).ceil() as i64;
    if iy1 - iy0 < 400 {
        for iy in iy0..=iy1 {
            let wy = (iy as f64) * step;
            let sy = vp.world_to_screen(Vec3::xy(0.0, wy)).y;
            let pen = if iy % 5 == 0 { &major_pen } else { &minor_pen };
            context.draw_line(pen, Point::new(0.0, sy), Point::new(w, sy));
        }
    }

    // World origin X (red) and Y (green) axes
    let origin = vp.world_to_screen(Vec3::ZERO);
    if origin.y >= 0.0 && origin.y <= h {
        let x_axis = make_pen(0x66EF_4444, 1.2, None);
        context.draw_line(&x_axis, Point::new(0.0, origin.y), Point::new(w, origin.y));
    }
    if origin.x >= 0.0 && origin.x <= w {
        let y_axis = make_pen(0x6622_C55E, 1.2, None);
        context.draw_line(&y_axis, Point::new(origin.x, 0.0), Point::new(origin.x, h));
    }
}

fn draw_vector_scene(context: &mut DrawingContext, frame: &ViewportFrameData) {
    let vp = frame.viewport;
    let show_lwt = frame.aids.lineweight_display;

    for item in &frame.scene.items {
        let is_selected = frame.selection.contains(&item.entity);
        let stroke_argb = if is_selected {
            0xFF38_BDF8
        } else {
            ensure_dark_bg_contrast(item.paint.argb)
        };
        let stroke_width = if is_selected {
            2.5
        } else if show_lwt {
            item.paint.lineweight.clamp(1.0, 4.0)
        } else {
            1.15
        };

        // 1. Filled regions (Hatches / Solids)
        for region in &item.regions {
            let fill_argb = region.argb.unwrap_or(stroke_argb);
            let fill_brush = make_brush(fill_argb);
            for c in &region.contours {
                if c.points.len() < 3 {
                    continue;
                }
                let geom = StreamGeometry::new();
                {
                    let mut gctx = geom.open();
                    let p0 = vp.world_to_screen(c.points[0]);
                    gctx.begin_figure(Point::new(p0.x, p0.y), true);
                    for &pt in &c.points[1..] {
                        let s = vp.world_to_screen(pt);
                        gctx.line_to(Point::new(s.x, s.y), true);
                    }
                    gctx.end_figure(true);
                }
                let base_geom: &Ref<Geometry> = geom.upcast_ref();
                context.draw_geometry(Some(&fill_brush), None, base_geom);
            }
        }

        // 2. Dashed / solid stroke pen
        let dash = item.paint.pattern.as_ref().and_then(|pat| {
            if pat.dashes.len() >= 2 {
                let intervals: Vec<f64> = pat
                    .dashes
                    .iter()
                    .map(|&d| (d.abs() * vp.zoom).clamp(2.0, 24.0))
                    .collect();
                Some(Rc::new(ImmutableDashStyle::new(Some(&intervals), pat.phase)))
            } else {
                None
            }
        });
        let pen = make_pen(stroke_argb, stroke_width, dash);

        for c in item.contours.iter().chain(item.strokes.iter()) {
            draw_contour(context, &pen, c, vp);
        }

        for grp in &item.stroke_groups {
            let g_argb = if is_selected {
                0xFF38_BDF8
            } else {
                ensure_dark_bg_contrast(grp.argb.unwrap_or(item.paint.argb))
            };
            let g_pen = make_pen(g_argb, stroke_width, None);
            for c in &grp.contours {
                draw_contour(context, &g_pen, c, vp);
            }
        }

        // 3. Entity text labels (Text / MText / Attribute)
        if let Some(ref text) = item.text {
            if !text.trim().is_empty() {
                let origin = item.source_to_world.point(Vec3::ZERO);
                let s = vp.world_to_screen(origin);
                let font_px = (3.5 * vp.zoom).clamp(9.0, 28.0);
                draw_label(context, text, s.x, s.y - font_px, font_px, stroke_argb);
            }
        }
    }
}

fn draw_contour(
    context: &mut DrawingContext,
    pen: &Rc<dyn IPen>,
    c: &netdxf_shadow_rendering::RenderContour,
    vp: netdxf_shadow_rendering::Viewport,
) {
    if c.points.len() < 2 {
        return;
    }
    let mut prev = vp.world_to_screen(c.points[0]);
    for &p in &c.points[1..] {
        let cur = vp.world_to_screen(p);
        context.draw_line(pen, Point::new(prev.x, prev.y), Point::new(cur.x, cur.y));
        prev = cur;
    }
    if c.closed {
        let first = vp.world_to_screen(c.points[0]);
        context.draw_line(pen, Point::new(prev.x, prev.y), Point::new(first.x, first.y));
    }
}

fn draw_viewport_overlays(
    context: &mut DrawingContext,
    frame: &ViewportFrameData,
    w: f64,
    h: f64,
    mode: RenderBackendMode,
) {
    // Top-left viewport heading: [Top] [2D Wireframe] [Layout]
    let heading = format!(
        "[Top]  [{}]  [{}]",
        mode.label(),
        frame.active_layout
    );
    draw_label(context, &heading, 12.0, 10.0, 11.5, 0xFF94_A3B8);

    // Block editor banner when active
    if let Some(ref bname) = frame.block_editor_name {
        let banner_bg = make_brush(0xD87C_2D12);
        let rect = Rect::new((w - 280.0).max(12.0) * 0.5, 8.0, 280.0, 24.0);
        context.fill_rectangle(&banner_bg, rect, 4.0);
        draw_label(
            context,
            &format!("BLOCK EDITOR: {bname} (BSAVE / BCLOSE)"),
            rect.x + 12.0,
            rect.y + 5.0,
            11.0,
            0xFFFF_EDD5,
        );
    }

    // Top-right view compass (N / TOP / WCS)
    let cx = (w - 46.0).max(40.0);
    let cy = 44.0;
    let ring_pen = make_pen(0xFF47_5569, 1.2, None);
    let ring_fill = make_brush(0x991E_293B);
    context.draw_ellipse(
        Some(&ring_fill),
        Some(&ring_pen),
        Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0),
    );
    draw_label(context, "N", cx - 4.0, cy - 22.0, 10.0, 0xFFEF_4444);
    draw_label(context, "TOP", cx - 12.0, cy - 6.0, 10.0, 0xFFE2_E8F0);
    draw_label(context, "WCS", cx - 12.0, cy + 8.0, 9.0, 0xFF94_A3B8);

    // Bottom-left UCS X/Y triad
    let ux = 26.0;
    let uy = (h - 26.0).max(40.0);
    let pen_x = make_pen(0xFFEF_4444, 2.0, None);
    let pen_y = make_pen(0xFF22_C55E, 2.0, None);
    let pen_o = make_pen(0xFFE2_E8F0, 1.2, None);
    context.draw_line(&pen_x, Point::new(ux, uy), Point::new(ux + 34.0, uy));
    context.draw_line(&pen_y, Point::new(ux, uy), Point::new(ux, uy - 34.0));
    context.draw_rectangle_outline(&pen_o, Rect::new(ux - 3.5, uy - 3.5, 7.0, 7.0), 0.0);
    draw_label(context, "X", ux + 38.0, uy - 7.0, 10.0, 0xFFEF_4444);
    draw_label(context, "Y", ux - 4.0, uy - 48.0, 10.0, 0xFF22_C55E);
}

fn ensure_dark_bg_contrast(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    if r < 40 && g < 40 && b < 45 {
        0xFFE2_E8F0
    } else {
        argb | 0xFF00_0000
    }
}

fn argb_to_color(argb: u32) -> Color {
    Color::new(
        ((argb >> 24) & 0xFF) as u8,
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
    )
}

fn make_brush(argb: u32) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(argb_to_color(argb)))
}

fn make_pen(argb: u32, thickness: f64, dash: Option<Rc<ImmutableDashStyle>>) -> Rc<dyn IPen> {
    let brush: Rc<dyn IImmutableBrush> =
        Rc::new(ImmutableSolidColorBrush::new(argb_to_color(argb)));
    Rc::new(ImmutablePen::new(
        Some(brush),
        thickness,
        dash,
        PenLineCap::Round,
        PenLineJoin::Round,
        10.0,
    ))
}

fn draw_label(
    context: &mut DrawingContext,
    text: &str,
    x: f64,
    y: f64,
    size: f64,
    argb: u32,
) {
    let ft = FormattedText::new(
        text,
        locale!("en-US"),
        FlowDirection::LeftToRight,
        Typeface::from_name("Menlo"),
        size,
        Some(make_brush(argb)),
    );
    context.draw_text(&ft, Point::new(x, y));
}
