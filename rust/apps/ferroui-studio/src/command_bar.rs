use crate::chrome::chrome_btn;
use crate::state::{
    brush_accent, brush_bg_cmd, brush_bg_cmd_input, brush_bg_layout_bar, brush_bg_status_bar,
    brush_border, brush_border_subtle, brush_lock_on, brush_status_off, brush_status_on,
    brush_text_accent, brush_text_bright, brush_text_muted, brush_text_primary, StudioAppState,
    StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{BoxedValue, CornerRadius, Ref, Thickness};
use ferroui_cad_controls::icons::shell_icon;
use ferroui_cad_controls::theme;
use ferroui_controls::{Control, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use ferroribbon::controls::{RibbonStatusBar, RibbonZoomControl};
use netdxf_shadow_studio_ui::{StudioCommandCatalog, StudioController};
use std::rc::Rc;

/// Extracts clickable AutoCAD `[Opt1/Opt2/...]` keyword options from a command prompt string.
fn parse_prompt_options(prompt: &str) -> (String, Vec<String>) {
    if let (Some(l), Some(r)) = (prompt.find('['), prompt.rfind(']'))
        && r > l + 1
    {
        let opts: Vec<String> = prompt[l + 1..r]
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        if !opts.is_empty() {
            let prefix = prompt[..l].trim_end().to_string();
            return (prefix, opts);
        }
    }
    (prompt.to_string(), Vec::new())
}

/// Authentic AutoCAD / Shadow Studio Command Line (`#282D35` history + `#343C48` input bar):
/// - Persistent `TextBox` mounted OUTSIDE `dynamic(...)` so focus is NEVER dropped between commands
/// - Tunnel-routed `Return`, `Escape`, `Up`/`Down` history recall, and `Tab` autocomplete
/// - Clickable AutoCAD `[Option]` keyword pills parsed directly from the active command prompt
/// - Floating compact autocomplete popup list with command target + description
/// - F2 history collapse/expand + Ctrl+F2 Text Window
pub fn build_command_bar(state: Rc<StudioAppState>) -> Element {
    // Persistent command input box mounted once so focus persists across rev updates
    let s_enter = Rc::clone(&state);
    let cmd_box = text_box()
        .text(state.cmd_input.two_way())
        .background(Some(brush_bg_cmd_input()))
        .foreground(Some(brush_text_bright()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
        .font_size(12.0)
        .with(move |tb| {
            let s_k = Rc::clone(&s_enter);
            let _ = tb.add_handler_with(
                InputElement::key_down_event(),
                move |_, e| match e.key {
                    Key::Return => {
                        let raw = s_k.cmd_input.get_untracked();
                        s_k.cmd_input.set(String::new());
                        s_k.execute_command(&raw);
                        e.set_handled(true);
                    }
                    Key::Escape => {
                        s_k.cmd_input.set(String::new());
                        s_k.controller.borrow_mut().cancel_tool();
                        s_k.refresh();
                        e.set_handled(true);
                    }
                    Key::Up => {
                        let prev = s_k.controller.borrow_mut().recall_command_history(true);
                        if let Some(prev) = prev {
                            s_k.cmd_input.set(prev);
                        }
                        e.set_handled(true);
                    }
                    Key::Down => {
                        let next = s_k.controller.borrow_mut().recall_command_history(false);
                        if let Some(next) = next {
                            s_k.cmd_input.set(next);
                        }
                        e.set_handled(true);
                    }
                    Key::Tab => {
                        let q = s_k.cmd_input.get_untracked();
                        if let Some(first) = StudioCommandCatalog::search(q.trim(), 1).first() {
                            s_k.cmd_input.set(first.target.to_string());
                            e.set_handled(true);
                        }
                    }
                    _ => {}
                },
                RoutingStrategies::TUNNEL,
                false,
            );
        });

    let s_hist = Rc::clone(&state);
    let history_area = dynamic(move || -> Element {
        let _ = s_hist.rev.get();
        if !s_hist.cmd_history_open.get() {
            return border().height(0.0).into();
        }
        let log_lines: Vec<String> = s_hist
            .controller
            .borrow()
            .command_log
            .iter()
            .rev()
            .take(12)
            .rev()
            .map(|e| e.text.clone())
            .collect();

        let mut hist_panel = stack_panel()
            .orientation(Orientation::Vertical)
            .spacing(1.5)
            .margin(Thickness::new(10.0, 4.0, 10.0, 4.0));
        for line in &log_lines {
            let color = if line.starts_with('>') {
                theme::brush_rgb(theme::COLOR_CMD_ECHO)
            } else if line.contains("Unknown")
                || line.contains("Invalid")
                || line.contains("failed")
                || line.contains("Error")
            {
                theme::brush_rgb(theme::COLOR_CMD_ERR)
            } else if line.contains("created")
                || line.contains("Saved")
                || line.contains("Exported")
                || line.contains("Applied")
                || line.contains("Moved")
                || line.contains("Copied")
            {
                theme::brush_rgb(theme::COLOR_CMD_OK)
            } else {
                brush_text_primary()
            };
            hist_panel = hist_panel.child(
                text_block()
                    .text(line.clone())
                    .font_size(11.0)
                    .foreground(Some(color)),
            );
        }
        scroll_viewer().min_height(36.0).child(hist_panel).into()
    });

    // Vertical AutoCAD-style autocomplete suggestions panel
    let s_ac = Rc::clone(&state);
    let suggestions = dynamic(move || -> Element {
        let q = s_ac.cmd_input.get();
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return border().height(0.0).into();
        }
        let matches = StudioCommandCatalog::search(trimmed, 6);
        if matches.is_empty() {
            return border().height(0.0).into();
        }
        let mut list = stack_panel()
            .orientation(Orientation::Vertical)
            .spacing(1.0)
            .margin(Thickness::new(8.0, 3.0, 8.0, 3.0));
        for (idx, entry) in matches.into_iter().enumerate() {
            let cmd_name = entry.target;
            let s_run = Rc::clone(&s_ac);
            list = list.child(
                button()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Left)
                    .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                    .background(Some(if idx == 0 {
                        theme::brush_rgb(0x2D3C4E)
                    } else {
                        theme::brush_rgb(0x232830)
                    }))
                    .border_brush(Some(if idx == 0 {
                        theme::brush_rgb(theme::COLOR_ACCENT)
                    } else {
                        theme::brush_argb(0, 0)
                    }))
                    .border_thickness(Thickness::new(if idx == 0 { 2.0 } else { 0.0 }, 0.0, 0.0, 0.0))
                    .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
                    .on_click(move |_| {
                        s_run.cmd_input.set(String::new());
                        s_run.execute_command(cmd_name);
                    })
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .child(
                                text_block()
                                    .text(entry.target)
                                    .width(108.0)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_accent())),
                            )
                            .child(
                                text_block()
                                    .text(entry.label)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_bright())),
                            )
                            .child(
                                text_block()
                                    .text(format!("— {}", entry.description))
                                    .font_size(10.0)
                                    .foreground(Some(brush_text_muted())),
                            ),
                    ),
            );
        }
        border()
            .background(Some(theme::brush_rgb(0x1E232B)))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .child(list)
            .into()
    });

    // Dynamic prompt text + clickable AutoCAD [Option] pills
    let s_prompt = Rc::clone(&state);
    let prompt_widget = dynamic(move || -> Element {
        let _ = s_prompt.rev.get();
        let prompt = s_prompt.controller.borrow().command_prompt();
        let (prefix, opts) = parse_prompt_options(&prompt);
        let mut row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .vertical_alignment(VerticalAlignment::Center)
            .margin(Thickness::new(0.0, 0.0, 6.0, 0.0))
            .child(
                text_block()
                    .text(format!("{prefix} "))
                    .font_size(11.5)
                    .foreground(Some(brush_text_accent()))
                    .vertical_alignment(VerticalAlignment::Center),
            );
        for opt in opts {
            let s_opt = Rc::clone(&s_prompt);
            let opt_cmd = opt.clone();
            row = row.child(
                button()
                    .height(20.0)
                    .padding(Thickness::new(6.0, 1.0, 6.0, 1.0))
                    .background(Some(theme::brush_rgb(0x2A323D)))
                    .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                    .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
                    .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
                    .tool_tip_tip(Some(
                        Rc::new(format!("Run option: {opt}")) as BoxedValue,
                    ))
                    .on_click(move |_| {
                        s_opt.execute_command(&opt_cmd);
                    })
                    .child(
                        text_block()
                            .text(opt)
                            .font_size(10.0)
                            .foreground(Some(brush_text_bright())),
                    ),
            );
        }
        row.into()
    });

    let s_hist_icon = Rc::clone(&state);
    let hist_chevron = dynamic(move || -> Element {
        let open = s_hist_icon.cmd_history_open.get();
        text_block()
            .text(if open { "⌄" } else { "⌃" })
            .font_size(12.0)
            .foreground(Some(brush_text_muted()))
            .into()
    });

    let s_exec = Rc::clone(&state);
    let s_f2_toggle = Rc::clone(&state);
    let s_f2_win = Rc::clone(&state);
    let s_hide = Rc::clone(&state);

    let input_bar = border()
        .height(30.0)
        .background(Some(brush_bg_cmd_input()))
        .border_brush(Some(theme::brush_rgb(theme::COLOR_CMD_INPUT_BORDER)))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
        .child(
            grid()
                .column_definitions("Auto,Auto,Auto,Auto,*,Auto,Auto")
                .child(
                    button()
                        .width(22.0)
                        .height(22.0)
                        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
                        .background(Some(theme::brush_argb(0, 0)))
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                        .tool_tip_tip(Some(
                            Rc::new("Hide Command Line (Ctrl+9)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            s_hide.controller.borrow_mut().command_line_visible = false;
                            s_hide.refresh();
                        })
                        .child(shell_icon("close", 11.0, theme::COLOR_TEXT_MUTED))
                        .grid_column(0),
                )
                .child(
                    button()
                        .width(22.0)
                        .height(22.0)
                        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
                        .background(Some(theme::brush_argb(0, 0)))
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                        .tool_tip_tip(Some(
                            Rc::new("Toggle Command History (F2)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| s_f2_toggle.cmd_history_open.update(|v| *v = !*v))
                        .child(hist_chevron)
                        .grid_column(1),
                )
                .child(
                    text_block()
                        .text("›")
                        .font_size(15.0)
                        .foreground(Some(theme::brush_rgb(theme::COLOR_CMD_PROMPT)))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(4.0, 0.0, 4.0, 0.0))
                        .grid_column(2),
                )
                .child(border().grid_column(3).child(prompt_widget))
                .child(cmd_box.grid_column(4))
                .child(
                    button()
                        .height(22.0)
                        .padding(Thickness::new(6.0, 1.0, 6.0, 1.0))
                        .margin(Thickness::new(4.0, 0.0, 3.0, 0.0))
                        .background(Some(theme::brush_rgb(theme::COLOR_STATUS_BTN_OFF)))
                        .border_brush(Some(brush_border_subtle()))
                        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
                        .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
                        .tool_tip_tip(Some(
                            Rc::new("Open Command History Text Window (Ctrl+F2)".to_string())
                                as BoxedValue,
                        ))
                        .on_click(move |_| s_f2_win.modal.set(StudioModal::CommandTextWindow))
                        .child(
                            text_block()
                                .text("F2")
                                .font_size(10.0)
                                .foreground(Some(brush_text_muted())),
                        )
                        .grid_column(5),
                )
                .child(
                    button()
                        .height(22.0)
                        .padding(Thickness::new(8.0, 1.0, 8.0, 1.0))
                        .background(Some(brush_accent()))
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                        .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
                        .foreground(Some(brush_text_bright()))
                        .tool_tip_tip(Some(
                            Rc::new("Execute Command (Enter)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            let raw = s_exec.cmd_input.get_untracked();
                            s_exec.cmd_input.set(String::new());
                            s_exec.execute_command(&raw);
                        })
                        .child(text_block().text("↵").font_size(12.0))
                        .grid_column(6),
                ),
        );

    border()
        .is_visible(state.cmd_line_visible)
        .background(Some(brush_bg_cmd()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .child(
            grid()
                .row_definitions("*,Auto,Auto")
                .child(border().grid_row(0).child(history_area))
                .child(border().grid_row(1).child(suggestions))
                .child(input_bar.grid_row(2)),
        )
        .into()
}

/// Shadow Studio Layout Bar (`27px`, `#242A33`, `#3C4857` active tab with `2px #6DBAF0` bottom border).
pub fn build_layout_bar(state: Rc<StudioAppState>) -> Element {
    let s = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s.rev.get();
        let (layouts, active, selected, visible, bedit) = {
            let ctrl = s.controller.borrow();
            let doc = ctrl.active_doc();
            (
                doc.studio.layouts(),
                doc.active_layout.clone(),
                doc.studio.selection.len(),
                doc.cached_scene
                    .as_ref()
                    .map(|sc| sc.items.len())
                    .unwrap_or(0),
                doc.studio.active_block.clone(),
            )
        };

        let mut row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Stretch);

        row = row.child(
            border()
                .padding(Thickness::new(6.0, 0.0, 4.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .child(shell_icon("layout", 14.0, theme::COLOR_TEXT_MUTED)),
        );

        for layout_name in layouts {
            let is_active = layout_name.eq_ignore_ascii_case(&active);
            let s_set = Rc::clone(&s);
            let name_clone = layout_name.clone();
            let bedit_active = bedit.is_some();
            row = row.child(
                border()
                    .background(Some(if is_active {
                        theme::brush_rgb(theme::COLOR_LAYOUT_ACTIVE)
                    } else {
                        theme::brush_argb(0, 0)
                    }))
                    .border_brush(Some(if is_active {
                        theme::brush_rgb(theme::COLOR_LAYOUT_ACCENT)
                    } else {
                        theme::brush_argb(0, 0)
                    }))
                    .border_thickness(Thickness::new(
                        0.0,
                        0.0,
                        0.0,
                        if is_active { 2.0 } else { 0.0 },
                    ))
                    .child(
                        button()
                            .padding(Thickness::new(10.0, 2.0, 10.0, 2.0))
                            .background(Some(theme::brush_argb(0, 0)))
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 0.0))
                            .foreground(Some(if is_active {
                                brush_text_bright()
                            } else {
                                brush_text_muted()
                            }))
                            .on_click(move |_| {
                                if bedit_active {
                                    s_set.controller.borrow_mut().toast_message = Some(
                                        "Close Block Editor (BSAVE / BCLOSE) before switching layouts."
                                            .to_string(),
                                    );
                                    s_set.refresh();
                                } else {
                                    s_set
                                        .controller
                                        .borrow_mut()
                                        .set_active_layout(name_clone.clone());
                                    s_set.refresh();
                                }
                            })
                            .child(text_block().text(layout_name).font_size(11.0)),
                    ),
            );
        }

        let right_info = text_block()
            .text(format!("{selected} selected · {visible} visible"))
            .font_size(10.5)
            .foreground(Some(brush_text_muted()))
            .vertical_alignment(VerticalAlignment::Center)
            .horizontal_alignment(HorizontalAlignment::Right);

        border()
            .height(27.0)
            .background(Some(brush_bg_layout_bar()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::new(4.0, 0.0, 10.0, 0.0))
            .child(
                grid()
                    .column_definitions("*,Auto")
                    .child(row.grid_column(0))
                    .child(right_info.grid_column(1)),
            )
            .into()
    })
}

/// Authentic AutoCAD / Shadow Studio Status Bar (`29px`, `#252B34`) built on native FerroRibbon
/// `RibbonStatusBar` + `RibbonZoomControl` with exact SVG drafting icons, OSNAP 9-mode flyout,
/// POLAR angle flyout, Annotation Scale flyout, Workspace Switching Gear flyout, LOCKUI 4-bit
/// FerroDock capability lock flyout, Clean Screen toggle, status customization, and two-way zoom.
pub fn build_status_bar(state: Rc<StudioAppState>) -> Element {
    let status_bar = RibbonStatusBar::new();

    let s_coord = Rc::clone(&state);
    let coord_host = border()
        .vertical_alignment(VerticalAlignment::Center)
        .child(dynamic(move || -> Element {
            if !s_coord.status_show_coords.get() {
                return border().width(0.0).into();
            }
            let text = s_coord.cursor_text.get();
            text_block()
                .text(text)
                .font_size(10.5)
                .foreground(Some(brush_text_accent()))
                .vertical_alignment(VerticalAlignment::Center)
                .width(196.0)
                .into()
        }))
        .into_element()
        .mount();
    status_bar.items().add(Some(coord_host));

    let s_left = Rc::clone(&state);
    let left_dynamic = border()
        .vertical_alignment(VerticalAlignment::Center)
        .child(dynamic(move || -> Element {
            let _ = s_left.rev.get();
            let (rev, space, proj, layouts, bedit_active) = {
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
                    doc.studio.active_block.is_some(),
                )
            };
            let s_sp = Rc::clone(&s_left);
            let s_pj = Rc::clone(&s_left);
            stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(4.0)
                .child(
                    text_block()
                        .text(format!("r{rev}"))
                        .font_size(10.5)
                        .foreground(Some(brush_text_muted()))
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .child(chrome_btn(space, move || {
                    if bedit_active {
                        s_sp.controller.borrow_mut().toast_message = Some(
                            "Close Block Editor (BSAVE / BCLOSE) before switching space."
                                .to_string(),
                        );
                        s_sp.refresh();
                        return;
                    }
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

    let s_right = Rc::clone(&state);
    let right_dynamic = border()
        .vertical_alignment(VerticalAlignment::Center)
        .child(dynamic(move || -> Element {
            let _ = s_right.rev.get();
            let show_labels = s_right.status_show_labels.get();
            let lock_mask = s_right.lock_ui_mask.get();
            let anno_scale = s_right.annotation_scale.get();
            let (aids, backend, cmd_vis, clean_screen) = {
                let ctrl = s_right.controller.borrow();
                (
                    ctrl.aids.clone(),
                    ctrl.render_backend,
                    ctrl.command_line_visible,
                    ctrl.clean_screen,
                )
            };
            let mut row = stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(2.0);

            row = row
                .child(aid_icon_toggle("snap", "SNAP", "Snap Mode (F9)", aids.snap, show_labels, Rc::clone(&s_right), |c| c.aids.snap = !c.aids.snap))
                .child(aid_icon_toggle("grid", "GRID", "Display Grid (F7)", aids.grid, show_labels, Rc::clone(&s_right), |c| c.aids.grid = !c.aids.grid))
                .child(aid_icon_toggle("ortho", "ORTHO", "Ortho Mode (F8)", aids.ortho, show_labels, Rc::clone(&s_right), |c| {
                    c.aids.ortho = !c.aids.ortho;
                    if c.aids.ortho {
                        c.aids.polar = false;
                    }
                }))
                .child(polar_button_with_flyout(aids.polar, aids.polar_angle_deg, show_labels, Rc::clone(&s_right)))
                .child(osnap_button_with_flyout(aids.osnap, show_labels, Rc::clone(&s_right)))
                .child(aid_icon_toggle("tracking", "OTRACK", "Object Snap Tracking (F11)", aids.otrack, show_labels, Rc::clone(&s_right), |c| c.aids.otrack = !c.aids.otrack))
                .child(aid_icon_toggle("dynamic", "DYN", "Dynamic Input (F12)", aids.dynamic_input, show_labels, Rc::clone(&s_right), |c| c.aids.dynamic_input = !c.aids.dynamic_input))
                .child(aid_icon_toggle("selectionCycling", "CYCLE", "Selection Cycling (Shift+Space)", aids.selection_cycling, show_labels, Rc::clone(&s_right), |c| c.aids.selection_cycling = !c.aids.selection_cycling))
                .child(aid_text_toggle("LWT", "Lineweight Display", aids.lineweight_display, Rc::clone(&s_right), |c| c.aids.lineweight_display = !c.aids.lineweight_display))
                .child(aid_text_toggle("GRAPH", "Topology Graph Overlay", aids.graph_overlay, Rc::clone(&s_right), |c| c.aids.graph_overlay = !c.aids.graph_overlay))
                .child(annotation_scale_flyout(anno_scale, Rc::clone(&s_right)))
                .child(aid_icon_toggle("command", "CMD", "Command Line (Ctrl+9)", cmd_vis, false, Rc::clone(&s_right), |c| c.command_line_visible = !c.command_line_visible));

            let s_be = Rc::clone(&s_right);
            let s_clean = Rc::clone(&s_right);
            row = row
                .child(chrome_btn(backend.label(), move || {
                    let mut ctrl = s_be.controller.borrow_mut();
                    ctrl.render_backend = ctrl.render_backend.cycle();
                    drop(ctrl);
                    s_be.refresh();
                }))
                .child(workspace_gear_flyout(Rc::clone(&s_right)))
                .child(lock_ui_button_with_flyout(lock_mask, Rc::clone(&s_right)))
                .child(
                    button()
                        .width(26.0)
                        .height(23.0)
                        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                        .background(Some(if clean_screen {
                            brush_status_on()
                        } else {
                            brush_status_off()
                        }))
                        .border_brush(Some(if clean_screen {
                            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON_BORDER)
                        } else {
                            brush_border_subtle()
                        }))
                        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
                        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
                        .tool_tip_tip(Some(
                            Rc::new("Clean Screen (Ctrl+0)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            s_clean.controller.borrow_mut().toggle_clean_screen();
                            s_clean.sync_dock_layout();
                            s_clean.refresh();
                        })
                        .child(shell_icon(
                            "clean",
                            13.0,
                            if clean_screen {
                                theme::COLOR_TEXT_BRIGHT
                            } else {
                                theme::COLOR_TEXT_MUTED
                            },
                        )),
                )
                .child(status_customize_button(Rc::clone(&s_right)))
                .child(
                    text_block()
                        .text("Local")
                        .font_size(10.0)
                        .foreground(Some(theme::brush_rgb(theme::COLOR_STATUS_LOCAL)))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(4.0, 0.0, 4.0, 0.0)),
                );

            row.into()
        }))
        .into_element()
        .mount();
    status_bar.end_items().add(Some(right_dynamic));

    let zoom_ctrl = RibbonZoomControl::new();
    zoom_ctrl.set_minimum(10.0);
    zoom_ctrl.set_maximum(500.0);
    zoom_ctrl.set_step(15.0);
    zoom_ctrl.set_numeric_value(100.0);
    *state.zoom_control.borrow_mut() = Some(zoom_ctrl.clone());
    let s_zoom = Rc::clone(&state);
    let _ = zoom_ctrl.value_changed(move |_, pct| {
        if s_zoom.zoom_syncing.get() || !pct.is_finite() {
            return;
        }
        if let Ok(mut ctrl) = s_zoom.controller.try_borrow_mut() {
            let target_zoom = (pct / 25.0).clamp(0.05, 500.0);
            ctrl.active_doc_mut().viewport.zoom = target_zoom;
        }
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
        .height(29.0)
        .background(Some(brush_bg_status_bar()))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
        .child(status_bar)
        .into()
}

fn aid_icon_toggle(
    icon_name: &'static str,
    label: &'static str,
    tooltip: &'static str,
    active: bool,
    show_label: bool,
    state: Rc<StudioAppState>,
    toggle: impl Fn(&mut StudioController) + 'static,
) -> Element {
    let icon_color = if active {
        theme::COLOR_TEXT_BRIGHT
    } else {
        theme::COLOR_TEXT_MUTED
    };
    let content: Element = if show_label {
        stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(3.0)
            .vertical_alignment(VerticalAlignment::Center)
            .child(shell_icon(icon_name, 13.0, icon_color))
            .child(
                text_block()
                    .text(label)
                    .font_size(10.0)
                    .foreground(Some(if active {
                        brush_text_bright()
                    } else {
                        brush_text_muted()
                    })),
            )
            .into()
    } else {
        shell_icon(icon_name, 14.0, icon_color)
    };

    button()
        .min_width(if show_label { 46.0 } else { 26.0 })
        .height(23.0)
        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
        .background(Some(if active {
            brush_status_on()
        } else {
            brush_status_off()
        }))
        .border_brush(Some(if active {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON_BORDER)
        } else {
            brush_border()
        }))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| {
            toggle(&mut state.controller.borrow_mut());
            state.refresh();
        })
        .child(content)
        .into()
}

fn aid_text_toggle(
    label: &'static str,
    tooltip: &'static str,
    active: bool,
    state: Rc<StudioAppState>,
    toggle: impl Fn(&mut StudioController) + 'static,
) -> Element {
    button()
        .height(23.0)
        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
        .background(Some(if active {
            brush_status_on()
        } else {
            brush_status_off()
        }))
        .border_brush(Some(if active {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON_BORDER)
        } else {
            brush_border()
        }))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| {
            toggle(&mut state.controller.borrow_mut());
            state.refresh();
        })
        .child(
            text_block()
                .text(label)
                .font_size(9.5)
                .foreground(Some(if active {
                    brush_text_bright()
                } else {
                    brush_text_muted()
                })),
        )
        .into()
}

fn polar_button_with_flyout(
    active: bool,
    cur_angle: f64,
    show_label: bool,
    state: Rc<StudioAppState>,
) -> Element {
    let main_btn = aid_icon_toggle(
        "polar",
        "POLAR",
        "Polar Tracking (F10)",
        active,
        show_label,
        Rc::clone(&state),
        |c| {
            c.aids.polar = !c.aids.polar;
            if c.aids.polar {
                c.aids.ortho = false;
            }
        },
    );

    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for (deg, label) in [
        (5.0, "5°, 10°, 15°, 20°…"),
        (15.0, "15°, 30°, 45°, 60°…"),
        (30.0, "30°, 60°, 90°, 120°…"),
        (45.0, "45°, 90°, 135°, 180°…"),
        (90.0, "90°, 180°, 270°, 360°"),
    ] {
        let mi = MenuItem::new();
        let checked = (cur_angle - deg).abs() < 0.1;
        mi.set_header(Some(Rc::new(format!(
            "{} {label}",
            if checked { "●" } else { "○" }
        ))));
        let s_m = Rc::clone(&state);
        mi.click(move |_, _| {
            let mut c = s_m.controller.borrow_mut();
            c.aids.polar_angle_deg = deg;
            c.aids.polar = true;
            c.aids.ortho = false;
            drop(c);
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }

    let arrow_btn = button()
        .width(14.0)
        .height(23.0)
        .padding(Thickness::new(1.0, 2.0, 1.0, 2.0))
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(0.0, 1.0, 1.0, 0.0))
        .tool_tip_tip(Some(
            Rc::new(format!("Polar Tracking Increment ({cur_angle:.0}°)")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text("▴")
                .font_size(8.5)
                .foreground(Some(brush_text_muted())),
        );

    stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(0.0)
        .child(main_btn)
        .child(arrow_btn)
        .into()
}

fn annotation_scale_flyout(cur_scale: f64, state: Rc<StudioAppState>) -> Element {
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for (label, val) in [
        ("1:1", 1.0),
        ("1:2", 2.0),
        ("1:5", 5.0),
        ("1:10", 10.0),
        ("1:20", 20.0),
        ("1:50", 50.0),
        ("1:100", 100.0),
    ] {
        let mi = MenuItem::new();
        let checked = (cur_scale - val).abs() < 0.01;
        mi.set_header(Some(Rc::new(format!(
            "{} {label}",
            if checked { "●" } else { "○" }
        ))));
        let s_m = Rc::clone(&state);
        mi.click(move |_, _| {
            s_m.annotation_scale.set(val);
            s_m.controller.borrow_mut().set_annotation_scale(val);
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_dlg = MenuItem::new();
    mi_dlg.set_header(Some(Rc::new("Custom Scale Dialog…".to_string())));
    let s_dlg = Rc::clone(&state);
    mi_dlg.click(move |_, _| s_dlg.modal.set(StudioModal::AnnotationScale));
    fly.items().add(Some(Control::boxed(mi_dlg)));

    button()
        .height(23.0)
        .padding(Thickness::new(5.0, 2.0, 5.0, 2.0))
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(
            Rc::new("Annotation Scale of Current View".to_string()) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text(format!("1:{cur_scale:.0} ▴"))
                .font_size(9.5)
                .foreground(Some(brush_text_primary())),
        )
        .into()
}

fn workspace_gear_flyout(state: Rc<StudioAppState>) -> Element {
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);

    for ws_name in [
        "Drafting & Annotation",
        "Analysis & Graph",
        "Review & AI",
    ] {
        let mi = MenuItem::new();
        mi.set_header(Some(Rc::new(format!("Workspace: {ws_name}"))));
        let s_w = Rc::clone(&state);
        mi.click(move |_, _| {
            s_w.controller
                .borrow_mut()
                .apply_workspace_profile(ws_name);
            s_w.sync_dock_layout();
            s_w.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_rst = MenuItem::new();
    mi_rst.set_header(Some(Rc::new("Reset FerroDock Layout".to_string())));
    let s_r = Rc::clone(&state);
    mi_rst.click(move |_, _| s_r.reset_dock_layout());
    fly.items().add(Some(Control::boxed(mi_rst)));

    let mi_set = MenuItem::new();
    mi_set.set_header(Some(Rc::new("Drafting Settings…".to_string())));
    let s_set = Rc::clone(&state);
    mi_set.click(move |_, _| s_set.modal.set(StudioModal::DraftingSettings));
    fly.items().add(Some(Control::boxed(mi_set)));

    let mi_cust = MenuItem::new();
    mi_cust.set_header(Some(Rc::new("Customize Workspaces…".to_string())));
    let s_cust = Rc::clone(&state);
    mi_cust.click(move |_, _| s_cust.modal.set(StudioModal::WorkspaceTransfer));
    fly.items().add(Some(Control::boxed(mi_cust)));

    button()
        .width(26.0)
        .height(23.0)
        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(
            Rc::new("Workspace Switching & Drafting Settings".to_string()) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(shell_icon("settings", 13.0, theme::COLOR_TEXT_PRIMARY))
        .into()
}

fn osnap_button_with_flyout(
    active: bool,
    show_label: bool,
    state: Rc<StudioAppState>,
) -> Element {
    let s_tog = Rc::clone(&state);
    let main_btn = aid_icon_toggle(
        "osnap",
        "OSNAP",
        "Object Snap (F3)",
        active,
        show_label,
        s_tog,
        |c| c.aids.osnap = !c.aids.osnap,
    );

    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    let modes = state.controller.borrow().aids.osnap_modes.clone();
    type OsnapToggleEntry<'a> = (&'a str, bool, fn(&mut StudioController));
    let items: [OsnapToggleEntry<'_>; 9] = [
        ("Endpoint", modes.endpoint, |c| c.aids.osnap_modes.endpoint = !c.aids.osnap_modes.endpoint),
        ("Midpoint", modes.midpoint, |c| c.aids.osnap_modes.midpoint = !c.aids.osnap_modes.midpoint),
        ("Center", modes.center, |c| c.aids.osnap_modes.center = !c.aids.osnap_modes.center),
        ("Quadrant", modes.quadrant, |c| c.aids.osnap_modes.quadrant = !c.aids.osnap_modes.quadrant),
        ("Intersection", modes.intersection, |c| c.aids.osnap_modes.intersection = !c.aids.osnap_modes.intersection),
        ("Perpendicular", modes.perpendicular, |c| c.aids.osnap_modes.perpendicular = !c.aids.osnap_modes.perpendicular),
        ("Nearest", modes.nearest, |c| c.aids.osnap_modes.nearest = !c.aids.osnap_modes.nearest),
        ("Insertion", modes.insertion, |c| c.aids.osnap_modes.insertion = !c.aids.osnap_modes.insertion),
        ("Tangent", modes.tangent, |c| c.aids.osnap_modes.tangent = !c.aids.osnap_modes.tangent),
    ];
    for (name, checked, mutator) in items {
        let mi = MenuItem::new();
        mi.set_header(Some(Rc::new(format!(
            "{} {name}",
            if checked { "☑" } else { "☐" }
        ))));
        let s_m = Rc::clone(&state);
        mi.click(move |_, _| {
            mutator(&mut s_m.controller.borrow_mut());
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }

    let arrow_btn = button()
        .width(14.0)
        .height(23.0)
        .padding(Thickness::new(1.0, 2.0, 1.0, 2.0))
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(0.0, 1.0, 1.0, 0.0))
        .tool_tip_tip(Some(
            Rc::new("Object Snap Modes (9 modes)".to_string()) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text("▴")
                .font_size(8.5)
                .foreground(Some(brush_text_muted())),
        );

    stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(0.0)
        .child(main_btn)
        .child(arrow_btn)
        .into()
}

fn lock_ui_button_with_flyout(mask: u8, state: Rc<StudioAppState>) -> Element {
    let locked = mask != 0;
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for (bit, label) in [
        (1u8, "Lock Docked Toolbars (1)"),
        (2u8, "Lock Docked Palettes (2)"),
        (4u8, "Lock Floating Toolbars (4)"),
        (8u8, "Lock Floating Palettes (8)"),
    ] {
        let mi = MenuItem::new();
        let on = (mask & bit) != 0;
        mi.set_header(Some(Rc::new(format!(
            "{} {label}",
            if on { "☑" } else { "☐" }
        ))));
        let s_b = Rc::clone(&state);
        mi.click(move |_, _| s_b.toggle_lock_bit(bit));
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_all = MenuItem::new();
    mi_all.set_header(Some(Rc::new(if locked {
        "Unlock All (LOCKUI=0)".to_string()
    } else {
        "Lock All (LOCKUI=15)".to_string()
    })));
    let s_all = Rc::clone(&state);
    mi_all.click(move |_, _| {
        let next = if s_all.lock_ui_mask.get_untracked() != 0 {
            0
        } else {
            15
        };
        s_all.apply_lock_ui_mask(next);
    });
    fly.items().add(Some(Control::boxed(mi_all)));

    button()
        .width(26.0)
        .height(23.0)
        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
        .background(Some(if locked {
            brush_lock_on()
        } else {
            brush_status_off()
        }))
        .border_brush(Some(if locked {
            theme::brush_rgb(theme::COLOR_STATUS_LOCK_BORDER)
        } else {
            brush_border_subtle()
        }))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(
            Rc::new(format!("Interface Lock (LOCKUI={mask})")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(shell_icon(
            "lock",
            13.0,
            if locked {
                theme::COLOR_TEXT_BRIGHT
            } else {
                theme::COLOR_TEXT_MUTED
            },
        ))
        .into()
}

fn status_customize_button(state: Rc<StudioAppState>) -> Element {
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);

    let show_coords = state.status_show_coords.get_untracked();
    let mi_c = MenuItem::new();
    mi_c.set_header(Some(Rc::new(format!(
        "{} Coordinates",
        if show_coords { "☑" } else { "☐" }
    ))));
    let s_c = Rc::clone(&state);
    mi_c.click(move |_, _| {
        s_c.status_show_coords.update(|v| *v = !*v);
        s_c.refresh();
    });
    fly.items().add(Some(Control::boxed(mi_c)));

    let show_labels = state.status_show_labels.get_untracked();
    let mi_l = MenuItem::new();
    mi_l.set_header(Some(Rc::new(format!(
        "{} Show Text Labels on Drafting Aids",
        if show_labels { "☑" } else { "☐" }
    ))));
    let s_l = Rc::clone(&state);
    mi_l.click(move |_, _| {
        s_l.status_show_labels.update(|v| *v = !*v);
        s_l.refresh();
    });
    fly.items().add(Some(Control::boxed(mi_l)));

    let mi_mb = MenuItem::new();
    let mb_on = state.controller.borrow().aids.show_menu_bar;
    mi_mb.set_header(Some(Rc::new(format!(
        "{} Classic Menu Bar (MENUBAR)",
        if mb_on { "☑" } else { "☐" }
    ))));
    let s_mb = Rc::clone(&state);
    mi_mb.click(move |_, _| s_mb.execute_command("MENUBAR"));
    fly.items().add(Some(Control::boxed(mi_mb)));

    button()
        .width(24.0)
        .height(23.0)
        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(1.0, 1.0, 1.0, 1.0))
        .tool_tip_tip(Some(
            Rc::new("Customize Status Bar".to_string()) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(shell_icon("menu", 12.0, theme::COLOR_TEXT_MUTED))
        .into()
}
