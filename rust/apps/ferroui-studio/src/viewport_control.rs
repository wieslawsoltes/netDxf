use crate::chrome::chrome_btn;
use crate::grids::cad_color_picker;
use crate::state::{
    brush_accent, brush_bg_panel, brush_info_bg, brush_ok_bg, brush_text_accent,
    brush_text_bright, brush_text_muted, brush_text_primary, brush_warn_bg, StudioAppState,
    StudioModal,
};
use crate::viewport_renderer::{
    argb_to_color, ensure_dark_bg_contrast, ViewportRendererState, DASH_APERTURE, DASH_GRIP_DRAG,
    DASH_MARQUEE, DASH_OTRACK, DASH_POLAR, DASH_PREVIEW,
};
use ferroui_base::input::{
    Cursor, InputElement, InputElementImpl, Key, KeyEventArgs, KeyModifiers, MouseButton,
    PointerEventArgs, PointerPressedEventArgs, PointerReleasedEventArgs, PointerWheelEventArgs,
    StandardCursorType,
};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{HorizontalAlignment, LayoutableImpl, Orientation, VerticalAlignment};
use ferroui_base::media::imaging::WriteableBitmap;
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{DrawingContext, IBrush};
use ferroui_base::platform::{AlphaFormat, PixelFormat};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, BoxedValue, CornerRadius,
    FerroObjectImpl, PixelSize, Point, Rect, Ref, StyledElementImpl, Thickness, Vector,
    VisualImpl,
};
use ferroui_cad_controls::theme;
use ferroui_controls::{Control, ControlImpl, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{
    ActiveTool, CadMouseButton, PaletteId, RenderBackendMode, ViewportProjectionMode,
};
use std::cell::RefCell;
use std::rc::Rc;

type RolloverSummary = (String, String, u32, String);
type RolloverCacheKey = (String, i64, String, u64, netdxf_shadow::ObjectId);

/// Custom hardware-accelerated FerroUI CAD Viewport control (ProGPU + Skia parity).
///
/// Renders the live `RenderScene` either directly via the batched retained-geometry
/// [`ViewportRendererState`] on FerroUI's ProGPU or Skia `DrawingContext` (`FerroVector`),
/// or through `ProGpuRenderBackend` / `SkiaRenderBackend` → `WriteableBitmap` (`ProGpuRaster` /
/// `SkiaRaster`), together with grid lines, world axes, filled hatch polygons, dashed linetypes,
/// entity text, selection halos, entity grips, topology graph overlays, rubber-band drafting
/// previews, drag marquee box, OSNAP markers, crosshair, UCS triad, compass, and dynamic HUD.
#[repr(C)]
pub struct CadViewportControl {
    base: Control,
    state: RefCell<Option<Rc<StudioAppState>>>,
    doc_id: RefCell<Option<String>>,
    raster_bitmap: RefCell<Option<(u32, u32, WriteableBitmap)>>,
    renderer: RefCell<ViewportRendererState>,
    active_cursor: std::cell::Cell<Option<StandardCursorType>>,
    rollover_cache: RefCell<Option<(RolloverCacheKey, Option<Rc<RolloverSummary>>)>>,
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
            doc_id: RefCell::new(None),
            raster_bitmap: RefCell::new(None),
            renderer: RefCell::new(ViewportRendererState::new()),
            active_cursor: std::cell::Cell::new(None),
            rollover_cache: RefCell::new(None),
        }
    }

    pub fn new_empty() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_focusable(true);
        this
    }

    #[allow(dead_code)]
    pub fn with_state(state: Rc<StudioAppState>) -> Ref<Self> {
        Self::with_state_and_doc(state, None)
    }

    pub fn with_state_and_doc(state: Rc<StudioAppState>, doc_id: Option<String>) -> Ref<Self> {
        let this = Self::new_empty();
        *this.state.borrow_mut() = Some(Rc::clone(&state));
        *this.doc_id.borrow_mut() = doc_id;
        state.register_viewport(&this);
        this
    }

    pub fn bound_doc_id(&self) -> Option<String> {
        self.doc_id.borrow().clone()
    }

    fn is_dock_dragging(state: &StudioAppState) -> bool {
        state
            .dock_host
            .borrow()
            .as_ref()
            .is_some_and(|h| h.dock_control.is_dragging_dock())
    }

    fn activate_bound_doc_if_needed(&self, state: &StudioAppState) -> bool {
        let Some(target_id) = self.doc_id.borrow().clone() else {
            return false;
        };
        if let Ok(mut ctrl) = state.controller.try_borrow_mut()
            && ctrl.active_doc().id != target_id
            && let Some(idx) = ctrl.documents.iter().position(|d| d.id == target_id)
        {
            ctrl.switch_document(idx);
            return true;
        }
        false
    }

    fn sync_os_cursor(&self) {
        let Some(state) = self.state.borrow().clone() else {
            return;
        };
        if Self::is_dock_dragging(&state) {
            if self.active_cursor.get() != Some(StandardCursorType::Arrow) {
                self.active_cursor.set(Some(StandardCursorType::Arrow));
                self.set_cursor(Some(Cursor::new(StandardCursorType::Arrow)));
            }
            return;
        }
        let Ok(ctrl) = state.controller.try_borrow() else {
            return;
        };
        let cursor_type = if ctrl.is_panning() {
            StandardCursorType::DragMove
        } else if ctrl.active_tool == ActiveTool::Pan {
            StandardCursorType::Hand
        } else if ctrl.cursor_screen.is_some() {
            StandardCursorType::None
        } else {
            StandardCursorType::Arrow
        };
        if self.active_cursor.get() != Some(cursor_type) {
            self.active_cursor.set(Some(cursor_type));
            self.set_cursor(Some(Cursor::new(cursor_type)));
        }
    }
}

impl InputElementImpl for CadViewportControl {
    fn on_pointer_entered(this: &Self, e: &PointerEventArgs) {
        if let Some(state) = this.state.borrow().clone() {
            if Self::is_dock_dragging(&state) {
                this.sync_os_cursor();
                return;
            }
            let pos = e.get_position(Some(this));
            if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
                ctrl.pointer_move(pos.x, pos.y);
            }
            this.sync_os_cursor();
            this.invalidate_visual();
        }
    }

    fn on_pointer_exited(this: &Self, _e: &PointerEventArgs) {
        if let Some(state) = this.state.borrow().clone()
            && let Ok(mut ctrl) = state.controller.try_borrow_mut()
        {
            ctrl.pointer_leave();
        }
        this.active_cursor.set(Some(StandardCursorType::Arrow));
        this.set_cursor(Some(Cursor::default_cursor()));
        this.invalidate_visual();
    }

    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        if Self::is_dock_dragging(&state) {
            return;
        }
        let doc_switched = this.activate_bound_doc_if_needed(&state);
        let _ = this.focus();
        let pos = e.get_position(Some(this));
        let mb = e.properties().pointer_update_kind.get_mouse_button();
        let btn = match mb {
            MouseButton::Middle => CadMouseButton::Middle,
            MouseButton::Right => CadMouseButton::Right,
            _ => CadMouseButton::Left,
        };
        if matches!(mb, MouseButton::Left | MouseButton::Middle) {
            let element: Ref<InputElement> = this.to_ref().upcast();
            e.pointer().capture(Some(&element));
        }
        let shift = e.key_modifiers().contains(KeyModifiers::SHIFT);
        let mid_double_click = e.click_count() >= 2 && mb == MouseButton::Middle;
        let left_double_click = e.click_count() >= 2 && mb == MouseButton::Left;
        let mut open_modal: Option<StudioModal> = None;
        let mut focus_props = false;
        let mut next_osnap_menu: Option<Option<(f64, f64)>> = None;
        if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
            if mid_double_click {
                ctrl.zoom_extents();
            } else if left_double_click && ctrl.active_tool == ActiveTool::Select {
                ctrl.pointer_down(pos.x, pos.y, btn, shift);
                if let Some(first_id) = ctrl.active_doc().studio.selection.first().cloned() {
                    let snap = ctrl.active_doc().studio.current_snapshot();
                    let short_ty = snap
                        .objects
                        .get(&first_id)
                        .map(|o| o.short_type().to_string())
                        .unwrap_or_default();
                    match short_ty.as_str() {
                        "Insert" => {
                            let bname = snap
                                .read(first_id)
                                .field("Block")
                                .text()
                                .to_string();
                            if !bname.is_empty() {
                                ctrl.dispatch_catalog_target("BEDIT", &bname);
                            } else {
                                focus_props = true;
                            }
                        }
                        "Hatch" => {
                            open_modal = Some(StudioModal::HatchSettings);
                        }
                        _ => {
                            ctrl.open_palette(netdxf_shadow_studio_ui::PaletteId::Properties);
                            focus_props = true;
                        }
                    }
                }
            } else if btn == CadMouseButton::Right && shift {
                ctrl.context_menu_pos = None;
                ctrl.selection_cycling_popup = None;
                next_osnap_menu = Some(Some((pos.x, pos.y)));
            } else {
                next_osnap_menu = Some(None);
                ctrl.pointer_down(pos.x, pos.y, btn, shift);
            }
        }
        if let Some(osnap_pos) = next_osnap_menu
            && state.osnap_override_menu_pos.get_untracked() != osnap_pos
        {
            state.osnap_override_menu_pos.set(osnap_pos);
        }
        if let Some(m) = open_modal {
            state.modal.set(m);
        }
        if focus_props {
            state.sync_dock_active_palette();
        }
        let pure_pan = !mid_double_click
            && !doc_switched
            && (btn == CadMouseButton::Middle
                || (btn == CadMouseButton::Left
                    && state
                        .controller
                        .try_borrow()
                        .map(|c| c.active_tool == ActiveTool::Pan)
                        .unwrap_or(false)));
        e.set_handled(true);
        this.sync_os_cursor();
        if pure_pan && open_modal.is_none() && !focus_props && next_osnap_menu != Some(Some((pos.x, pos.y))) {
            this.invalidate_visual();
        } else {
            state.update_cursor_hud();
            state.refresh();
        }
    }

    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        if Self::is_dock_dragging(&state) {
            this.sync_os_cursor();
            return;
        }
        let pos = e.get_position(Some(this));
        let mut panning = false;
        if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
            ctrl.pointer_move(pos.x, pos.y);
            panning = ctrl.is_panning();
        }
        this.sync_os_cursor();
        // Skip status-bar HUD updates while actively panning and throttle to ~30Hz on idle move
        // so 120Hz mouse moves don't re-layout FerroUI chrome every frame.
        if !panning {
            state.update_cursor_hud_throttled();
        }
        this.invalidate_visual();
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        if Self::is_dock_dragging(&state) {
            return;
        }
        e.pointer().capture(None);
        let pos = e.get_position(Some(this));
        let btn = match e.initial_press_mouse_button() {
            MouseButton::Middle => CadMouseButton::Middle,
            MouseButton::Right => CadMouseButton::Right,
            _ => CadMouseButton::Left,
        };
        let shift = e.key_modifiers().contains(KeyModifiers::SHIFT);
        let pure_pan = btn == CadMouseButton::Middle
            || (btn == CadMouseButton::Left
                && state
                    .controller
                    .try_borrow()
                    .map(|c| c.active_tool == ActiveTool::Pan)
                    .unwrap_or(false));
        if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
            ctrl.pointer_up_with_mods(pos.x, pos.y, btn, shift);
        }
        e.set_handled(true);
        this.sync_os_cursor();
        state.update_cursor_hud();
        if pure_pan {
            this.invalidate_visual();
        } else {
            state.refresh();
        }
    }

    fn on_pointer_capture_lost(
        this: &Self,
        _e: &ferroui_base::input::PointerCaptureLostEventArgs,
    ) {
        if let Some(state) = this.state.borrow().clone()
            && let Ok(mut ctrl) = state.controller.try_borrow_mut()
        {
            ctrl.pointer_up(0.0, 0.0, CadMouseButton::Left);
            ctrl.pointer_up(0.0, 0.0, CadMouseButton::Middle);
        }
    }

    fn on_pointer_wheel_changed(this: &Self, e: &PointerWheelEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let pos = e.get_position(Some(this));
        let dy = e.delta().y;
        if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
            ctrl.pointer_wheel(pos.x, pos.y, dy);
        }
        e.set_handled(true);
        state.sync_wheel_chrome_throttled();
        this.invalidate_visual();
    }

    fn on_key_down(this: &Self, e: &KeyEventArgs) {
        let Some(state) = this.state.borrow().clone() else {
            return;
        };
        let mods = e.key_modifiers;
        let ctrl_mod = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::META);
        let shift_mod = mods.contains(KeyModifiers::SHIFT);
        let alt_mod = mods.contains(KeyModifiers::ALT);

        // Viewport-local keys (Escape, Delete, Shift+Space selection cycle, Space grip cycle)
        if !ctrl_mod && !alt_mod && state.modal.get_untracked() == StudioModal::None {
            if e.key == Key::Escape {
                state.cmd_input.set(String::new());
                state.cmd_ac_index.set(0);
                state.cmd_ac_navigated.set(false);
                state.osnap_override_menu_pos.set(None);
                if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
                    ctrl.cancel_tool();
                    ctrl.log_info("*Cancel*");
                }
                state.refresh();
                e.set_handled(true);
                return;
            }
            if e.key == Key::Space && shift_mod {
                if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
                    ctrl.cycle_selection();
                }
                state.refresh();
                e.set_handled(true);
                return;
            }
            if matches!(e.key, Key::Delete | Key::Back)
                && state.cmd_input.get_untracked().is_empty()
                && let Ok(mut ctrl) = state.controller.try_borrow_mut()
                && ctrl.handle_key("Delete", false, false)
            {
                drop(ctrl);
                e.set_handled(true);
                state.refresh();
                return;
            }
            if crate::state::handle_type_anywhere_key(&state, e.key, shift_mod) {
                e.set_handled(true);
            }
        }
    }
}

impl VisualImpl for CadViewportControl {
    fn on_detached_from_visual_tree(
        this: &Self,
        _e: &ferroui_base::VisualTreeAttachmentEventArgs,
    ) {
        if let Some((_, _, old)) = this.raster_bitmap.borrow_mut().take() {
            old.dispose();
        }
        *this.rollover_cache.borrow_mut() = None;
        this.renderer.borrow_mut().clear_caches();
    }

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

        let bound_doc_id = this.doc_id.borrow().clone();
        let rw = (w as u32).clamp(1, 2048);
        let rh = (h as u32).clamp(1, 2048);
        let Ok((
            backend_mode,
            is_skia_backend,
            active_tool,
            is_panning,
            awaiting_pick,
            frame,
            rollover,
            raster_rgba,
        )) = state.controller.try_borrow_mut().map(|mut ctrl| {
            let prev_idx = ctrl.active_doc_index;
            let mut swapped = false;
            if let Some(ref did) = bound_doc_id
                && ctrl.active_doc().id != *did
                && let Some(idx) = ctrl.documents.iter().position(|d| d.id == *did)
            {
                ctrl.active_doc_index = idx;
                swapped = true;
            }
            let mode = ctrl.render_backend;
            let is_skia = ctrl.host_renderer_name.eq_ignore_ascii_case("skia");
            let tool = ctrl.active_tool;
            let pan = ctrl.is_panning();
            let pick = ctrl.is_awaiting_pick_object();
            let f = ctrl.viewport_frame_data(w, h);
            let roll = if let Some(ref eid) = f.hover_highlight_id {
                let doc_id = &f.scene.document_id;
                let rev = f.scene.revision;
                let layout = &f.scene.layout;
                let scene_gen = f.scene.scene_generation;
                let mut cache_slot = this.rollover_cache.borrow_mut();
                let hit = cache_slot
                    .as_ref()
                    .and_then(|((cdoc, crev, clayout, cgen, ceid), val)| {
                        if *crev == rev
                            && *cgen == scene_gen
                            && cdoc == doc_id
                            && clayout == layout
                            && ceid == eid
                        {
                            Some(val.clone())
                        } else {
                            None
                        }
                    });
                if let Some(cached) = hit {
                    cached
                } else {
                    let computed = ctrl.rollover_entity_summary(eid).map(Rc::new);
                    *cache_slot = Some((
                        (
                            doc_id.clone(),
                            rev,
                            layout.clone(),
                            scene_gen,
                            eid.clone(),
                        ),
                        computed.clone(),
                    ));
                    computed
                }
            } else {
                None
            };
            let rgba = if matches!(
                mode,
                RenderBackendMode::ProGpuRaster | RenderBackendMode::SkiaRaster
            ) {
                Some(ctrl.render_active_rgba8(rw, rh))
            } else {
                None
            };
            if swapped {
                ctrl.active_doc_index = prev_idx;
            }
            (mode, is_skia, tool, pan, pick, f, roll, rgba)
        })
        else {
            context.pop(clip);
            return;
        };

        let dpi_scale = state
            .top_level
            .borrow()
            .as_ref()
            .map(|tl| tl.render_scaling().max(1.0))
            .or_else(|| {
                state
                    .window
                    .borrow()
                    .as_ref()
                    .map(|win| win.render_scaling().max(1.0))
            })
            .unwrap_or(1.0);

        let mut renderer = this.renderer.borrow_mut();

        // 1. Exact Shadow Studio viewport background (`#20272F` / `#212830`)
        let bg_argb = if frame.background_argb == 0xFF16_1920 || frame.background_argb == 0 {
            0xFF20_272F
        } else {
            frame.background_argb
        };
        let bg_brush = renderer.brush(bg_argb);
        context.fill_rectangle(&bg_brush, clip_rect, 0.0);

        // 2. Grid & World Origin Axes (cached StreamGeometry fast path with `reopen()`)
        if frame.aids.grid {
            renderer.draw_grid_batched(context, &frame, w, h);
        }

        // 3. CAD Scene (Retained-Geometry FerroUI Direct Vector on ProGPU/Skia, or Raster WriteableBitmap)
        if matches!(
            backend_mode,
            RenderBackendMode::ProGpuRaster | RenderBackendMode::SkiaRaster
        ) && let Some(ref rgba) = raster_rgba
        {
            draw_rgba_bitmap(this, context, rw, rh, rgba, clip_rect);
        } else {
            renderer.draw_vector_scene_fast_with_options(
                context,
                &frame,
                w,
                h,
                bg_argb,
                dpi_scale,
                is_skia_backend,
            );
            let stats = renderer.stats();
            if let Ok(mut ctrl) = state.controller.try_borrow_mut() {
                ctrl.viewport_render_stats = stats;
            }
        }

        // 4. Topology Graph Overlay (batched edges + consecutive analytic node ellipses)
        if !frame.graph_edges.is_empty() {
            renderer.draw_graph_overlay_batched(context, &frame.graph_edges);
        }

        // 5. Rubber-band drafting preview, ghost insertion preview, OTRACK guides & markers,
        //    POLAR tracking infinite ray, & grip drag preview (all batched & pooled!)
        if !frame.otrack_guides.is_empty() {
            renderer.draw_segments_batched(
                context,
                &frame.otrack_guides,
                0xBBA8_EF68,
                1.0,
                DASH_OTRACK,
            );
        }
        if !frame.otrack_markers.is_empty() {
            renderer.draw_otrack_markers_batched(context, &frame.otrack_markers);
        }
        if let Some(ray) = frame.polar_guide {
            let polar_pen = renderer.dashed_pen(0xCC5E_EAD4, 1.2, DASH_POLAR);
            context.draw_line(
                &polar_pen,
                Point::new(ray.origin.0, ray.origin.1),
                Point::new(ray.end.0, ray.end.1),
            );
            let prefix = if ray.is_ortho { "Ortho" } else { "Polar" };
            let lbl = format!("{prefix}: {:.2} < {:.1}°", ray.distance, ray.angle_deg);
            let pw = (lbl.len() as f64 * 6.5 + 12.0).clamp(112.0, 230.0);
            let (anchor_x, anchor_y) = frame.cursor_screen.unwrap_or(ray.origin);
            let px = (anchor_x + 16.0).clamp(6.0, (w - pw - 6.0).max(6.0));
            let py = (anchor_y - 26.0).clamp(6.0, (h - 24.0).max(6.0));
            let pill = Rect::new(px, py, pw, 19.0);
            let pill_bg = renderer.brush(0xE81C_262E);
            let pill_pen = renderer.pen(0xFF5E_EAD4, 1.0);
            context.fill_rectangle(&pill_bg, pill, 3.0);
            context.draw_rectangle_outline(&pill_pen, pill, 3.0);
            renderer.draw_cached_mono_label(context, &lbl, px + 6.0, py + 3.0, 10.0, 0xFF99_F6E4);
        }
        if !frame.preview_ghost_segments.is_empty() {
            renderer.draw_segments_batched(
                context,
                &frame.preview_ghost_segments,
                0xAA68_BAFF,
                1.5,
                0,
            );
        }
        if !frame.preview_segments.is_empty() {
            renderer.draw_segments_batched(
                context,
                &frame.preview_segments,
                0xFFE4_ECF3,
                1.4,
                DASH_PREVIEW,
            );
        }
        if !frame.preview_circles.is_empty() {
            let preview_pen = renderer.dashed_pen(0xFFE4_ECF3, 1.4, DASH_PREVIEW);
            for &((cx, cy), r) in &frame.preview_circles {
                context.draw_ellipse(
                    None,
                    Some(&preview_pen),
                    Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
                );
            }
        }
        if !frame.preview_labels.is_empty() {
            let lbl_bg = renderer.brush(0xEA1B_2430);
            let lbl_pen = renderer.pen(0xCC60_CDFF, 1.0);
            for &((lx, ly), ref txt) in &frame.preview_labels {
                let lw = (txt.len() as f64 * 6.4 + 12.0).clamp(48.0, 180.0);
                let px = (lx - lw * 0.5).clamp(4.0, (w - lw - 4.0).max(4.0));
                let py = ly.clamp(4.0, (h - 22.0).max(4.0));
                let r = Rect::new(px, py, lw, 18.0);
                context.fill_rectangle(&lbl_bg, r, 3.0);
                context.draw_rectangle_outline(&lbl_pen, r, 3.0);
                renderer.draw_cached_mono_label(context, txt, px + 6.0, py + 2.5, 10.0, 0xFFF2_F7FC);
            }
        }
        if let Some(((gx0, gy0), (gx1, gy1))) = frame.grip_drag_preview {
            let drag_pen = renderer.dashed_pen(0xFFFF_E58C, 1.5, DASH_GRIP_DRAG);
            context.draw_line(&drag_pen, Point::new(gx0, gy0), Point::new(gx1, gy1));
        }

        // 6. Selected entity typed grips — split into 2 analytic passes (all fills then all
        //    outlines) so ProGPU coalesces up to 4,096 grips into 2 GPU draw calls!
        let mut hovering_grip = false;
        if !frame.grips.is_empty() {
            let grip_fill = renderer.brush(0xFF42_9CED);
            let grip_pen = renderer.pen(0xFFBD_DEFC, 1.0);
            let hot_fill = renderer.brush(0xFFFB_7185);
            let hot_pen = renderer.pen(0xFFFF_FFFF, 1.25);

            // Pass 1: Cold grip fills (consecutive same-family fills -> 1 ProGPU draw call)
            let mut hot_grips: Vec<Rect> = Vec::new();
            let mut cold_rects: Vec<(Rect, f64)> = Vec::with_capacity(frame.grips.len());
            for (gi, &(_, _, gx, gy)) in frame.grips.iter().enumerate() {
                let kind = frame.grip_kinds.get(gi).copied().unwrap_or("Endpoint");
                let is_hot = frame
                    .cursor_screen
                    .is_some_and(|(cx, cy)| (cx - gx).hypot(cy - gy) <= 8.0);
                if is_hot {
                    hovering_grip = true;
                    hot_grips.push(Rect::new(gx - 4.0, gy - 4.0, 8.0, 8.0));
                } else if kind == "Midpoint" {
                    let r = Rect::new(gx - 5.0, gy - 2.5, 10.0, 5.0);
                    context.fill_rectangle(&grip_fill, r, 0.0);
                    cold_rects.push((r, 0.0));
                } else if matches!(kind, "Quadrant" | "Axis") {
                    let r = Rect::new(gx - 3.5, gy - 3.5, 7.0, 7.0);
                    context.fill_rectangle(&grip_fill, r, 3.5);
                    cold_rects.push((r, 3.5));
                } else {
                    let r = Rect::new(gx - 3.0, gy - 3.0, 6.0, 6.0);
                    context.fill_rectangle(&grip_fill, r, 0.0);
                    cold_rects.push((r, 0.0));
                }
            }
            for &r in &hot_grips {
                context.fill_rectangle(&hot_fill, r, 0.0);
            }
            // Pass 2: All grip outlines (consecutive stroked rects -> 1 ProGPU draw call)
            for &(r, rad) in &cold_rects {
                context.draw_rectangle_outline(&grip_pen, r, rad as f32);
            }
            for &r in &hot_grips {
                context.draw_rectangle_outline(&hot_pen, r, 0.0);
            }
        }

        // 7. Drag Marquee Selection Rectangle (L->R Blue solid Window, R->L Green dashed Crossing)
        if let Some(m) = frame.marquee {
            let rx = m.start_x.min(m.end_x);
            let ry = m.start_y.min(m.end_y);
            let rw = (m.end_x - m.start_x).abs();
            let rh = (m.end_y - m.start_y).abs();
            if rw > 1.0 && rh > 1.0 {
                let rect = Rect::new(rx, ry, rw, rh);
                let (fill_argb, stroke_argb, dash_id, tag) = if active_tool == ActiveTool::ZoomWindow {
                    (0x3638_BDF8, 0xFF60_CDFF, 0, "Zoom Window")
                } else if m.crossing {
                    (0x405C_BD78, 0xFF90_E6A5, DASH_MARQUEE, "Crossing")
                } else {
                    (0x404B_95DC, 0xFF8C_BBF4, 0, "Window")
                };
                let fill = renderer.brush(fill_argb);
                let pen = renderer.dashed_pen(stroke_argb, 1.2, dash_id);
                context.fill_rectangle(&fill, rect, 0.0);
                context.draw_rectangle_outline(&pen, rect, 0.0);
                if rw > 48.0 && rh > 22.0 {
                    let badge_w = tag.len() as f64 * 6.0 + 10.0;
                    let bx = (rx + 4.0).clamp(4.0, (w - badge_w - 4.0).max(4.0));
                    let by = (ry + 4.0).clamp(4.0, (h - 20.0).max(4.0));
                    let pill = Rect::new(bx, by, badge_w, 17.0);
                    let pill_bg = renderer.brush(0xD815_1C24);
                    let pill_pen = renderer.pen(stroke_argb, 0.9);
                    context.fill_rectangle(&pill_bg, pill, 3.0);
                    context.draw_rectangle_outline(&pill_pen, pill, 3.0);
                    renderer.draw_cached_mono_label(context, tag, bx + 5.0, by + 2.0, 9.5, stroke_argb);
                }
            }
        }

        // 8. Active OSNAP Geometric AutoSnap Marker (dark contrast halo + crisp `#A8EF68` vector + pill)
        if let Some(snap) = frame.active_snap {
            let sx = snap.screen_x.floor() + 0.5;
            let sy = snap.screen_y.floor() + 0.5;
            match snap.kind {
                "Center" | "Tangent" => {
                    let halo_pen = renderer.pen(0xCC10_161D, 4.0);
                    let snap_pen = renderer.pen(0xFFA8_EF68, 2.0);
                    let r = Rect::new(sx - 6.0, sy - 6.0, 12.0, 12.0);
                    context.draw_ellipse(None, Some(&halo_pen), r);
                    context.draw_ellipse(None, Some(&snap_pen), r);
                    if snap.kind == "Tangent" {
                        let seg = [((sx - 7.0, sy - 7.0), (sx + 7.0, sy - 7.0))];
                        renderer.draw_segments_halo_and_fg(context, &seg, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                    }
                }
                "Midpoint" => {
                    let segs = [
                        ((sx, sy - 6.0), (sx + 6.0, sy + 5.0)),
                        ((sx + 6.0, sy + 5.0), (sx - 6.0, sy + 5.0)),
                        ((sx - 6.0, sy + 5.0), (sx, sy - 6.0)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                "Quadrant" => {
                    let segs = [
                        ((sx, sy - 6.0), (sx + 6.0, sy)),
                        ((sx + 6.0, sy), (sx, sy + 6.0)),
                        ((sx, sy + 6.0), (sx - 6.0, sy)),
                        ((sx - 6.0, sy), (sx, sy - 6.0)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                "Intersection" => {
                    let segs = [
                        ((sx - 5.5, sy - 5.5), (sx + 5.5, sy + 5.5)),
                        ((sx + 5.5, sy - 5.5), (sx - 5.5, sy + 5.5)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                "Perpendicular" => {
                    let segs = [
                        ((sx - 6.0, sy + 5.0), (sx + 6.0, sy + 5.0)),
                        ((sx, sy + 5.0), (sx, sy - 6.0)),
                        ((sx, sy), (sx + 4.0, sy)),
                        ((sx + 4.0, sy), (sx + 4.0, sy + 5.0)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                "Nearest" => {
                    let segs = [
                        ((sx - 5.0, sy - 5.0), (sx + 5.0, sy - 5.0)),
                        ((sx + 5.0, sy - 5.0), (sx - 5.0, sy + 5.0)),
                        ((sx - 5.0, sy + 5.0), (sx + 5.0, sy + 5.0)),
                        ((sx + 5.0, sy + 5.0), (sx - 5.0, sy - 5.0)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                "Insertion" => {
                    let halo_pen = renderer.pen(0xCC10_161D, 4.0);
                    let snap_pen = renderer.pen(0xFFA8_EF68, 2.0);
                    let r1 = Rect::new(sx - 5.5, sy - 5.5, 6.5, 6.5);
                    let r2 = Rect::new(sx - 1.0, sy - 1.0, 6.5, 6.5);
                    context.draw_rectangle_outline(&halo_pen, r1, 0.0);
                    context.draw_rectangle_outline(&halo_pen, r2, 0.0);
                    context.draw_rectangle_outline(&snap_pen, r1, 0.0);
                    context.draw_rectangle_outline(&snap_pen, r2, 0.0);
                }
                "Grid" => {
                    let segs = [
                        ((sx - 5.0, sy), (sx + 5.0, sy)),
                        ((sx, sy - 5.0), (sx, sy + 5.0)),
                    ];
                    renderer.draw_segments_halo_and_fg(context, &segs, 0xCC10_161D, 4.0, 0xFFA8_EF68, 2.0);
                }
                _ => {
                    let halo_pen = renderer.pen(0xCC10_161D, 4.0);
                    let snap_pen = renderer.pen(0xFFA8_EF68, 2.0);
                    let r = Rect::new(sx - 5.0, sy - 5.0, 10.0, 10.0);
                    context.draw_rectangle_outline(&halo_pen, r, 0.0);
                    context.draw_rectangle_outline(&snap_pen, r, 0.0);
                }
            }

            let pill_w = snap.kind.len() as f64 * 6.2 + 12.0;
            let px = (sx + 10.0).clamp(4.0, (w - pill_w - 4.0).max(4.0));
            let py = (sy - 24.0).clamp(4.0, (h - 22.0).max(4.0));
            let pill = Rect::new(px, py, pill_w, 18.0);
            let pill_bg = renderer.brush(0xE814_1D24);
            let pill_pen = renderer.pen(0xCCA8_EF68, 1.0);
            context.fill_rectangle(&pill_bg, pill, 3.0);
            context.draw_rectangle_outline(&pill_pen, pill, 3.0);
            renderer.draw_cached_mono_label(context, snap.kind, px + 6.0, py + 2.5, 10.0, 0xFFA8_EF68);
        }

        // 9. Context-Aware Pro CAD Cursor System (Crosshair / Pickbox / Aperture / Action Badges / HUD)
        if !is_panning
            && active_tool != ActiveTool::Pan
            && let Some((cx, cy)) = frame.cursor_screen
            && cx.is_finite()
            && cy.is_finite()
        {
            let px = cx.floor() + 0.5;
            let py = cy.floor() + 0.5;
            let is_iso_3d = frame.projection_mode != ViewportProjectionMode::Top2D;
            let is_idle_select = active_tool == ActiveTool::Select
                && frame.marquee.is_none()
                && frame.grip_drag_preview.is_none();
            let is_pick_only = awaiting_pick && frame.marquee.is_none();

            if is_pick_only {
                let pb_argb = if frame.hover_highlight_id.is_some() {
                    0xFF60_CDFF
                } else {
                    0xFFDC_E5EF
                };
                let pb_w = if frame.hover_highlight_id.is_some() { 1.4 } else { 1.1 };
                let pb_pen = renderer.pen(pb_argb, pb_w);
                context.draw_rectangle_outline(&pb_pen, Rect::new(px - 5.5, py - 5.5, 11.0, 11.0), 0.0);
            } else {
                // Full-screen pixel-aligned split CAD crosshair using analytic 1px fill_rectangle
                // (coalesces directly into ProGPU's analytic quad batch with ZERO StreamGeometry reopen!)
                let gap = if is_idle_select { 5.0 } else { 3.0 };
                let x_bar = px - 0.5;
                let y_bar = py - 0.5;
                if is_iso_3d {
                    let h_brush = renderer.brush(0xD8EF_6B73);
                    if px > gap {
                        context.fill_rectangle(&h_brush, Rect::new(0.0, y_bar, px - gap, 1.0), 0.0);
                    }
                    if px + gap < w {
                        context.fill_rectangle(&h_brush, Rect::new(px + gap, y_bar, w - (px + gap), 1.0), 0.0);
                    }
                    let v_brush = renderer.brush(0xD86E_E7B7);
                    if py > gap {
                        context.fill_rectangle(&v_brush, Rect::new(x_bar, 0.0, 1.0, py - gap), 0.0);
                    }
                    if py + gap < h {
                        context.fill_rectangle(&v_brush, Rect::new(x_bar, py + gap, 1.0, h - (py + gap)), 0.0);
                    }
                } else {
                    let ch_brush = renderer.brush(0xE8DC_E5EF);
                    if px > gap {
                        context.fill_rectangle(&ch_brush, Rect::new(0.0, y_bar, px - gap, 1.0), 0.0);
                    }
                    if px + gap < w {
                        context.fill_rectangle(&ch_brush, Rect::new(px + gap, y_bar, w - (px + gap), 1.0), 0.0);
                    }
                    if py > gap {
                        context.fill_rectangle(&ch_brush, Rect::new(x_bar, 0.0, 1.0, py - gap), 0.0);
                    }
                    if py + gap < h {
                        context.fill_rectangle(&ch_brush, Rect::new(x_bar, py + gap, 1.0, h - (py + gap)), 0.0);
                    }
                }

                if is_idle_select {
                    let (pb_argb, pb_w) = if hovering_grip {
                        (0xFFFD_E047, 1.35)
                    } else if frame.hover_highlight_id.is_some() {
                        (0xFF60_CDFF, 1.35)
                    } else {
                        (0xFFDC_E5EF, 1.0)
                    };
                    let pb_pen = renderer.pen(pb_argb, pb_w);
                    context.draw_rectangle_outline(
                        &pb_pen,
                        Rect::new(px - 4.5, py - 4.5, 9.0, 9.0),
                        0.0,
                    );
                } else if frame.aids.osnap && frame.marquee.is_none() {
                    let ap_pen = renderer.dashed_pen(0x5594_A3B8, 1.0, DASH_APERTURE);
                    context.draw_rectangle_outline(
                        &ap_pen,
                        Rect::new(px - 9.0, py - 9.0, 18.0, 18.0),
                        0.0,
                    );
                }
            }

            // Context-sensitive vector CAD command badge near cursor (pooled + batched)
            draw_cursor_tool_badge(&mut renderer, context, active_tool, px, py, w, h);

            if frame.hover_overlap_count > 1 && frame.aids.selection_cycling && is_idle_select {
                let bx = (px + 12.0).clamp(4.0, (w - 22.0).max(4.0));
                let by = (py + 12.0).clamp(4.0, (h - 22.0).max(4.0));
                let sq_pen = renderer.pen(0xFFFF_E58C, 1.15);
                context.draw_rectangle_outline(&sq_pen, Rect::new(bx, by, 9.0, 9.0), 0.0);
                context.draw_rectangle_outline(&sq_pen, Rect::new(bx + 4.0, by + 4.0, 9.0, 9.0), 0.0);
            }

            let typed_buf = state.cmd_input.get_untracked();
            let hud_display = if !typed_buf.is_empty() && frame.aids.dynamic_input {
                Some(match &frame.dynamic_hud {
                    Some(base) => format!("{base}  ▶ {typed_buf}▶"),
                    None => format!("▶ {typed_buf}▶"),
                })
            } else {
                frame.dynamic_hud.clone()
            };
            if let Some(ref hud) = hud_display {
                let is_typing = !typed_buf.is_empty();
                let hud_bg = renderer.brush(if is_typing { 0xFA1B_2D42 } else { 0xF5F0_F3F7 });
                let hud_border = renderer.pen(
                    if is_typing { 0xFF60_CDFF } else { 0xFF7A_9BBB },
                    if is_typing { 1.4 } else { 1.0 },
                );
                let hud_fg = if is_typing { 0xFFF5_F9FF } else { 0xFF1B_2531 };
                let box_w = (hud.len() as f64 * 6.8 + 16.0).clamp(110.0, 420.0);
                let hud_y_offset = if frame.polar_guide.is_some() || frame.active_snap.is_some() {
                    30.0
                } else {
                    22.0
                };
                let hx = (px + 18.0).clamp(4.0, (w - box_w - 4.0).max(4.0));
                let hy = (py + hud_y_offset).clamp(4.0, (h - 26.0).max(4.0));
                let rect = Rect::new(hx, hy, box_w, 22.0);
                context.fill_rectangle(&hud_bg, rect, 3.0);
                context.draw_rectangle_outline(&hud_border, rect, 3.0);
                renderer.draw_cached_mono_label(context, hud, hx + 6.0, hy + 4.0, 11.0, hud_fg);
            } else if let Some(ref roll_rc) = rollover {
                let (ref ty, ref layer, argb, ref detail) = **roll_rc;
                let line1 = format!("{ty}  ·  Layer: {layer}");
                let max_chars = line1.chars().count().max(detail.chars().count());
                let box_w = (max_chars as f64 * 6.4 + 26.0).clamp(150.0, 320.0);
                let box_h = 38.0;
                let tx = (px + 16.0).clamp(6.0, (w - box_w - 6.0).max(6.0));
                let ty_pos = if frame.active_snap.is_some() {
                    (py + 20.0).clamp(6.0, (h - box_h - 6.0).max(6.0))
                } else {
                    (py - box_h - 14.0).clamp(6.0, (h - box_h - 6.0).max(6.0))
                };
                let tip_bg = renderer.brush(0xEE1E_252E);
                let tip_border = renderer.pen(0xFF47_5569, 1.0);
                let rect = Rect::new(tx, ty_pos, box_w, box_h);
                context.fill_rectangle(&tip_bg, rect, 4.0);
                context.draw_rectangle_outline(&tip_border, rect, 4.0);
                let swatch = renderer.brush(ensure_dark_bg_contrast(argb));
                context.fill_rectangle(&swatch, Rect::new(tx + 7.0, ty_pos + 7.0, 9.0, 9.0), 2.0);
                renderer.draw_cached_mono_label(context, &line1, tx + 21.0, ty_pos + 4.0, 10.5, 0xFFF1_F5F9);
                renderer.draw_cached_mono_label(context, detail, tx + 21.0, ty_pos + 20.0, 10.0, 0xFF94_A3B8);
            }
        }

        drop(renderer);
        context.pop(clip);
    }
}

/// Draws a miniature vector CAD command badge near the cursor for active Modify/Zoom/Measure tools.
fn draw_cursor_tool_badge(
    renderer: &mut ViewportRendererState,
    context: &mut DrawingContext,
    tool: ActiveTool,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
) {
    let bx = (px + 10.0).clamp(4.0, (w - 22.0).max(4.0));
    let by = (py + 10.0).clamp(4.0, (h - 22.0).max(4.0));
    let badge_rect = Rect::new(bx, by, 16.0, 16.0);
    let draw_bg = |r: &mut ViewportRendererState, ctx: &mut DrawingContext, accent: u32| {
        let bg = r.brush(0xD818_202A);
        let pen = r.pen(accent, 1.0);
        ctx.fill_rectangle(&bg, badge_rect, 3.0);
        ctx.draw_rectangle_outline(&pen, badge_rect, 3.0);
    };

    match tool {
        ActiveTool::ZoomWindow => {
            draw_bg(renderer, context, 0xFF60_CDFF);
            let p = renderer.pen(0xFF94_CCEB, 1.25);
            context.draw_ellipse(None, Some(&p), Rect::new(bx + 3.0, by + 3.0, 7.0, 7.0));
            context.draw_line(&p, Point::new(bx + 9.0, by + 9.0), Point::new(bx + 13.0, by + 13.0));
        }
        ActiveTool::Move | ActiveTool::Stretch => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let segs = [
                ((bx + 3.0, by + 8.0), (bx + 13.0, by + 8.0)),
                ((bx + 8.0, by + 3.0), (bx + 8.0, by + 13.0)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFED_CF94, 1.2, 0);
        }
        ActiveTool::Copy | ActiveTool::ArrayRect | ActiveTool::ArrayPolar => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let p = renderer.pen(0xFFED_CF94, 1.15);
            context.draw_rectangle_outline(&p, Rect::new(bx + 3.0, by + 3.0, 6.5, 6.5), 0.0);
            context.draw_rectangle_outline(&p, Rect::new(bx + 6.5, by + 6.5, 6.5, 6.5), 0.0);
        }
        ActiveTool::Rotate => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let p = renderer.pen(0xFFED_CF94, 1.2);
            context.draw_ellipse(None, Some(&p), Rect::new(bx + 3.5, by + 3.5, 9.0, 9.0));
            context.draw_line(&p, Point::new(bx + 11.0, by + 3.0), Point::new(bx + 13.0, by + 6.0));
        }
        ActiveTool::Scale => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let p = renderer.pen(0xFFED_CF94, 1.15);
            context.draw_rectangle_outline(&p, Rect::new(bx + 3.0, by + 7.0, 5.5, 5.5), 0.0);
            let segs = [
                ((bx + 8.0, by + 8.0), (bx + 13.0, by + 3.0)),
                ((bx + 10.0, by + 3.0), (bx + 13.0, by + 3.0)),
                ((bx + 13.0, by + 3.0), (bx + 13.0, by + 6.0)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFED_CF94, 1.15, 0);
        }
        ActiveTool::Mirror => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let segs = [
                ((bx + 8.0, by + 2.5), (bx + 8.0, by + 13.5)),
                ((bx + 3.5, by + 8.0), (bx + 6.0, by + 5.0)),
                ((bx + 12.5, by + 8.0), (bx + 10.0, by + 5.0)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFED_CF94, 1.2, 0);
        }
        ActiveTool::Trim | ActiveTool::Extend | ActiveTool::Break | ActiveTool::BreakAtPoint => {
            draw_bg(renderer, context, 0xFFF8_7171);
            let segs = [
                ((bx + 4.0, by + 4.0), (bx + 12.0, by + 12.0)),
                ((bx + 12.0, by + 4.0), (bx + 4.0, by + 12.0)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFF8_7171, 1.25, 0);
        }
        ActiveTool::Offset | ActiveTool::Fillet | ActiveTool::Chamfer => {
            draw_bg(renderer, context, 0xFFED_CF94);
            let segs = [
                ((bx + 3.5, by + 12.5), (bx + 3.5, by + 3.5)),
                ((bx + 3.5, by + 3.5), (bx + 12.5, by + 3.5)),
                ((bx + 7.5, by + 12.5), (bx + 7.5, by + 7.5)),
                ((bx + 7.5, by + 7.5), (bx + 12.5, by + 7.5)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFED_CF94, 1.2, 0);
        }
        ActiveTool::MeasureDistance | ActiveTool::MeasureArea => {
            draw_bg(renderer, context, 0xFFC4_B9EF);
            let segs = [
                ((bx + 3.0, by + 11.5), (bx + 13.0, by + 4.5)),
                ((bx + 6.0, by + 9.0), (bx + 7.5, by + 11.0)),
                ((bx + 9.5, by + 6.5), (bx + 11.0, by + 8.5)),
            ];
            renderer.draw_segments_batched(context, &segs, 0xFFC4_B9EF, 1.2, 0);
        }
        _ => {}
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
        let stride = fb.row_bytes().max(0) as usize;
        let src_row_bytes = (w as usize) * 4;
        fb.with_data(&mut |dst| {
            if stride == src_row_bytes {
                let n = dst.len().min(rgba.len());
                dst[..n].copy_from_slice(&rgba[..n]);
            } else if stride >= src_row_bytes {
                for y in 0..(h as usize) {
                    let s0 = y * src_row_bytes;
                    let d0 = y * stride;
                    if s0 + src_row_bytes <= rgba.len() && d0 + src_row_bytes <= dst.len() {
                        dst[d0..d0 + src_row_bytes]
                            .copy_from_slice(&rgba[s0..s0 + src_row_bytes]);
                    }
                }
            }
        });
        fb.dispose();
        context.draw_image(wb, dest);
    }
}

fn viewport_heading_flyout_btn(label: &str, tooltip: &str, flyout: Ref<MenuFlyout>) -> Element {
    button()
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(theme::brush_argb(0xCC, theme::COLOR_CHROME)))
        .border_brush(Some(theme::brush_argb(0xAA, theme::COLOR_BORDER_SUBTLE)))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .foreground(Some(brush_text_primary()))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .flyout(Some(flyout.upcast()))
        .child(
            text_block()
                .text(label.to_string())
                .font_size(10.5)
                .vertical_alignment(VerticalAlignment::Center),
        )
        .into()
}

/// Interactive CAD Viewport host combining `CadViewportControl` with clickable HUD overlays:
/// - Top-left in-canvas translucent Viewport Control flyouts (`[-]`, `[Top]`, `[FerroUI Vector]`, `[Model]`)
/// - Floating Quick Properties card (`Ctrl+Shift+P` / Status Bar `QP`)
/// - Top-right ViewCube + Home/North Compass & Floating Navigation Bar (`Pan`, `+`, `−`, `Fit`, `Proj`)
/// - Bottom-left 2D/3D UCS Triad
/// - Top-center View Notices (Read-only Snapshot, Block Editor, Active Edit Diff Preview)
/// - Bottom-center Toast notification banner
/// - Floating Selection Cycling popup (with color swatches & live hover highlight) & Right-Click Context Menu
pub fn build_viewport_overlay_host(
    state: Rc<StudioAppState>,
    vp_ctrl: Ref<CadViewportControl>,
) -> Element {
    let vp_for_host = vp_ctrl.clone();
    let canvas_host = border()
        .background(Some(brush_bg_panel()))
        .with(move |b| {
            let as_ctrl: &Ref<Control> = vp_for_host.upcast_ref();
            b.set_child(Some(as_ctrl.clone()));
        });

    // Top-left interactive in-canvas Viewport Control Menus (`[-]`, `[Projection]`, `[Visual Style]`, `[Layout]`)
    let s_hdr = Rc::clone(&state);
    let heading_bar = border()
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Top)
        .margin(Thickness::new(10.0, 8.0, 0.0, 0.0))
        .child(dynamic(move || -> Element {
            let _ = s_hdr.rev.get();
            let show_vc = s_hdr.viewport_show_viewcube.get();
            let show_nav = s_hdr.viewport_show_navbar.get();
            let show_ucs = s_hdr.viewport_show_ucs.get();
            let qp_on = s_hdr.quick_props_enabled.get();
            let (proj, backend, layout, layouts, grid_on, lwt_on, graph_on, bedit_active) = {
                let ctrl = s_hdr.controller.borrow();
                let doc = ctrl.active_doc();
                (
                    ctrl.viewport_projection,
                    ctrl.render_backend,
                    doc.active_layout.clone(),
                    doc.studio.layouts(),
                    ctrl.aids.grid,
                    ctrl.aids.lineweight_display,
                    ctrl.aids.graph_overlay,
                    doc.studio.active_block.is_some(),
                )
            };

            // 1. [-] Viewport Configuration Flyout
            let vp_fly = MenuFlyout::new();
            vp_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new("Zoom Extents".to_string())));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| {
                    s.controller.borrow_mut().zoom_extents();
                    s.refresh();
                });
                vp_fly.items().add(Some(Control::boxed(mi)));
            }
            for (lbl, checked, action) in [
                ("ViewCube", show_vc, 0u8),
                ("Navigation Bar", show_nav, 1u8),
                ("UCS Icon", show_ucs, 2u8),
                ("Grid (F7)", grid_on, 3u8),
                ("Quick Properties (Ctrl+Shift+P)", qp_on, 4u8),
            ] {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(format!(
                    "{} {lbl}",
                    if checked { "✓" } else { "□" }
                ))));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| match action {
                    0 => s.viewport_show_viewcube.update(|v| *v = !*v),
                    1 => s.viewport_show_navbar.update(|v| *v = !*v),
                    2 => s.viewport_show_ucs.update(|v| *v = !*v),
                    3 => {
                        s.controller.borrow_mut().aids.grid = !grid_on;
                        s.refresh();
                    }
                    _ => s.quick_props_enabled.update(|v| *v = !*v),
                });
                vp_fly.items().add(Some(Control::boxed(mi)));
            }

            // 2. [Top / SE Iso / Perspective] View Controls Flyout
            let proj_fly = MenuFlyout::new();
            proj_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for mode in [
                ViewportProjectionMode::Top2D,
                ViewportProjectionMode::Isometric,
                ViewportProjectionMode::Perspective,
            ] {
                let mi = MenuItem::new();
                let is_cur = proj == mode;
                mi.set_header(Some(Rc::new(format!(
                    "{} {}",
                    if is_cur { "●" } else { "○" },
                    mode.label()
                ))));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| {
                    s.controller.borrow_mut().set_viewport_projection(mode);
                    s.refresh();
                });
                proj_fly.items().add(Some(Control::boxed(mi)));
            }
            {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new("Zoom Extents".to_string())));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| {
                    s.controller.borrow_mut().zoom_extents();
                    s.refresh();
                });
                proj_fly.items().add(Some(Control::boxed(mi)));
            }

            // 3. [Visual Style / Render Backend] Flyout
            let style_fly = MenuFlyout::new();
            style_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for mode in [
                RenderBackendMode::FerroVector,
                RenderBackendMode::ProGpuRaster,
                RenderBackendMode::SkiaRaster,
                RenderBackendMode::SvgPreview,
            ] {
                let mi = MenuItem::new();
                let is_cur = backend == mode;
                mi.set_header(Some(Rc::new(format!(
                    "{} {}",
                    if is_cur { "●" } else { "○" },
                    mode.label()
                ))));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| {
                    s.controller.borrow_mut().render_backend = mode;
                    s.refresh();
                });
                style_fly.items().add(Some(Control::boxed(mi)));
            }
            for (lbl, checked, is_lwt) in [
                ("Show Lineweights (LWT)", lwt_on, true),
                ("Topology Graph Overlay", graph_on, false),
            ] {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(format!(
                    "{} {lbl}",
                    if checked { "✓" } else { "□" }
                ))));
                let s = Rc::clone(&s_hdr);
                mi.click(move |_, _| {
                    let mut c = s.controller.borrow_mut();
                    if is_lwt {
                        c.aids.lineweight_display = !c.aids.lineweight_display;
                    } else {
                        c.aids.graph_overlay = !c.aids.graph_overlay;
                    }
                    drop(c);
                    s.refresh();
                });
                style_fly.items().add(Some(Control::boxed(mi)));
            }

            // 4. [Model / Layout] Space Switcher Flyout
            let layout_fly = MenuFlyout::new();
            layout_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for l_name in layouts {
                let mi = MenuItem::new();
                let is_cur = l_name.eq_ignore_ascii_case(&layout);
                mi.set_header(Some(Rc::new(format!(
                    "{} {l_name}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s = Rc::clone(&s_hdr);
                let target = l_name.clone();
                mi.click(move |_, _| {
                    if bedit_active {
                        s.controller.borrow_mut().toast_message = Some(
                            "Close Block Editor (BSAVE / BCLOSE) before switching layouts."
                                .to_string(),
                        );
                        s.refresh();
                    } else {
                        s.controller.borrow_mut().set_active_layout(target.clone());
                        s.refresh();
                    }
                });
                layout_fly.items().add(Some(Control::boxed(mi)));
            }

            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(viewport_heading_flyout_btn(
                    "[-]",
                    "Viewport Controls (ViewCube, NavBar, UCS, Grid, Quick Properties)",
                    vp_fly,
                ))
                .child(viewport_heading_flyout_btn(
                    &format!("[{}]", proj.label()),
                    "Viewport Projection (Top 2D, SE Iso, Perspective)",
                    proj_fly,
                ))
                .child(viewport_heading_flyout_btn(
                    &format!("[{}]", backend.label()),
                    "Visual Style & Rendering Engine",
                    style_fly,
                ))
                .child(viewport_heading_flyout_btn(
                    &format!("[{layout}]"),
                    "Active Model / Paper Space Layout",
                    layout_fly,
                ))
                .into()
        }));

    // Floating Quick Properties Card (shown when QP is enabled & entities are selected)
    let s_qp = Rc::clone(&state);
    let quick_props_card = border()
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Top)
        .margin(Thickness::new(12.0, 38.0, 0.0, 0.0))
        .child(dynamic(move || -> Element {
            let _ = s_qp.rev.get();
            if !s_qp.quick_props_enabled.get() {
                return border().width(0.0).height(0.0).into();
            }
            let (summary_title, rows, argb, cur_layer, cur_lt, layers, linetypes) = {
                let ctrl = s_qp.controller.borrow();
                let count = ctrl.active_doc().studio.selection.len();
                if count == 0 {
                    return border().width(0.0).height(0.0).into();
                }
                let qrows = ctrl.quick_property_rows();
                let ty_label = qrows
                    .first()
                    .map(|r| r.object_type.clone())
                    .unwrap_or_else(|| "Entity".to_string());
                let title = if count == 1 {
                    format!("Quick Properties — {ty_label}")
                } else {
                    format!("Quick Properties — {count} Objects")
                };
                let layer_val = qrows
                    .iter()
                    .find(|r| r.property == "Layer")
                    .map(|r| r.value.clone())
                    .unwrap_or_else(|| "0".to_string());
                (
                    title,
                    qrows,
                    ctrl.selected_primary_color_argb(),
                    layer_val,
                    ctrl.selected_common_linetype(),
                    ctrl.layer_rows(""),
                    ctrl.all_linetype_names(),
                )
            };

            let s_close = Rc::clone(&s_qp);
            let s_col = Rc::clone(&s_qp);

            // Layer flyout
            let layer_fly = MenuFlyout::new();
            layer_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for l in layers.into_iter().take(24) {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(l.name.clone())));
                let s = Rc::clone(&s_qp);
                let ln = l.name.clone();
                mi.click(move |_, _| {
                    s.controller.borrow_mut().apply_selected_property("Layer", &ln);
                    s.refresh();
                });
                layer_fly.items().add(Some(Control::boxed(mi)));
            }

            // Linetype flyout
            let lt_fly = MenuFlyout::new();
            lt_fly.set_placement(PlacementMode::BottomEdgeAlignedLeft);
            for lt in linetypes.into_iter().take(20) {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(lt.clone())));
                let s = Rc::clone(&s_qp);
                let lt_c = lt.clone();
                mi.click(move |_, _| {
                    s.controller.borrow_mut().apply_selected_linetype(&lt_c);
                    s.refresh();
                });
                lt_fly.items().add(Some(Control::boxed(mi)));
            }

            let mut body = stack_panel().spacing(4.0);
            body = body.child(
                grid()
                    .column_definitions("*,Auto")
                    .child(
                        text_block()
                            .grid_column(0)
                            .text(summary_title)
                            .font_size(11.0)
                            .foreground(Some(brush_text_accent()))
                            .vertical_alignment(VerticalAlignment::Center),
                    )
                    .child(
                        chrome_btn("×", move || {
                            s_close.quick_props_enabled.set(false);
                        })
                        .grid_column(1),
                    ),
            );

            // Compact inline controls row: ColorPicker + Layer + Linetype
            body = body.child(
                stack_panel()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .child(cad_color_picker(argb, move |r, g, b| {
                        if s_col
                            .with_ctrl_mut(|c| {
                                c.apply_selected_color_rgb(r, g, b);
                            })
                            .is_some()
                        {
                            s_col.refresh();
                        }
                    }))
                    .child(
                        button()
                            .height(22.0)
                            .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                            .classes("cad-chrome-btn")
                            .flyout(Some(layer_fly.upcast()))
                            .child(
                                text_block()
                                    .text(format!("Layer: {cur_layer} ▼"))
                                    .font_size(10.0)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    )
                    .child(
                        button()
                            .height(22.0)
                            .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                            .classes("cad-chrome-btn")
                            .flyout(Some(lt_fly.upcast()))
                            .child(
                                text_block()
                                    .text(format!("{cur_lt} ▼"))
                                    .font_size(10.0)
                                    .foreground(Some(brush_text_primary())),
                            ),
                    ),
            );

            // Key geometric summary rows
            for row in rows
                .into_iter()
                .filter(|r| !matches!(r.property.as_str(), "Layer" | "Color" | "Linetype"))
                .take(5)
            {
                body = body.child(
                    grid()
                        .column_definitions("86,*")
                        .child(
                            text_block()
                                .grid_column(0)
                                .text(row.property)
                                .font_size(10.0)
                                .foreground(Some(brush_text_muted())),
                        )
                        .child(
                            text_block()
                                .grid_column(1)
                                .text(row.value)
                                .font_size(10.0)
                                .foreground(Some(brush_text_bright())),
                        ),
                );
            }

            border()
                .width(248.0)
                .background(Some(theme::brush_argb(0xEA, theme::COLOR_POPUP_BG)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_POPUP_BORDER)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                .padding(Thickness::uniform(8.0))
                .child(body)
                .into()
        }));

    // Top-right ViewCube + Compass & Floating Translucent Navigation Bar (`ferroui-cad-controls`)
    let s_cube = Rc::clone(&state);
    let s_north = Rc::clone(&state);
    let view_cube = ferroui_cad_controls::CadViewCube::new(
        "TOP",
        move || {
            s_cube.controller.borrow_mut().cycle_viewport_projection();
            s_cube.refresh();
        },
        move || {
            s_north.controller.borrow_mut().zoom_extents();
            s_north.refresh();
        },
    );
    let s_cube_sync = Rc::clone(&state);
    let vc_sync = view_cube.clone();
    effect(move || {
        let _ = s_cube_sync.rev.get();
        let proj = s_cube_sync.controller.borrow().viewport_projection;
        let lbl = match proj {
            ViewportProjectionMode::Top2D => "TOP",
            ViewportProjectionMode::Isometric => "ISO",
            ViewportProjectionMode::Perspective => "PERSP",
        };
        vc_sync.set_label(lbl);
    });

    let view_cube_wrap = border()
        .is_visible(state.viewport_show_viewcube)
        .child(view_cube);

    let s_nav = Rc::clone(&state);
    let nav_bar_wrap = border()
        .is_visible(state.viewport_show_navbar)
        .child(dynamic(move || -> Element {
            let _ = s_nav.rev.get();
            let pan_active = s_nav.controller.borrow().active_tool == ActiveTool::Pan;
            let s_nav_pan = Rc::clone(&s_nav);
            let s_nav_zi = Rc::clone(&s_nav);
            let s_nav_zo = Rc::clone(&s_nav);
            let s_nav_fit = Rc::clone(&s_nav);
            let s_nav_proj = Rc::clone(&s_nav);
            ferroui_cad_controls::cad_floating_nav_bar_with_state(
                ferroui_cad_controls::NavBarCallbacks {
                    on_pan: Rc::new(move || {
                        let mut c = s_nav_pan.controller.borrow_mut();
                        let next = if c.active_tool == ActiveTool::Pan {
                            ActiveTool::Select
                        } else {
                            ActiveTool::Pan
                        };
                        c.set_tool(next);
                        drop(c);
                        s_nav_pan.refresh();
                    }),
                    on_zoom_in: Rc::new(move || {
                        s_nav_zi.controller.borrow_mut().zoom_by(1.25);
                        s_nav_zi.refresh();
                    }),
                    on_zoom_out: Rc::new(move || {
                        s_nav_zo.controller.borrow_mut().zoom_by(0.8);
                        s_nav_zo.refresh();
                    }),
                    on_zoom_extents: Rc::new(move || {
                        s_nav_fit.controller.borrow_mut().zoom_extents();
                        s_nav_fit.refresh();
                    }),
                    on_projection: Rc::new(move || {
                        s_nav_proj.controller.borrow_mut().cycle_viewport_projection();
                        s_nav_proj.refresh();
                    }),
                },
                pan_active,
            )
        }));

    let right_hud = border()
        .horizontal_alignment(HorizontalAlignment::Right)
        .vertical_alignment(VerticalAlignment::Top)
        .margin(Thickness::new(0.0, 14.0, 14.0, 0.0))
        .child(
            stack_panel()
                .spacing(12.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(view_cube_wrap)
                .child(nav_bar_wrap),
        );

    // Bottom-left native 2D/3D UCS Triad (`ferroui-cad-controls`)
    let ucs_ctrl = ferroui_cad_controls::CadUcsTriad::new();
    let s_ucs_sync = Rc::clone(&state);
    let ucs_ref = ucs_ctrl.clone();
    effect(move || {
        let _ = s_ucs_sync.rev.get();
        let is_3d =
            s_ucs_sync.controller.borrow().viewport_projection != ViewportProjectionMode::Top2D;
        ucs_ref.set_projection_3d(is_3d);
    });
    let ucs_triad = border()
        .is_visible(state.viewport_show_ucs)
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Bottom)
        .margin(Thickness::new(16.0, 0.0, 0.0, 14.0))
        .is_hit_test_visible(false)
        .child(ucs_ctrl);

    // Top-center View Notices (Read-only Snapshot / Block Editor / Active Edit Diff Preview)
    let s_notice = Rc::clone(&state);
    let notices = border()
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Top)
        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
        .child(dynamic(move || -> Element {
            let _ = s_notice.rev.get();
            let (bedit, ro_rev, preview_label) = {
                let ctrl = s_notice.controller.borrow();
                (
                    ctrl.active_doc().studio.active_block.clone(),
                    ctrl.readonly_snapshot_rev,
                    ctrl.active_edit_preview.as_ref().map(|p| p.label.clone()),
                )
            };
            let mut stack = stack_panel().spacing(4.0);
            if let Some(blk) = bedit {
                let s1 = Rc::clone(&s_notice);
                let s2 = Rc::clone(&s_notice);
                stack = stack.child(
                    border()
                        .background(Some(brush_warn_bg()))
                        .border_brush(Some(brush_accent()))
                        .border_thickness(Thickness::uniform(1.0))
                        .padding(Thickness::new(10.0, 4.0, 8.0, 4.0))
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .vertical_alignment(VerticalAlignment::Center)
                                .spacing(6.0)
                                .child(
                                    text_block()
                                        .text(format!("BLOCK EDITOR: {blk}"))
                                        .font_size(11.0)
                                        .foreground(Some(brush_text_primary()))
                                        .vertical_alignment(VerticalAlignment::Center),
                                )
                                .child(chrome_btn("BSAVE", move || {
                                    s1.controller.borrow_mut().dispatch_catalog_target("BSAVE", "");
                                    s1.refresh();
                                }))
                                .child(chrome_btn("BCLOSE", move || {
                                    s2.controller.borrow_mut().dispatch_catalog_target("BCLOSE", "");
                                    s2.refresh();
                                })),
                        ),
                );
            }
            if let Some(rev) = ro_rev {
                let s_exit = Rc::clone(&s_notice);
                stack = stack.child(
                    border()
                        .background(Some(brush_info_bg()))
                        .border_brush(Some(brush_accent()))
                        .border_thickness(Thickness::uniform(1.0))
                        .padding(Thickness::new(10.0, 4.0, 8.0, 4.0))
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .vertical_alignment(VerticalAlignment::Center)
                                .spacing(6.0)
                                .child(
                                    text_block()
                                        .text(format!("Retained Snapshot r{rev} (Read-Only)"))
                                        .font_size(11.0)
                                        .foreground(Some(brush_text_primary()))
                                        .vertical_alignment(VerticalAlignment::Center),
                                )
                                .child(chrome_btn("Return to Live", move || {
                                    s_exit.controller.borrow_mut().exit_readonly_snapshot();
                                    s_exit.refresh();
                                })),
                        ),
                );
            }
            if let Some(lbl) = preview_label {
                let s_ap = Rc::clone(&s_notice);
                let s_ds = Rc::clone(&s_notice);
                stack = stack.child(
                    border()
                        .background(Some(brush_ok_bg()))
                        .border_brush(Some(brush_accent()))
                        .border_thickness(Thickness::uniform(1.0))
                        .padding(Thickness::new(10.0, 4.0, 8.0, 4.0))
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .vertical_alignment(VerticalAlignment::Center)
                                .spacing(6.0)
                                .child(
                                    text_block()
                                        .text(format!("EDIT PREVIEW: {lbl}"))
                                        .font_size(11.0)
                                        .foreground(Some(brush_text_primary()))
                                        .vertical_alignment(VerticalAlignment::Center),
                                )
                                .child(chrome_btn("Apply Diff", move || {
                                    s_ap.controller.borrow_mut().apply_active_edit_preview();
                                    s_ap.refresh();
                                }))
                                .child(chrome_btn("Discard", move || {
                                    s_ds.controller.borrow_mut().discard_active_edit_preview();
                                    s_ds.refresh();
                                })),
                        ),
                );
            }
            stack.into()
        }));

    // Bottom-center Toast Banner (Fluent WinUI dark card with subtle cyan accent stripe)
    let s_toast = Rc::clone(&state);
    let toast_overlay = border()
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Bottom)
        .margin(Thickness::new(0.0, 0.0, 0.0, 12.0))
        .child(dynamic(move || -> Element {
            let _ = s_toast.rev.get();
            let msg = s_toast.controller.borrow().toast_message.clone();
            let Some(text) = msg else {
                return stack_panel().into();
            };
            let s_x = Rc::clone(&s_toast);
            border()
                .background(Some(theme::brush_argb(0xF0, theme::COLOR_POPUP_BG)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_POPUP_BORDER)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                .padding(Thickness::new(0.0, 0.0, 8.0, 0.0))
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .vertical_alignment(VerticalAlignment::Center)
                        .spacing(8.0)
                        .child(
                            border()
                                .width(3.0)
                                .height(22.0)
                                .margin(Thickness::new(4.0, 4.0, 0.0, 4.0))
                                .corner_radius(CornerRadius::uniform(1.5))
                                .background(Some(theme::brush_rgb(theme::COLOR_ACCENT))),
                        )
                        .child(
                            text_block()
                                .text(text)
                                .font_size(11.5)
                                .foreground(Some(brush_text_bright()))
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .child(
                            button()
                                .width(20.0)
                                .height(20.0)
                                .min_height(0.0)
                                .padding(Thickness::uniform(0.0))
                                .horizontal_content_alignment(HorizontalAlignment::Center)
                                .vertical_content_alignment(VerticalAlignment::Center)
                                .class("cad-icon-btn")
                                .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                                .tool_tip_tip(Some(Rc::new("Dismiss".to_string()) as BoxedValue))
                                .on_click(move |_| {
                                    s_x.controller.borrow_mut().dismiss_toast();
                                    s_x.refresh();
                                })
                                .child(
                                    text_block()
                                        .text("×")
                                        .font_size(13.0)
                                        .foreground(Some(brush_text_muted()))
                                        .vertical_alignment(VerticalAlignment::Center),
                                ),
                        ),
                )
                .into()
        }));

    // Floating Selection Cycling Popup, Shift+Right-Click OSNAP Override Menu & Context Menu
    let s_pop = Rc::clone(&state);
    let popups = dynamic(move || -> Element {
        let _ = s_pop.rev.get();
        let osnap_pos = s_pop.osnap_override_menu_pos.get();
        let (cycle_popup, ctx_pos, last_cmd, has_sel, active_tool, cur_prompt, recents, has_clip) = {
            let ctrl = s_pop.controller.borrow();
            (
                ctrl.selection_cycling_popup.clone(),
                ctrl.context_menu_pos,
                ctrl.last_command.clone(),
                !ctrl.active_doc().studio.selection.is_empty(),
                ctrl.active_tool,
                ctrl.command_prompt(),
                ctrl.recent_commands(3),
                ctrl.clipboard.is_some(),
            )
        };

        // Shift+Right-Click One-Shot OSNAP Override Menu
        if let Some((ox, oy)) = osnap_pos {
            let mut col = stack_panel().spacing(2.5).child(
                text_block()
                    .text("OSNAP Override (One-Shot)")
                    .font_size(10.5)
                    .foreground(Some(brush_text_accent()))
                    .margin(Thickness::new(2.0, 0.0, 2.0, 2.0)),
            );
            for (lbl, tok) in [
                ("Endpoint (END)", "END"),
                ("Midpoint (MID)", "MID"),
                ("Center (CEN)", "CEN"),
                ("Quadrant (QUA)", "QUA"),
                ("Intersection (INT)", "INT"),
                ("Perpendicular (PER)", "PER"),
                ("Tangent (TAN)", "TAN"),
                ("Nearest (NEA)", "NEA"),
                ("Insertion (INS)", "INS"),
                ("None (NONE)", "NONE"),
            ] {
                let s_ov = Rc::clone(&s_pop);
                col = col.child(chrome_btn(lbl, move || {
                    s_ov.osnap_override_menu_pos.set(None);
                    let mode = match tok {
                        "END" => "Endpoint",
                        "MID" => "Midpoint",
                        "CEN" => "Center",
                        "QUA" => "Quadrant",
                        "INT" => "Intersection",
                        "PER" => "Perpendicular",
                        "TAN" => "Tangent",
                        "NEA" => "Nearest",
                        "INS" => "Insertion",
                        _ => "NONE",
                    };
                    if let Ok(mut ctrl) = s_ov.controller.try_borrow_mut() {
                        ctrl.one_shot_osnap = Some(mode);
                        ctrl.log_info(format!("One-shot OSNAP override: {mode}"));
                    }
                    s_ov.refresh();
                }));
            }
            let s_ds = Rc::clone(&s_pop);
            col = col.child(chrome_btn("Drafting Settings…", move || {
                s_ds.osnap_override_menu_pos.set(None);
                s_ds.modal.set(StudioModal::DraftingSettings);
            }));
            let (vw, vh) = s_pop
                .viewport_control
                .borrow()
                .as_ref()
                .map(|v| {
                    let b = v.bounds();
                    (b.width.max(320.0), b.height.max(240.0))
                })
                .unwrap_or((1000.0, 640.0));
            let mx = (ox + 6.0).clamp(8.0, (vw - 190.0).max(8.0));
            let my = (oy + 6.0).clamp(8.0, (vh - 340.0).max(8.0));
            return border()
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(mx, my, 0.0, 0.0))
                .background(Some(theme::brush_argb(0xF4, theme::COLOR_POPUP_BG)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                .padding(Thickness::uniform(7.0))
                .child(col)
                .into();
        }

        if let Some(((px, py), rows)) = cycle_popup {
            let mut col = stack_panel().spacing(3.0);
            let s_cl = Rc::clone(&s_pop);
            col = col.child(
                grid()
                    .column_definitions("*,Auto")
                    .child(
                        text_block()
                            .grid_column(0)
                            .text(format!("Selection ({})", rows.len()))
                            .font_size(11.0)
                            .foreground(Some(brush_text_accent()))
                            .vertical_alignment(VerticalAlignment::Center),
                    )
                    .child(
                        chrome_btn("×", move || {
                            let mut ctrl = s_cl.controller.borrow_mut();
                            ctrl.selection_cycling_popup = None;
                            ctrl.hover_highlight_entity = None;
                            drop(ctrl);
                            s_cl.refresh();
                        })
                        .grid_column(1),
                    ),
            );
            let row_count = rows.len();
            let row_colors: Vec<u32> = {
                let ctrl = s_pop.controller.borrow();
                rows.iter()
                    .map(|r| {
                        ctrl.rollover_entity_summary(&r.id)
                            .map(|(_, _, a, _)| a)
                            .unwrap_or(0xFFE4_E8EF)
                    })
                    .collect()
            };
            for (row, raw_argb) in rows.into_iter().zip(row_colors) {
                let s_pick = Rc::clone(&s_pop);
                let s_hov = Rc::clone(&s_pop);
                let id_c = row.id.clone();
                let id_hov = row.id.clone();
                let label = format!("{} [{}] ({})", row.short_type, row.layer, row.id.as_str());
                let swatch_argb = ensure_dark_bg_contrast(raw_argb);
                col = col.child(
                    button()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Left)
                        .padding(Thickness::new(6.0, 3.0, 8.0, 3.0))
                        .classes("cad-chrome-btn")
                        .on_click(move |_| {
                            let mut ctrl = s_pick.controller.borrow_mut();
                            ctrl.active_doc_mut().studio.selection = vec![id_c.clone()];
                            ctrl.selection_cycling_popup = None;
                            ctrl.hover_highlight_entity = None;
                            drop(ctrl);
                            s_pick.refresh();
                        })
                        .with(move |b| {
                            let s_h = Rc::clone(&s_hov);
                            let eid = id_hov.clone();
                            let _ = b.add_handler(InputElement::pointer_entered_event(), move |_, _| {
                                if let Ok(mut c) = s_h.controller.try_borrow_mut() {
                                    c.hover_highlight_entity = Some(eid.clone());
                                }
                                s_h.invalidate_viewport();
                            });
                        })
                        .child(
                            stack_panel()
                                .orientation(Orientation::Horizontal)
                                .spacing(6.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .child(
                                    border()
                                        .width(9.0)
                                        .height(9.0)
                                        .corner_radius(CornerRadius::uniform(2.0))
                                        .background(Some(make_brush(swatch_argb))),
                                )
                                .child(
                                    text_block()
                                        .text(label)
                                        .font_size(10.5)
                                        .foreground(Some(brush_text_primary())),
                                ),
                        ),
                );
            }
            let (vw, vh) = s_pop
                .viewport_control
                .borrow()
                .as_ref()
                .map(|v| {
                    let b = v.bounds();
                    (b.width.max(320.0), b.height.max(240.0))
                })
                .unwrap_or((1000.0, 640.0));
            let est_h = (36.0 + row_count as f64 * 28.0).min(300.0);
            let mx = (px + 12.0).clamp(8.0, (vw - 240.0).max(8.0));
            let my = (py + 12.0).clamp(8.0, (vh - est_h).max(8.0));
            return border()
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(mx, my, 0.0, 0.0))
                .background(Some(theme::brush_argb(0xF0, theme::COLOR_POPUP_BG)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_POPUP_BORDER)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                .padding(Thickness::uniform(7.0))
                .child(col)
                .into();
        }

        if let Some((cx, cy)) = ctx_pos {
            let mut col = stack_panel().spacing(3.0);
            if active_tool != ActiveTool::Select {
                // Active-Command Context Menu (Enter, Cancel, parsed [Option(K)] keywords, Snap Overrides, Pan/Zoom)
                col = col.child(
                    text_block()
                        .text(format!("Active: {}", active_tool.name()))
                        .font_size(10.5)
                        .foreground(Some(brush_text_accent()))
                        .margin(Thickness::new(2.0, 0.0, 2.0, 2.0)),
                );
                let s_ent = Rc::clone(&s_pop);
                col = col.child(chrome_btn("Enter (Finish)", move || {
                    if let Ok(mut ctrl) = s_ent.controller.try_borrow_mut() {
                        ctrl.context_menu_pos = None;
                        ctrl.finish_or_cancel_tool();
                    }
                    s_ent.refresh();
                }));
                let s_can = Rc::clone(&s_pop);
                col = col.child(chrome_btn("Cancel (Esc)", move || {
                    if let Ok(mut ctrl) = s_can.controller.try_borrow_mut() {
                        ctrl.context_menu_pos = None;
                        ctrl.cancel_tool();
                        ctrl.log_info("*Cancel*");
                    }
                    s_can.refresh();
                }));
                let (_, opts) = crate::command_bar::parse_prompt_options(&cur_prompt);
                for (opt_label, opt_cmd) in opts {
                    let s_o = Rc::clone(&s_pop);
                    col = col.child(chrome_btn(&opt_label, move || {
                        if let Ok(mut ctrl) = s_o.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                        }
                        s_o.execute_command(&opt_cmd);
                    }));
                }
                let s_ov = Rc::clone(&s_pop);
                col = col.child(chrome_btn("Snap Overrides (Shift+RClick)…", move || {
                    if let Ok(mut ctrl) = s_ov.controller.try_borrow_mut() {
                        ctrl.context_menu_pos = None;
                    }
                    s_ov.osnap_override_menu_pos.set(Some((cx, cy)));
                }));
                for (label, target) in [("Zoom Extents ('ZE)", "'ZE"), ("Pan", "PAN")] {
                    let s_it = Rc::clone(&s_pop);
                    col = col.child(chrome_btn(label, move || {
                        if let Ok(mut ctrl) = s_it.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                        }
                        s_it.execute_command(target);
                    }));
                }
            } else {
                // Idle / Selection Context Menu
                let repeat_label = format!("Repeat {last_cmd}");
                let s_rep = Rc::clone(&s_pop);
                col = col.child(chrome_btn(&repeat_label, move || {
                    let cmd = {
                        let mut ctrl = s_rep.controller.borrow_mut();
                        ctrl.context_menu_pos = None;
                        ctrl.last_command.clone()
                    };
                    s_rep.execute_command(&cmd);
                }));
                for rc_cmd in &recents {
                    if rc_cmd.eq_ignore_ascii_case(&last_cmd) {
                        continue;
                    }
                    let s_r = Rc::clone(&s_pop);
                    let c_str = rc_cmd.clone();
                    col = col.child(chrome_btn(&format!("Recent: {rc_cmd}"), move || {
                        if let Ok(mut ctrl) = s_r.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                        }
                        s_r.execute_command(&c_str);
                    }));
                }
                for (label, target) in [
                    ("Undo (Ctrl+Z)", "UNDO"),
                    ("Redo (Ctrl+Y)", "REDO"),
                    ("Pan", "PAN"),
                    ("Zoom Extents", "ZOOMEXTENTS"),
                    ("Zoom Window", "ZOOMWINDOW"),
                    ("Quick Select… (QSELECT)", "QSELECT"),
                    ("Properties (Ctrl+1)", "PROPERTIES"),
                    ("Select All (Ctrl+A)", "SELECTALL"),
                ] {
                    let s_it = Rc::clone(&s_pop);
                    col = col.child(chrome_btn(label, move || {
                        if let Ok(mut ctrl) = s_it.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                        }
                        s_it.execute_command(target);
                    }));
                }
                if has_clip {
                    let s_p = Rc::clone(&s_pop);
                    col = col.child(chrome_btn("Paste (Ctrl+V)", move || {
                        if let Ok(mut ctrl) = s_p.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                        }
                        s_p.execute_command("PASTECLIP");
                    }));
                }
                if has_sel {
                    for (label, target) in [
                        ("Cut (Ctrl+X)", "CUTCLIP"),
                        ("Copy to Clipboard (Ctrl+C)", "COPYCLIP"),
                        ("Copy with Base Point", "COPYBASE"),
                        ("Select Similar", "SELECTSIMILAR"),
                        ("List Properties (LIST)", "LIST"),
                        ("Move (M)", "MOVE"),
                        ("Copy (CO)", "COPY"),
                        ("Rotate (RO)", "ROTATE"),
                        ("Scale (SC)", "SCALE"),
                        ("Mirror (MI)", "MIRROR"),
                        ("Match Properties (MA)", "MATCHPROP"),
                        ("Isolate Layer (LAYISO)", "LAYISO"),
                        ("Explode (X)", "EXPLODE"),
                        ("Erase Selection (Del)", "ERASE"),
                    ] {
                        let s_it = Rc::clone(&s_pop);
                        col = col.child(chrome_btn(label, move || {
                            if let Ok(mut ctrl) = s_it.controller.try_borrow_mut() {
                                ctrl.context_menu_pos = None;
                            }
                            s_it.execute_command(target);
                        }));
                    }
                    let s_diff = Rc::clone(&s_pop);
                    col = col.child(chrome_btn("Stage Move Diff (+10,+10)", move || {
                        if let Ok(mut ctrl) = s_diff.controller.try_borrow_mut() {
                            ctrl.context_menu_pos = None;
                            ctrl.create_move_edit_preview(10.0, 10.0);
                            ctrl.open_palette(PaletteId::EditPreviews);
                        }
                        s_diff.sync_dock_active_palette();
                        s_diff.refresh();
                    }));
                }
            }
            let s_close = Rc::clone(&s_pop);
            col = col.child(chrome_btn("Close Menu", move || {
                if let Ok(mut ctrl) = s_close.controller.try_borrow_mut() {
                    ctrl.context_menu_pos = None;
                }
                s_close.refresh();
            }));
            // Clamp popup margin inside viewport so it never clips off bottom/right edges
            let (vw, vh) = s_pop
                .viewport_control
                .borrow()
                .as_ref()
                .map(|v| {
                    let b = v.bounds();
                    (b.width.max(320.0), b.height.max(240.0))
                })
                .unwrap_or((1000.0, 640.0));
            let est_h = if has_sel { 440.0 } else { 240.0 };
            let mx = (cx + 6.0).clamp(8.0, (vw - 200.0).max(8.0));
            let my = (cy + 6.0).clamp(8.0, (vh - est_h).max(8.0));
            return border()
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(mx, my, 0.0, 0.0))
                .max_height((vh - 16.0).max(200.0))
                .background(Some(theme::brush_argb(0xF2, theme::COLOR_POPUP_BG)))
                .border_brush(Some(theme::brush_rgb(theme::COLOR_POPUP_BORDER)))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_LG))
                .padding(Thickness::uniform(7.0))
                .child(scroll_viewer().child(col))
                .into();
        }

        stack_panel().into()
    });

    grid()
        .child(canvas_host)
        .child(heading_bar)
        .child(quick_props_card)
        .child(right_hud)
        .child(ucs_triad)
        .child(notices)
        .child(toast_overlay)
        .child(popups)
        .into()
}

fn make_brush(argb: u32) -> Rc<dyn IBrush> {
    Rc::new(ImmutableSolidColorBrush::new(argb_to_color(argb)))
}
