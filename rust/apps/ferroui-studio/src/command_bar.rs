use crate::chrome::chrome_btn;
use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_panel, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::input::Key;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::StudioCommandCatalog;
use std::rc::Rc;

/// Builds the AutoCAD-style Command Line (History log, Prompt, TextBox + Enter submit, Autocomplete chips).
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
                        chrome_btn(if history_open { "⌄" } else { "⌃" }, move || {
                            let mut ctrl = s_hist.controller.borrow_mut();
                            ctrl.command_history_open = !ctrl.command_history_open;
                            drop(ctrl);
                            s_hist.refresh();
                        })
                        .grid_column(0),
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
                            .on_key_down(move |e| {
                                if e.key == Key::Return {
                                    let val = s_enter.cmd_input.get();
                                    s_enter.controller.borrow_mut().execute_command_line(&val);
                                    s_enter.cmd_input.set(String::new());
                                    s_enter.refresh();
                                } else if e.key == Key::Escape {
                                    s_enter.controller.borrow_mut().cancel_tool();
                                    s_enter.cmd_input.set(String::new());
                                    s_enter.refresh();
                                }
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
                row = row.child(chrome_btn(&format!("{} ({})", entry.target, entry.label), move || {
                    s_run.controller.borrow_mut().dispatch_catalog_target(target, "");
                    s_run.cmd_input.set(String::new());
                    s_run.refresh();
                }));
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

/// Builds the Layout Bar (`Model`, Paper Space layouts, Selection count).
pub fn build_layout_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_panel()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (layouts, active_layout, sel_count, entity_count) = {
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
                )
            };

            let mut left = stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0);
            for lay in layouts {
                let is_sel = lay.eq_ignore_ascii_case(&active_layout);
                let s_l = Rc::clone(&s_dyn);
                let l_clone = lay.clone();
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
                            s_l.controller.borrow_mut().set_active_layout(l_clone.clone());
                            s_l.refresh();
                        })
                        .child(text_block().text(lay).font_size(10.5)),
                );
            }

            let sel_label = if sel_count == 0 {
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

/// Builds the Status Bar (live cursor X,Y,Z, revision, MODEL/PAPER, drafting aid toggles, render backend, settings).
pub fn build_status_bar(state: Rc<StudioAppState>) -> Element {
    let s_coord = Rc::clone(&state);
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_chrome()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
        .child(
            grid()
                .column_definitions("210,*")
                .child(
                    text_block()
                        .grid_column(0)
                        .text(move || s_coord.cursor_text.get())
                        .font_size(11.0)
                        .foreground(Some(brush_text_accent()))
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .child(
                    border()
                        .grid_column(1)
                        .child(dynamic(move || -> Element {
                            let _ = s_dyn.rev.get();
                        let (rev, space, aids, backend, zoom) = {
                            let ctrl = s_dyn.controller.borrow();
                            let doc = ctrl.active_doc();
                            (
                                doc.studio.current_snapshot().revision,
                                if doc.active_layout.eq_ignore_ascii_case("Model") {
                                    "MODEL"
                                } else {
                                    "PAPER"
                                },
                                ctrl.aids.clone(),
                                ctrl.render_backend,
                                doc.viewport.zoom,
                            )
                        };

                        let aid_btn = |label: &'static str, active: bool, toggle: fn(&mut netdxf_shadow_studio_ui::DraftingAids)| {
                            let s = Rc::clone(&s_dyn);
                            button()
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .background(Some(if active {
                                    brush_accent()
                                } else {
                                    brush_bg_card()
                                }))
                                .foreground(Some(brush_text_primary()))
                                .on_click(move |_| {
                                    toggle(&mut s.controller.borrow_mut().aids);
                                    s.refresh();
                                })
                                .child(text_block().text(label).font_size(10.0))
                        };

                        let s_be = Rc::clone(&s_dyn);
                        let s_set = Rc::clone(&s_dyn);

                        grid()
                            .column_definitions("*,Auto")
                            .child(
                                text_block()
                                    .grid_column(0)
                                    .text(format!("Rev {rev} · Zoom {zoom:.2}x · {space}"))
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_muted()))
                                    .vertical_alignment(VerticalAlignment::Center),
                            )
                            .child(
                                stack_panel()
                                    .grid_column(1)
                                    .orientation(Orientation::Horizontal)
                                    .spacing(3.0)
                                    .child(aid_btn("GRID", aids.grid, |a| a.grid = !a.grid))
                                    .child(aid_btn("SNAP", aids.snap, |a| a.snap = !a.snap))
                                    .child(aid_btn("ORTHO", aids.ortho, |a| a.ortho = !a.ortho))
                                    .child(aid_btn("POLAR", aids.polar, |a| a.polar = !a.polar))
                                    .child(aid_btn("OSNAP", aids.osnap, |a| a.osnap = !a.osnap))
                                    .child(aid_btn("DYN", aids.dynamic_input, |a| {
                                        a.dynamic_input = !a.dynamic_input
                                    }))
                                    .child(aid_btn("LWT", aids.lineweight_display, |a| {
                                        a.lineweight_display = !a.lineweight_display
                                    }))
                                    .child(aid_btn("GRAPH", aids.graph_overlay, |a| {
                                        a.graph_overlay = !a.graph_overlay
                                    }))
                                    .child(chrome_btn(backend.label(), move || {
                                        let mut ctrl = s_be.controller.borrow_mut();
                                        ctrl.render_backend = ctrl.render_backend.cycle();
                                        drop(ctrl);
                                        s_be.refresh();
                                    }))
                                    .child(chrome_btn("⚙", move || {
                                        s_set.modal.set(StudioModal::DraftingSettings);
                                    })),
                            )
                            .into()
                    })),
                ),
        )
        .into()
}
