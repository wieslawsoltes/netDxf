use crate::chrome::chrome_btn;
use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_panel, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroribbon::controls::{Ribbon, RibbonStatusBar, RibbonZoomControl};
use ferroui_base::input::Key;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::{Ref, Thickness};
use ferroui_controls::Control;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::StudioCommandCatalog;
use std::rc::Rc;

/// Builds the AutoCAD-style Command Line (History log, Up/Down recall, Tab autocomplete,
/// Ctrl+F2 Text Window button, Hide button, Prompt, TextBox + Enter submit, Autocomplete chips).
pub fn build_command_line(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let (visible, history_open, prompt, logs) = {
            let ctrl = s_dyn.controller.borrow();
            let recent: Vec<String> = ctrl
                .command_log
                .iter()
                .rev()
                .take(6)
                .rev()
                .map(|e| e.text.clone())
                .collect();
            (
                ctrl.command_line_visible,
                ctrl.command_history_open,
                ctrl.command_prompt(),
                recent,
            )
        };
        if !visible {
            return stack_panel().into();
        }

        let mut outer = stack_panel();
        if history_open {
            let mut log_col = stack_panel().spacing(1.0);
            for line in logs {
                log_col = log_col.child(
                    text_block()
                        .text(line)
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted())),
                );
            }
            outer = outer.child(
                border()
                    .background(Some(brush_bg_panel()))
                    .border_brush(Some(brush_border()))
                    .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
                    .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                    .max_height(86.0)
                    .child(scroll_viewer().child(log_col)),
            );
        }

        let s_enter = Rc::clone(&s_dyn);
        let s_submit = Rc::clone(&s_dyn);
        let s_hist = Rc::clone(&s_dyn);
        let s_win = Rc::clone(&s_dyn);
        let s_hide = Rc::clone(&s_dyn);
        let s_sug_state = Rc::clone(&s_dyn);

        let input_bar = border()
            .background(Some(brush_bg_chrome()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 1.0))
            .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
            .child(
                grid()
                    .column_definitions("Auto,Auto,*,Auto")
                    .child(
                        stack_panel()
                            .grid_column(0)
                            .orientation(Orientation::Horizontal)
                            .spacing(3.0)
                            .child(chrome_btn("×", move || {
                                s_hide.controller.borrow_mut().command_line_visible = false;
                                s_hide.refresh();
                            }))
                            .child(chrome_btn(if history_open { "⌄" } else { "⌃" }, move || {
                                let mut ctrl = s_hist.controller.borrow_mut();
                                ctrl.command_history_open = !ctrl.command_history_open;
                                drop(ctrl);
                                s_hist.refresh();
                            }))
                            .child(chrome_btn("F2 Log", move || {
                                s_win.modal.set(StudioModal::CommandTextWindow);
                            })),
                    )
                    .child(
                        text_block()
                            .grid_column(1)
                            .text(format!(" › {prompt} "))
                            .font_size(11.5)
                            .foreground(Some(brush_text_accent()))
                            .vertical_alignment(VerticalAlignment::Center),
                    )
                    .child(
                        text_box()
                            .grid_column(2)
                            .text(s_dyn.cmd_input.two_way())
                            .on_key_down(move |e| match e.key {
                                Key::Return => {
                                    let val = s_enter.cmd_input.get();
                                    s_enter.controller.borrow_mut().execute_command_line(&val);
                                    s_enter.cmd_input.set(String::new());
                                    s_enter.refresh();
                                }
                                Key::Escape => {
                                    s_enter.controller.borrow_mut().cancel_tool();
                                    s_enter.cmd_input.set(String::new());
                                    s_enter.refresh();
                                }
                                Key::Up => {
                                    if let Some(prev) =
                                        s_enter.controller.borrow_mut().recall_command_history(true)
                                    {
                                        s_enter.cmd_input.set(prev);
                                    }
                                }
                                Key::Down => {
                                    if let Some(next) = s_enter
                                        .controller
                                        .borrow_mut()
                                        .recall_command_history(false)
                                    {
                                        s_enter.cmd_input.set(next);
                                    }
                                }
                                Key::Tab => {
                                    let typed = s_enter.cmd_input.get();
                                    if let Some(first) =
                                        StudioCommandCatalog::search(&typed, 1).first()
                                    {
                                        s_enter.cmd_input.set(first.target.to_string());
                                    }
                                }
                                _ => {}
                            }),
                    )
                    .child(
                        chrome_btn("↵ Run", move || {
                            let val = s_submit.cmd_input.get();
                            s_submit.controller.borrow_mut().execute_command_line(&val);
                            s_submit.cmd_input.set(String::new());
                            s_submit.refresh();
                        })
                        .grid_column(3),
                    ),
            );

        // Live autocomplete suggestion chips when typing in the command box
        let suggestions = dynamic(move || -> Element {
            let typed = s_sug_state.cmd_input.get();
            if typed.trim().is_empty() {
                return stack_panel().into();
            }
            let hits = StudioCommandCatalog::search(&typed, 6);
            if hits.is_empty() {
                return stack_panel().into();
            }
            let mut row = stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0);
            for entry in hits {
                let s_run = Rc::clone(&s_sug_state);
                let target = entry.target;
                row = row.child(chrome_btn(
                    &format!("{} ({})", entry.target, entry.label),
                    move || {
                        s_run
                            .controller
                            .borrow_mut()
                            .dispatch_catalog_target(target, "");
                        s_run.cmd_input.set(String::new());
                        s_run.refresh();
                    },
                ));
            }
            border()
                .background(Some(brush_bg_panel()))
                .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
                .child(row)
                .into()
        });

        outer.child(input_bar).child(suggestions).into()
    })
}

/// Builds the Layout Bar (`Model`, Paper Space layouts, BEDIT lock guard, Selection count).
pub fn build_layout_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_panel()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (layouts, active_layout, sel_count, entity_count, in_bedit) = {
                let ctrl = s_dyn.controller.borrow();
                let doc = ctrl.active_doc();
                let mut l = doc.studio.layouts();
                if l.is_empty() {
                    l.push("Model".to_string());
                }
                (
                    l,
                    doc.active_layout.clone(),
                    doc.studio.selection.len(),
                    doc.studio.current_snapshot().entity_ids.len(),
                    doc.studio.active_block.clone(),
                )
            };

            let mut left = stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0);
            for lay in layouts {
                let is_sel = lay.eq_ignore_ascii_case(&active_layout);
                let s_l = Rc::clone(&s_dyn);
                let l_clone = lay.clone();
                let locked = in_bedit.is_some();
                left = left.child(
                    button()
                        .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
                        .background(Some(if is_sel {
                            brush_accent()
                        } else {
                            brush_bg_card()
                        }))
                        .foreground(Some(brush_text_primary()))
                        .on_click(move |_| {
                            if locked {
                                s_l.controller
                                    .borrow_mut()
                                    .log_error("Close Block Editor before switching layouts.");
                            } else {
                                s_l.controller.borrow_mut().set_active_layout(l_clone.clone());
                            }
                            s_l.refresh();
                        })
                        .child(text_block().text(lay).font_size(10.5)),
                );
            }

            let sel_label = if let Some(blk) = in_bedit {
                format!("BEDIT: {blk} · {sel_count} selected · {entity_count} entities")
            } else if sel_count == 0 {
                format!("No selection · {entity_count} entities")
            } else {
                format!("{sel_count} selected · {entity_count} entities")
            };

            grid()
                .column_definitions("*,Auto")
                .child(left.grid_column(0))
                .child(
                    text_block()
                        .grid_column(1)
                        .text(sel_label)
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted()))
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .into()
        }))
        .into()
}

/// Builds the native `RibbonStatusBar` with live coordinates, clickable MODEL/PAPER switch,
/// all drafting aid toggles (`GRID`, `SNAP`, `ORTHO`, `POLAR`, `OSNAP`, `OTRACK`, `DYN`,
/// `LWT`, `CYCLE`, `GRAPH`, `CMD`, `LOCKUI`), backend switcher, settings, and native `RibbonZoomControl`.
pub fn build_status_bar(state: Rc<StudioAppState>, ribbon: &Ref<Ribbon>) -> Element {
    let status_bar = RibbonStatusBar::new();
    status_bar.set_ribbon(Some(ribbon.clone()));

    let s_coord = Rc::clone(&state);
    let coord_block = text_block()
        .text(move || s_coord.cursor_text.get())
        .font_size(11.0)
        .foreground(Some(brush_text_accent()))
        .vertical_alignment(VerticalAlignment::Center)
        .width(190.0)
        .into_element()
        .mount();
    status_bar.items().add(Some(coord_block));

    let s_left = Rc::clone(&state);
    let left_dynamic = border()
        .vertical_alignment(VerticalAlignment::Center)
        .child(dynamic(move || -> Element {
            let _ = s_left.rev.get();
            let (rev, space, proj, layouts) = {
                let ctrl = s_left.controller.borrow();
                let doc = ctrl.active_doc();
                (
                    doc.studio.current_snapshot().revision,
                    if doc.active_layout.eq_ignore_ascii_case("Model") {
                        "MODEL"
                    } else {
                        "PAPER"
                    },
                    ctrl.viewport_projection.label(),
                    doc.studio.layouts(),
                )
            };
            let s_sp = Rc::clone(&s_left);
            let s_pj = Rc::clone(&s_left);
            stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(6.0)
                .child(
                    text_block()
                        .text(format!("r{rev}"))
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted()))
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .child(chrome_btn(space, move || {
                    let target = if space == "MODEL" {
                        layouts
                            .iter()
                            .find(|l| !l.eq_ignore_ascii_case("Model"))
                            .cloned()
                            .unwrap_or_else(|| "Model".to_string())
                    } else {
                        "Model".to_string()
                    };
                    s_sp.controller.borrow_mut().set_active_layout(target);
                    s_sp.refresh();
                }))
                .child(chrome_btn(proj, move || {
                    s_pj.controller.borrow_mut().cycle_viewport_projection();
                    s_pj.refresh();
                }))
                .into()
        }))
        .into_element()
        .mount();
    status_bar.items().add(Some(left_dynamic));

    // Right side: Drafting aids + Backend + Settings
    let s_right = Rc::clone(&state);
    let right_dynamic = border()
        .vertical_alignment(VerticalAlignment::Center)
        .child(dynamic(move || -> Element {
            let _ = s_right.rev.get();
            let (aids, backend, cmd_vis) = {
                let ctrl = s_right.controller.borrow();
                (ctrl.aids.clone(), ctrl.render_backend, ctrl.command_line_visible)
            };
            let mut row = stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(3.0);

            row = row
                .child(aid_toggle("GRID", aids.grid, Rc::clone(&s_right), |c| c.aids.grid = !c.aids.grid))
                .child(aid_toggle("SNAP", aids.snap, Rc::clone(&s_right), |c| c.aids.snap = !c.aids.snap))
                .child(aid_toggle("ORTHO", aids.ortho, Rc::clone(&s_right), |c| c.aids.ortho = !c.aids.ortho))
                .child(aid_toggle("POLAR", aids.polar, Rc::clone(&s_right), |c| c.aids.polar = !c.aids.polar))
                .child(aid_toggle("OSNAP", aids.osnap, Rc::clone(&s_right), |c| c.aids.osnap = !c.aids.osnap))
                .child(aid_toggle("OTRACK", aids.otrack, Rc::clone(&s_right), |c| c.aids.otrack = !c.aids.otrack))
                .child(aid_toggle("DYN", aids.dynamic_input, Rc::clone(&s_right), |c| c.aids.dynamic_input = !c.aids.dynamic_input))
                .child(aid_toggle("LWT", aids.lineweight_display, Rc::clone(&s_right), |c| c.aids.lineweight_display = !c.aids.lineweight_display))
                .child(aid_toggle("CYCLE", aids.selection_cycling, Rc::clone(&s_right), |c| c.aids.selection_cycling = !c.aids.selection_cycling))
                .child(aid_toggle("GRAPH", aids.graph_overlay, Rc::clone(&s_right), |c| c.aids.graph_overlay = !c.aids.graph_overlay))
                .child(aid_toggle("CMD", cmd_vis, Rc::clone(&s_right), |c| c.command_line_visible = !c.command_line_visible))
                .child(aid_toggle("LOCK", aids.lock_ui, Rc::clone(&s_right), |c| c.aids.lock_ui = !c.aids.lock_ui));

            let s_be = Rc::clone(&s_right);
            let s_set = Rc::clone(&s_right);
            row = row
                .child(chrome_btn(backend.label(), move || {
                    let mut ctrl = s_be.controller.borrow_mut();
                    ctrl.render_backend = ctrl.render_backend.cycle();
                    drop(ctrl);
                    s_be.refresh();
                }))
                .child(chrome_btn("⚙", move || {
                    s_set.modal.set(StudioModal::DraftingSettings);
                }));

            row.into()
        }))
        .into_element()
        .mount();
    status_bar.end_items().add(Some(right_dynamic));

    // Native FerroRibbon ZoomControl slider at far right of StatusBar
    let zoom_ctrl = RibbonZoomControl::new();
    zoom_ctrl.set_minimum(10.0);
    zoom_ctrl.set_maximum(500.0);
    zoom_ctrl.set_step(15.0);
    zoom_ctrl.set_numeric_value(100.0);
    let s_zoom = Rc::clone(&state);
    let _ = zoom_ctrl.value_changed(move |_, pct| {
        let mut ctrl = s_zoom.controller.borrow_mut();
        let target_zoom = (pct / 25.0).clamp(0.05, 500.0);
        ctrl.active_doc_mut().viewport.zoom = target_zoom;
        drop(ctrl);
        s_zoom.invalidate_viewport();
    });
    let s_zfit = Rc::clone(&state);
    let _ = zoom_ctrl.zoom_dialog_requested(move |_| {
        s_zfit.controller.borrow_mut().zoom_extents();
        s_zfit.refresh();
    });
    let zc_ctrl: Ref<Control> = zoom_ctrl.upcast();
    status_bar.end_items().add(Some(zc_ctrl));

    border()
        .background(Some(brush_bg_chrome()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
        .child(status_bar.into_element())
        .into()
}

fn aid_toggle(
    label: &str,
    on: bool,
    state: Rc<StudioAppState>,
    toggle: impl Fn(&mut netdxf_shadow_studio_ui::StudioController) + 'static,
) -> El<ferroui_controls::Button> {
    button()
        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
        .background(Some(if on { brush_accent() } else { brush_bg_card() }))
        .foreground(Some(if on {
            brush_text_primary()
        } else {
            brush_text_muted()
        }))
        .on_click(move |_| {
            toggle(&mut state.controller.borrow_mut());
            state.refresh();
        })
        .child(text_block().text(label.to_string()).font_size(10.0))
}
