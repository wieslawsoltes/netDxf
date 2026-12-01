use crate::chrome::chrome_btn;
use crate::state::{
    brush_bg_cmd, brush_bg_cmd_input, brush_bg_layout_bar, brush_bg_status_bar, brush_border,
    brush_border_subtle, brush_lock_on, brush_status_off, brush_status_on, brush_text_accent,
    brush_text_bright, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::input::{InputElement, Key};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{BoxedValue, CornerRadius, Ref, Thickness};
use ferroui_cad_controls::icons::shell_icon;
use ferroui_cad_controls::theme;
use ferroui_controls::{ContextMenu, Control, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use ferroribbon::controls::{RibbonStatusBar, RibbonZoomControl};
use netdxf_shadow_studio_ui::{StudioCommandCatalog, StudioController};
use std::rc::Rc;

/// Extracts clickable CAD `[Opt1/Opt2/...]` keyword options from a command prompt string.
/// Returns `(prefix, Vec<(display_label, dispatch_token)>)` so `Close(C)` displays `"Close(C)"`
/// and dispatches `"C"` (or the base keyword when no parenthesized hotkey is present).
pub(crate) fn parse_prompt_options(prompt: &str) -> (String, Vec<(String, String)>) {
    if let (Some(l), Some(r)) = (prompt.find('['), prompt.rfind(']'))
        && r > l + 1
    {
        let opts: Vec<(String, String)> = prompt[l + 1..r]
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                let dispatch = if let (Some(p0), Some(p1)) = (raw.find('('), raw.rfind(')'))
                    && p1 > p0 + 1
                {
                    raw[p0 + 1..p1].trim().to_string()
                } else {
                    raw.to_string()
                };
                (raw.to_string(), dispatch)
            })
            .collect();
        if !opts.is_empty() {
            let prefix = prompt[..l].trim_end().to_string();
            return (prefix, opts);
        }
    }
    (prompt.to_string(), Vec::new())
}

fn command_expects_space_args(upper: &str) -> bool {
    matches!(
        upper,
        "TEXT"
            | "T"
            | "DT"
            | "DTEXT"
            | "MTEXT"
            | "MT"
            | "SETVAR"
            | "SET"
            | "CAL"
            | "CALC"
            | "OPEN"
            | "SAVE"
            | "SAVEAS"
            | "SAVEBIN"
            | "SAVER12"
            | "EXPORTSVG"
            | "EXPORTPNG"
            | "EXPORTJSON"
            | "EXPORTDWG"
            | "LOADFONT"
            | "SCRIPT"
            | "SCR"
            | "BLOCK"
            | "B"
            | "INSERT"
            | "I"
            | "LAYERSTATE"
            | "LAYOUT"
            | "DEMO"
            | "Z"
            | "ZOOM"
            | "LAYOFF"
            | "LAYFRZ"
            | "LAYLCK"
            | "LAYULK"
            | "FILLET"
            | "F"
            | "CHAMFER"
            | "CHA"
            | "POLYGON"
            | "POL"
            | "OFFSET"
            | "O"
            | "DELAY"
    ) || netdxf_shadow_studio_ui::SysVarRegistry::lookup(upper).is_some()
}

/// Floating CAD autocomplete popup overlaid at the bottom of the viewport above the Command Bar
/// (never clipped by Command Bar height) showing both commands and `[VAR]` system variables.
pub fn build_command_autocomplete_overlay(state: Rc<StudioAppState>) -> Element {
    let s_ac = Rc::clone(&state);
    dynamic(move || -> Element {
        if !s_ac.cmd_line_visible.get() || s_ac.cmd_history_browsing.get() {
            return border().height(0.0).is_hit_test_visible(false).into();
        }
        let q = s_ac.cmd_input.get();
        let trimmed = q.trim();
        if trimmed.is_empty()
            || trimmed.contains(' ')
            || trimmed.contains(',')
            || trimmed.contains('<')
            || trimmed.starts_with('@')
            || trimmed.starts_with('#')
            || trimmed.starts_with('=')
            || trimmed.parse::<f64>().is_ok()
        {
            return border().height(0.0).is_hit_test_visible(false).into();
        }
        let items = StudioCommandCatalog::autocomplete(trimmed, 8);
        if items.is_empty() {
            return border().height(0.0).is_hit_test_visible(false).into();
        }
        let active_idx = s_ac.cmd_ac_index.get() % items.len();
        let mut list = stack_panel()
            .orientation(Orientation::Vertical)
            .spacing(1.0)
            .margin(Thickness::new(6.0, 4.0, 6.0, 4.0));
        for (idx, item) in items.into_iter().enumerate() {
            let is_sel = idx == active_idx;
            let token_run = item.token.clone();
            let badge_color = if item.is_sysvar {
                theme::brush_rgb(0xE8_B8_4B)
            } else {
                brush_text_accent()
            };
            let s_run = Rc::clone(&s_ac);
            list = list.child(
                button()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Left)
                    .padding(Thickness::new(6.0, 2.5, 6.0, 2.5))
                    .background(Some(if is_sel {
                        theme::brush_rgb(theme::COLOR_SELECTED_ROW)
                    } else {
                        theme::brush_rgb(theme::COLOR_POPUP_BG)
                    }))
                    .border_brush(Some(if is_sel {
                        theme::brush_rgb(theme::COLOR_ACCENT)
                    } else {
                        theme::brush_argb(0, 0)
                    }))
                    .border_thickness(Thickness::new(
                        if is_sel { 2.0 } else { 0.0 },
                        0.0,
                        0.0,
                        0.0,
                    ))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .on_click(move |_| {
                        s_run.cmd_input.set(String::new());
                        s_run.cmd_ac_index.set(0);
                        s_run.cmd_ac_navigated.set(false);
                        s_run.cmd_history_browsing.set(false);
                        s_run.execute_command(&token_run);
                    })
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .child(
                                text_block()
                                    .text(item.token)
                                    .width(136.0)
                                    .font_size(10.5)
                                    .foreground(Some(badge_color)),
                            )
                            .child(
                                text_block()
                                    .text(format!("[{}]", item.badge))
                                    .width(74.0)
                                    .font_size(9.5)
                                    .foreground(Some(brush_text_muted())),
                            )
                            .child(
                                text_block()
                                    .text(item.label)
                                    .width(150.0)
                                    .font_size(10.5)
                                    .foreground(Some(brush_text_bright())),
                            )
                            .child(
                                text_block()
                                    .text(item.description)
                                    .font_size(10.0)
                                    .foreground(Some(brush_text_muted())),
                            ),
                    ),
            );
        }
        border()
            .horizontal_alignment(HorizontalAlignment::Left)
            .vertical_alignment(VerticalAlignment::Bottom)
            .margin(Thickness::new(12.0, 0.0, 12.0, 4.0))
            .max_width(680.0)
            .background(Some(theme::brush_rgb(theme::COLOR_POPUP_BG)))
            .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
            .child(list)
            .into()
    })
}

/// Pro CAD Command Line (`#252B33` history + `#313944` input bar, Fluent WinUI 3 radii):
/// - Persistent `TextBox` mounted OUTSIDE `dynamic(...)` so focus is NEVER dropped between commands
/// - Tunnel-routed `Return`, `Space` (CAD confirm), `Escape` (`*Cancel*`), `Up`/`Down`, and `Tab`
/// - Recent Commands flyout (`◷`) before the `›` prompt
/// - Active-command pill with inline `×` Cancel + clickable `[Option(K)]` keyword pills
/// - 100-line scrollable clickable history + right-click context menu
/// - F2 history collapse/expand + Ctrl+F2 Text Window
pub fn build_command_bar(state: Rc<StudioAppState>) -> Element {
    // Persistent command input box mounted once so focus persists across rev updates
    let s_enter = Rc::clone(&state);
    let cmd_box = text_box()
        .text(state.cmd_input.two_way())
        .height(24.0)
        .min_height(0.0)
        .padding(Thickness::new(4.0, 0.0, 4.0, 0.0))
        .vertical_alignment(VerticalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_bg_cmd_input()))
        .foreground(Some(brush_text_bright()))
        .border_thickness(Thickness::uniform(0.0))
        .font_size(12.0)
        .with(move |tb| {
            let s_k = Rc::clone(&s_enter);
            let _ = tb.add_handler_with(
                InputElement::key_down_event(),
                move |_, e| match e.key {
                    Key::Return => {
                        let raw = s_k.cmd_input.get_untracked();
                        let trimmed = raw.trim();
                        let navigated = s_k.cmd_ac_navigated.get_untracked();
                        let ac_idx = s_k.cmd_ac_index.get_untracked();
                        let chosen = if navigated && !trimmed.is_empty() && !trimmed.contains(' ') {
                            let items = StudioCommandCatalog::autocomplete(trimmed, 8);
                            if !items.is_empty() {
                                items[ac_idx % items.len()].token.clone()
                            } else {
                                raw
                            }
                        } else {
                            raw
                        };
                        s_k.cmd_input.set(String::new());
                        s_k.cmd_ac_index.set(0);
                        s_k.cmd_ac_navigated.set(false);
                        s_k.cmd_history_browsing.set(false);
                        s_k.execute_command(&chosen);
                        e.set_handled(true);
                    }
                    Key::Space => {
                        let raw = s_k.cmd_input.get_untracked();
                        let trimmed = raw.trim();
                        // Empty Space = Enter (finish active tool or repeat last command).
                        // Single-token Space confirms unless command expects space-separated arguments.
                        if trimmed.is_empty() {
                            s_k.cmd_input.set(String::new());
                            s_k.cmd_ac_index.set(0);
                            s_k.cmd_ac_navigated.set(false);
                            s_k.execute_command("");
                            e.set_handled(true);
                        } else if !raw.contains(' ') {
                            let upper = trimmed.to_ascii_uppercase();
                            let clean_upper = upper.strip_prefix('\'').unwrap_or(&upper);
                            if !command_expects_space_args(clean_upper) {
                                let navigated = s_k.cmd_ac_navigated.get_untracked();
                                let ac_idx = s_k.cmd_ac_index.get_untracked();
                                let chosen = if navigated {
                                    let items = StudioCommandCatalog::autocomplete(trimmed, 8);
                                    if !items.is_empty() {
                                        items[ac_idx % items.len()].token.clone()
                                    } else {
                                        raw
                                    }
                                } else {
                                    raw
                                };
                                s_k.cmd_input.set(String::new());
                                s_k.cmd_ac_index.set(0);
                                s_k.cmd_ac_navigated.set(false);
                                s_k.cmd_history_browsing.set(false);
                                s_k.execute_command(&chosen);
                                e.set_handled(true);
                            }
                        }
                    }
                    Key::Escape => {
                        s_k.cmd_input.set(String::new());
                        s_k.cmd_ac_index.set(0);
                        s_k.cmd_ac_navigated.set(false);
                        s_k.cmd_history_browsing.set(false);
                        {
                            let mut c = s_k.controller.borrow_mut();
                            c.cancel_tool();
                            c.log_info("*Cancel*");
                        }
                        s_k.refresh();
                        e.set_handled(true);
                    }
                    Key::Up => {
                        let q = s_k.cmd_input.get_untracked();
                        let trimmed = q.trim();
                        let browsing = s_k.cmd_history_browsing.get_untracked();
                        if !trimmed.is_empty() && !browsing && !trimmed.contains(' ') {
                            let items = StudioCommandCatalog::autocomplete(trimmed, 8);
                            if !items.is_empty() {
                                let cur = s_k.cmd_ac_index.get_untracked();
                                let next = if cur == 0 { items.len() - 1 } else { cur - 1 };
                                s_k.cmd_ac_index.set(next);
                                s_k.cmd_ac_navigated.set(true);
                                e.set_handled(true);
                                return;
                            }
                        }
                        let prev = s_k.controller.borrow_mut().recall_command_history(true);
                        if let Some(prev) = prev {
                            s_k.cmd_history_browsing.set(true);
                            s_k.cmd_input.set(prev);
                            s_k.cmd_ac_index.set(0);
                            s_k.cmd_ac_navigated.set(false);
                        }
                        e.set_handled(true);
                    }
                    Key::Down => {
                        let q = s_k.cmd_input.get_untracked();
                        let trimmed = q.trim();
                        let browsing = s_k.cmd_history_browsing.get_untracked();
                        if !trimmed.is_empty() && !browsing && !trimmed.contains(' ') {
                            let items = StudioCommandCatalog::autocomplete(trimmed, 8);
                            if !items.is_empty() {
                                let cur = s_k.cmd_ac_index.get_untracked();
                                let next = (cur + 1) % items.len();
                                s_k.cmd_ac_index.set(next);
                                s_k.cmd_ac_navigated.set(true);
                                e.set_handled(true);
                                return;
                            }
                        }
                        let next = s_k.controller.borrow_mut().recall_command_history(false);
                        if let Some(next) = next {
                            s_k.cmd_history_browsing.set(!next.is_empty());
                            s_k.cmd_input.set(next);
                            s_k.cmd_ac_index.set(0);
                            s_k.cmd_ac_navigated.set(false);
                        }
                        e.set_handled(true);
                    }
                    Key::Tab => {
                        let q = s_k.cmd_input.get_untracked();
                        let items = StudioCommandCatalog::autocomplete(q.trim(), 8);
                        if !items.is_empty() {
                            let idx = s_k.cmd_ac_index.get_untracked() % items.len();
                            s_k.cmd_history_browsing.set(false);
                            s_k.cmd_input.set(items[idx].token.clone());
                            s_k.cmd_ac_index.set(0);
                            s_k.cmd_ac_navigated.set(false);
                            e.set_handled(true);
                        }
                    }
                    _ => {
                        if s_k.cmd_history_browsing.get_untracked() {
                            s_k.cmd_history_browsing.set(false);
                        }
                        if s_k.cmd_ac_navigated.get_untracked() {
                            s_k.cmd_ac_navigated.set(false);
                        }
                    }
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
        let log_lines: Vec<(String, String)> = s_hist
            .controller
            .borrow()
            .command_log
            .iter()
            .rev()
            .take(100)
            .rev()
            .map(|e| (e.kind.clone(), e.text.clone()))
            .collect();

        let ctx = ContextMenu::new();
        {
            let mi_win = MenuItem::new();
            mi_win.set_header(Some(Rc::new("Open Command Text Window (F2)".to_string())));
            let s_w = Rc::clone(&s_hist);
            mi_win.click(move |_, _| s_w.modal.set(StudioModal::CommandTextWindow));
            ctx.items().add(Some(Control::boxed(mi_win)));

            let mi_scr = MenuItem::new();
            mi_scr.set_header(Some(Rc::new("Open History in Script Runner (.scr)…".to_string())));
            let s_sc = Rc::clone(&s_hist);
            mi_scr.click(move |_, _| {
                let hist = s_sc.controller.borrow().command_input_history.clone();
                let scr = netdxf_shadow_studio_ui::export_history_as_script(&hist);
                s_sc.script_text.set(scr);
                s_sc.script_status_summary
                    .set(format!("Loaded {} history line(s) into Script Runner.", hist.len()));
                s_sc.modal.set(StudioModal::ScriptRunner);
            });
            ctx.items().add(Some(Control::boxed(mi_scr)));

            let mi_clr = MenuItem::new();
            mi_clr.set_header(Some(Rc::new("Clear Command History".to_string())));
            let s_c = Rc::clone(&s_hist);
            mi_clr.click(move |_, _| {
                s_c.controller.borrow_mut().command_log.clear();
                s_c.refresh();
            });
            ctx.items().add(Some(Control::boxed(mi_clr)));
        }

        let mut hist_panel = stack_panel()
            .orientation(Orientation::Vertical)
            .spacing(1.0)
            .margin(Thickness::new(10.0, 3.0, 10.0, 3.0));
        for (kind, line) in &log_lines {
            let color = match kind.as_str() {
                "cmd" => theme::brush_rgb(theme::COLOR_CMD_ECHO),
                "error" => theme::brush_rgb(theme::COLOR_CMD_ERR),
                _ if line.starts_with('>') => theme::brush_rgb(theme::COLOR_CMD_ECHO),
                _ if line.contains("Created")
                    || line.contains("created")
                    || line.contains("Saved")
                    || line.contains("Exported")
                    || line.contains("Applied")
                    || line.contains("Moved")
                    || line.contains("Copied")
                    || line.contains("Pasted")
                    || line.contains("Renamed")
                    || line.contains("Matched")
                    || line.contains("finished") =>
                {
                    theme::brush_rgb(theme::COLOR_CMD_OK)
                }
                _ => brush_text_primary(),
            };
            if let Some(cmd_body) = line.strip_prefix("> ") {
                let s_rerun = Rc::clone(&s_hist);
                let cmd_owned = cmd_body.to_string();
                hist_panel = hist_panel.child(
                    button()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Left)
                        .padding(Thickness::new(2.0, 0.5, 2.0, 0.5))
                        .min_height(0.0)
                        .background(Some(theme::brush_argb(0, 0)))
                        .border_thickness(Thickness::uniform(0.0))
                        .tool_tip_tip(Some(
                            Rc::new(format!("Click to recall '{cmd_owned}'")) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            s_rerun.cmd_input.set(cmd_owned.clone());
                            s_rerun.cmd_ac_navigated.set(false);
                        })
                        .child(
                            text_block()
                                .text(line.clone())
                                .font_size(11.0)
                                .foreground(Some(color)),
                        ),
                );
            } else {
                hist_panel = hist_panel.child(
                    text_block()
                        .text(line.clone())
                        .font_size(11.0)
                        .foreground(Some(color)),
                );
            }
        }
        border()
            .with(move |b| {
                b.set_context_menu(Some(ctx.clone()));
            })
            .child(
                scroll_viewer()
                    .min_height(36.0)
                    .max_height(88.0)
                    .child(hist_panel),
            )
            .into()
    });

    // Dynamic prompt text + active command cancel pill + clickable CAD `[Option(K)]` keyword pills
    let s_prompt = Rc::clone(&state);
    let prompt_widget = dynamic(move || -> Element {
        let _ = s_prompt.rev.get();
        let (prompt, active_label) = {
            let c = s_prompt.controller.borrow();
            let lbl = if c.active_tool != netdxf_shadow_studio_ui::ActiveTool::Select {
                Some(c.active_tool.name().to_string())
            } else if let Some(ref sv) = c.pending_sysvar_prompt {
                Some(sv.clone())
            } else if c.pending_tool_option_prompt.is_some() {
                Some("OPTION".to_string())
            } else if c.copy_base_pending {
                Some("COPYBASE".to_string())
            } else if c.paste_clip_pending {
                Some("PASTECLIP".to_string())
            } else {
                None
            };
            (c.command_prompt(), lbl)
        };
        let (prefix, opts) = parse_prompt_options(&prompt);
        let mut row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .vertical_alignment(VerticalAlignment::Center)
            .margin(Thickness::new(0.0, 0.0, 6.0, 0.0));
        if let Some(cmd_lbl) = active_label {
            let s_cancel = Rc::clone(&s_prompt);
            row = row.child(
                button()
                    .height(20.0)
                    .min_height(0.0)
                    .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .background(Some(theme::brush_rgb(theme::COLOR_PRIMARY_BTN)))
                    .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(
                        Rc::new(format!("Cancel {cmd_lbl} (Esc)")) as BoxedValue,
                    ))
                    .on_click(move |_| {
                        s_cancel.cmd_input.set(String::new());
                        s_cancel.cmd_ac_navigated.set(false);
                        {
                            let mut c = s_cancel.controller.borrow_mut();
                            c.cancel_tool();
                            c.log_info("*Cancel*");
                        }
                        s_cancel.refresh();
                    })
                    .child(
                        text_block()
                            .text(format!("× {cmd_lbl}"))
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(brush_text_bright())),
                    ),
            );
        }
        row = row.child(
            text_block()
                .text(format!("{prefix} "))
                .font_size(11.5)
                .foreground(Some(brush_text_accent()))
                .vertical_alignment(VerticalAlignment::Center),
        );
        for (opt_label, opt_cmd) in opts {
            let s_opt = Rc::clone(&s_prompt);
            let tip = format!("Run option: {opt_label} ({opt_cmd})");
            row = row.child(
                button()
                    .height(20.0)
                    .min_height(0.0)
                    .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .vertical_content_alignment(VerticalAlignment::Center)
                    .background(Some(theme::brush_rgb(theme::COLOR_SURFACE_ELEVATED)))
                    .border_brush(Some(theme::brush_rgb(theme::COLOR_ACCENT)))
                    .border_thickness(Thickness::uniform(1.0))
                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                    .tool_tip_tip(Some(Rc::new(tip) as BoxedValue))
                    .on_click(move |_| {
                        s_opt.execute_command(&opt_cmd);
                    })
                    .child(
                        text_block()
                            .text(opt_label)
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(brush_text_bright())),
                    ),
            );
        }
        row.into()
    });

    // Recent Commands flyout button (`◷`)
    let s_recent = Rc::clone(&state);
    let recent_btn = dynamic(move || -> Element {
        let _ = s_recent.rev.get();
        let recents = s_recent.controller.borrow().recent_commands(12);
        let fly = MenuFlyout::new();
        fly.set_placement(PlacementMode::TopEdgeAlignedLeft);
        if recents.is_empty() {
            let mi = MenuItem::new();
            mi.set_header(Some(Rc::new("(No recent commands yet)".to_string())));
            fly.items().add(Some(Control::boxed(mi)));
        } else {
            for cmd in recents {
                let mi = MenuItem::new();
                mi.set_header(Some(Rc::new(cmd.clone())));
                let s_run = Rc::clone(&s_recent);
                let c_run = cmd.clone();
                mi.click(move |_, _| s_run.execute_command(&c_run));
                fly.items().add(Some(Control::boxed(mi)));
            }
        }
        button()
            .width(22.0)
            .height(22.0)
            .min_height(0.0)
            .padding(Thickness::uniform(0.0))
            .vertical_alignment(VerticalAlignment::Center)
            .horizontal_content_alignment(HorizontalAlignment::Center)
            .vertical_content_alignment(VerticalAlignment::Center)
            .classes("cad-icon-btn")
            .tool_tip_tip(Some(Rc::new("Recent Commands".to_string()) as BoxedValue))
            .flyout(Some(fly.upcast()))
            .child(
                text_block()
                    .text("◷")
                    .font_size(11.5)
                    .vertical_alignment(VerticalAlignment::Center)
                    .foreground(Some(brush_text_muted())),
            )
            .into()
    });

    let s_hist_icon = Rc::clone(&state);
    let hist_chevron = dynamic(move || -> Element {
        let open = s_hist_icon.cmd_history_open.get();
        text_block()
            .text(if open { "⌄" } else { "⌃" })
            .font_size(12.0)
            .vertical_alignment(VerticalAlignment::Center)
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
        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
        .child(
            grid()
                .column_definitions("Auto,Auto,Auto,Auto,Auto,*,Auto,Auto")
                .vertical_alignment(VerticalAlignment::Center)
                .child(
                    button()
                        .width(22.0)
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::uniform(0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-icon-btn")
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
                        .min_height(0.0)
                        .padding(Thickness::uniform(0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-icon-btn")
                        .tool_tip_tip(Some(
                            Rc::new("Toggle Command History (F2)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| s_f2_toggle.cmd_history_open.update(|v| *v = !*v))
                        .child(hist_chevron)
                        .grid_column(1),
                )
                .child(
                    border()
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(2)
                        .child(recent_btn),
                )
                .child(
                    text_block()
                        .text("›")
                        .font_size(14.0)
                        .foreground(Some(theme::brush_rgb(theme::COLOR_CMD_PROMPT)))
                        .vertical_alignment(VerticalAlignment::Center)
                        .margin(Thickness::new(4.0, 0.0, 4.0, 0.0))
                        .grid_column(3),
                )
                .child(
                    border()
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(4)
                        .child(prompt_widget),
                )
                .child(cmd_box.grid_column(5))
                .child(
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                        .margin(Thickness::new(4.0, 0.0, 3.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .tool_tip_tip(Some(
                            Rc::new("Open Command History Text Window (Ctrl+F2)".to_string())
                                as BoxedValue,
                        ))
                        .on_click(move |_| s_f2_win.modal.set(StudioModal::CommandTextWindow))
                        .child(
                            text_block()
                                .text("F2")
                                .font_size(10.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_muted())),
                        )
                        .grid_column(6),
                )
                .child(
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(8.0, 0.0, 8.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-accent-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .foreground(Some(brush_text_bright()))
                        .tool_tip_tip(Some(
                            Rc::new("Execute Command (Enter)".to_string()) as BoxedValue,
                        ))
                        .on_click(move |_| {
                            let raw = s_exec.cmd_input.get_untracked();
                            s_exec.cmd_input.set(String::new());
                            s_exec.cmd_ac_index.set(0);
                            s_exec.execute_command(&raw);
                        })
                        .child(
                            text_block()
                                .text("↵")
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .grid_column(7),
                ),
        );

    border()
        .is_visible(state.cmd_line_visible)
        .background(Some(brush_bg_cmd()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .child(
            grid()
                .row_definitions("*,Auto")
                .child(border().grid_row(0).child(history_area))
                .child(input_bar.grid_row(1)),
        )
        .into()
}

/// Shadow Studio Layout Bar (`27px`, `#242A33`, `#384454` active tab with `2px #60CDFF` bottom border),
/// layout list menu, right-click tab ContextMenu (`New Layout` / `Switch to Model` / `Delete Layout`),
/// and `+` New Layout button.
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
                    .unwrap_or_else(|| doc.studio.current_snapshot().entity_ids.len()),
                doc.studio.active_block.clone(),
            )
        };

        let mut row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Stretch);

        // Layout switcher MenuFlyout
        let list_fly = MenuFlyout::new();
        list_fly.set_placement(PlacementMode::TopEdgeAlignedLeft);
        for l_name in &layouts {
            let mi = MenuItem::new();
            let is_cur = l_name.eq_ignore_ascii_case(&active);
            mi.set_header(Some(Rc::new(format!(
                "{} {l_name}",
                if is_cur { "●" } else { "○" }
            ))));
            let s_sw = Rc::clone(&s);
            let target = l_name.clone();
            let bedit_flag = bedit.is_some();
            mi.click(move |_, _| {
                if bedit_flag {
                    s_sw.controller.borrow_mut().toast_message = Some(
                        "Close Block Editor (BSAVE / BCLOSE) before switching layouts.".to_string(),
                    );
                    s_sw.refresh();
                } else {
                    s_sw.controller.borrow_mut().set_active_layout(target.clone());
                    s_sw.refresh();
                }
            });
            list_fly.items().add(Some(Control::boxed(mi)));
        }
        {
            let mi_new = MenuItem::new();
            mi_new.set_header(Some(Rc::new("+ New Paper Layout".to_string())));
            let s_new = Rc::clone(&s);
            mi_new.click(move |_, _| {
                s_new.controller.borrow_mut().create_layout(None);
                s_new.refresh();
            });
            list_fly.items().add(Some(Control::boxed(mi_new)));
        }

        row = row.child(
            button()
                .width(24.0)
                .height(22.0)
                .min_height(0.0)
                .padding(Thickness::uniform(0.0))
                .classes("cad-icon-btn")
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .tool_tip_tip(Some(Rc::new("All Layouts".to_string()) as BoxedValue))
                .flyout(Some(list_fly.upcast()))
                .child(shell_icon("layout", 13.0, theme::COLOR_TEXT_MUTED)),
        );

        for layout_name in layouts {
            let is_active = layout_name.eq_ignore_ascii_case(&active);
            let is_model = layout_name.eq_ignore_ascii_case("Model");
            let s_set = Rc::clone(&s);
            let name_clone = layout_name.clone();
            let bedit_active = bedit.is_some();

            // Native right-click ContextMenu for each layout tab
            let ctx = ContextMenu::new();
            {
                let mi_new = MenuItem::new();
                mi_new.set_header(Some(Rc::new("New Layout".to_string())));
                let s_n = Rc::clone(&s);
                mi_new.click(move |_, _| {
                    s_n.controller.borrow_mut().create_layout(None);
                    s_n.refresh();
                });
                ctx.items().add(Some(Control::boxed(mi_new)));
            }
            if !is_model {
                let mi_ren = MenuItem::new();
                mi_ren.set_header(Some(Rc::new(format!("Rename \"{layout_name}\"…"))));
                let s_rn = Rc::clone(&s);
                let ren_name = layout_name.clone();
                mi_ren.click(move |_, _| {
                    s_rn.rename_layout_target.set(ren_name.clone());
                    s_rn.rename_layout_input.set(ren_name.clone());
                    s_rn.modal.set(StudioModal::RenameLayout);
                });
                ctx.items().add(Some(Control::boxed(mi_ren)));

                let mi_dup = MenuItem::new();
                mi_dup.set_header(Some(Rc::new(format!("Duplicate \"{layout_name}\""))));
                let s_dup = Rc::clone(&s);
                let dup_name = layout_name.clone();
                mi_dup.click(move |_, _| {
                    let copy_name = format!("{dup_name}_Copy");
                    s_dup.controller.borrow_mut().create_layout(Some(&copy_name));
                    s_dup.refresh();
                });
                ctx.items().add(Some(Control::boxed(mi_dup)));

                let mi_m = MenuItem::new();
                mi_m.set_header(Some(Rc::new("Switch to Model".to_string())));
                let s_m = Rc::clone(&s);
                mi_m.click(move |_, _| {
                    s_m.controller
                        .borrow_mut()
                        .set_active_layout("Model".to_string());
                    s_m.refresh();
                });
                ctx.items().add(Some(Control::boxed(mi_m)));

                let mi_del = MenuItem::new();
                mi_del.set_header(Some(Rc::new(format!("Delete \"{layout_name}\""))));
                let s_d = Rc::clone(&s);
                let del_name = layout_name.clone();
                mi_del.click(move |_, _| {
                    s_d.controller.borrow_mut().delete_layout(&del_name);
                    s_d.refresh();
                });
                ctx.items().add(Some(Control::boxed(mi_del)));
            }
            {
                let mi_ps = MenuItem::new();
                mi_ps.set_header(Some(Rc::new("Page Setup Manager…".to_string())));
                let s_ps = Rc::clone(&s);
                mi_ps.click(move |_, _| {
                    s_ps.modal.set(StudioModal::PageSetup);
                });
                ctx.items().add(Some(Control::boxed(mi_ps)));
            }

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
                            .height(25.0)
                            .min_height(0.0)
                            .padding(Thickness::new(10.0, 0.0, 10.0, 0.0))
                            .horizontal_content_alignment(HorizontalAlignment::Center)
                            .vertical_content_alignment(VerticalAlignment::Center)
                            .background(Some(theme::brush_argb(0, 0)))
                            .border_thickness(Thickness::uniform(0.0))
                            .foreground(Some(if is_active {
                                brush_text_bright()
                            } else {
                                brush_text_muted()
                            }))
                            .with(move |b| {
                                b.set_context_menu(Some(ctx.clone()));
                            })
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
                            .child(
                                text_block()
                                    .text(layout_name)
                                    .font_size(11.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                            ),
                    ),
            );
        }

        // `+` New Layout button
        let s_add_l = Rc::clone(&s);
        row = row.child(
            button()
                .width(24.0)
                .height(22.0)
                .min_height(0.0)
                .padding(Thickness::uniform(0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .classes("cad-icon-btn")
                .tool_tip_tip(Some(Rc::new("New Paper Space Layout".to_string()) as BoxedValue))
                .on_click(move |_| {
                    s_add_l.controller.borrow_mut().create_layout(None);
                    s_add_l.refresh();
                })
                .child(
                    text_block()
                        .text("+")
                        .font_size(13.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_muted())),
                ),
        );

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

/// Pro CAD Status Bar (`29px`, `#232932`) built on native FerroRibbon `RibbonStatusBar` +
/// `RibbonZoomControl` with exact SVG drafting icons, clickable Coordinates mode (`Abs`/`Rel`/`Off`),
/// Space switcher flyout, OSNAP 9-mode flyout, POLAR angle flyout, Quick Properties (`QP`),
/// Units format flyout, Annotation Scale flyout, Workspace Switching Gear flyout, LOCKUI 4-bit
/// FerroDock lock flyout, Clean Screen toggle, status customization, and logarithmic two-way zoom.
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
            let mode = s_coord.coords_mode.get();
            let mode_tip = match mode {
                1 => "Coordinates: Relative Polar (click to turn Off)",
                2 => "Coordinates: Off (click for Absolute X,Y,Z)",
                _ => "Coordinates: Absolute X,Y,Z (click for Relative Polar)",
            };
            let s_cyc = Rc::clone(&s_coord);
            button()
                .height(22.0)
                .min_height(0.0)
                .width(198.0)
                .padding(Thickness::new(5.0, 0.0, 5.0, 0.0))
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .vertical_content_alignment(VerticalAlignment::Center)
                .classes("cad-icon-btn")
                .tool_tip_tip(Some(Rc::new(mode_tip.to_string()) as BoxedValue))
                .on_click(move |_| {
                    s_cyc.coords_mode.update(|m| *m = (*m + 1) % 3);
                    s_cyc.update_cursor_hud();
                })
                .child(
                    text_block()
                        .text(text)
                        .font_size(10.5)
                        .foreground(Some(if mode == 2 {
                            brush_text_muted()
                        } else {
                            brush_text_accent()
                        }))
                        .vertical_alignment(VerticalAlignment::Center),
                )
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
            let (rev, active_layout, space, proj, layouts, bedit_active) = {
                let ctrl = s_left.controller.borrow();
                let doc = ctrl.active_doc();
                (
                    doc.studio.current_snapshot().revision,
                    doc.active_layout.clone(),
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

            let space_fly = MenuFlyout::new();
            space_fly.set_placement(PlacementMode::TopEdgeAlignedLeft);
            for l_name in layouts {
                let mi = MenuItem::new();
                let is_cur = l_name.eq_ignore_ascii_case(&active_layout);
                mi.set_header(Some(Rc::new(format!(
                    "{} {l_name}",
                    if is_cur { "●" } else { "○" }
                ))));
                let s_sp = Rc::clone(&s_left);
                let target = l_name.clone();
                mi.click(move |_, _| {
                    if bedit_active {
                        s_sp.controller.borrow_mut().toast_message = Some(
                            "Close Block Editor (BSAVE / BCLOSE) before switching space."
                                .to_string(),
                        );
                        s_sp.refresh();
                    } else {
                        s_sp.controller.borrow_mut().set_active_layout(target.clone());
                        s_sp.refresh();
                    }
                });
                space_fly.items().add(Some(Control::boxed(mi)));
            }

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
                .child(
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-chrome-btn")
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .tool_tip_tip(Some(
                            Rc::new("Switch Model / Paper Space Layout".to_string()) as BoxedValue,
                        ))
                        .flyout(Some(space_fly.upcast()))
                        .child(
                            text_block()
                                .text(format!("{space} ▴"))
                                .font_size(10.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_primary())),
                        ),
                )
                .child(
                    chrome_btn(proj, move || {
                        s_pj.controller.borrow_mut().cycle_viewport_projection();
                        s_pj.refresh();
                    })
                    .height(22.0)
                    .padding(Thickness::new(7.0, 0.0, 7.0, 0.0)),
                )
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
            let qp_on = s_right.quick_props_enabled.get();
            let units_fmt = s_right.units_format.get();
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

            let s_qp = Rc::clone(&s_right);
            row = row
                .child(snap_button_with_flyout(aids.snap, aids.snap_spacing, show_labels, Rc::clone(&s_right)))
                .child(grid_button_with_flyout(aids.grid, aids.grid_spacing, show_labels, Rc::clone(&s_right)))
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
                .child(
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .background(Some(if qp_on {
                            brush_status_on()
                        } else {
                            brush_status_off()
                        }))
                        .border_brush(Some(if qp_on {
                            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON_BORDER)
                        } else {
                            brush_border()
                        }))
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                        .tool_tip_tip(Some(
                            Rc::new("Quick Properties Floating Card (Ctrl+Shift+P)".to_string())
                                as BoxedValue,
                        ))
                        .on_click(move |_| {
                            let next = !s_qp.quick_props_enabled.get_untracked();
                            s_qp.quick_props_enabled.set(next);
                            s_qp.controller.borrow_mut().quick_props_enabled = next;
                            s_qp.refresh();
                        })
                        .child(
                            text_block()
                                .text("QP")
                                .font_size(9.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(if qp_on {
                                    brush_text_bright()
                                } else {
                                    brush_text_muted()
                                })),
                        ),
                )
                .child(aid_text_toggle("LWT", "Lineweight Display", aids.lineweight_display, Rc::clone(&s_right), |c| c.aids.lineweight_display = !c.aids.lineweight_display))
                .child(aid_text_toggle("TPY", "Transparency Display", aids.transparency_display, Rc::clone(&s_right), |c| c.aids.transparency_display = !c.aids.transparency_display))
                .child(aid_text_toggle("GRAPH", "Topology Graph Overlay", aids.graph_overlay, Rc::clone(&s_right), |c| c.aids.graph_overlay = !c.aids.graph_overlay))
                .child(units_flyout(&units_fmt, Rc::clone(&s_right)))
                .child(annotation_scale_flyout(anno_scale, Rc::clone(&s_right)))
                .child(aid_icon_toggle("command", "CMD", "Command Line (Ctrl+9)", cmd_vis, false, Rc::clone(&s_right), |c| c.command_line_visible = !c.command_line_visible));

            let s_be = Rc::clone(&s_right);
            let s_clean = Rc::clone(&s_right);
            row = row
                .child(
                    chrome_btn(backend.label(), move || {
                        let mut ctrl = s_be.controller.borrow_mut();
                        ctrl.render_backend = ctrl.render_backend.cycle();
                        drop(ctrl);
                        s_be.refresh();
                    })
                    .height(22.0)
                    .padding(Thickness::new(7.0, 0.0, 7.0, 0.0)),
                )
                .child(workspace_gear_flyout(Rc::clone(&s_right)))
                .child(lock_ui_button_with_flyout(lock_mask, Rc::clone(&s_right)))
                .child(
                    button()
                        .width(25.0)
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::uniform(0.0))
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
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
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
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
                .child({
                    let (host_connected, host_status) = {
                        let c = s_right.controller.borrow();
                        (c.external_agent.is_some(), c.external_agent_status.clone())
                    };
                    let s_host = Rc::clone(&s_right);
                    button()
                        .height(22.0)
                        .min_height(0.0)
                        .padding(Thickness::new(5.0, 0.0, 5.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center)
                        .classes("cad-icon-btn")
                        .tool_tip_tip(Some(Rc::new(format!("MCP Runtime: {host_status}")) as BoxedValue))
                        .on_click(move |_| {
                            s_host.agent_dock_open.set(true);
                            s_host.controller.borrow_mut().active_agent_subtab = "host".to_string();
                            s_host.sync_dock_layout();
                            s_host.refresh();
                        })
                        .child(
                            text_block()
                                .text(if host_connected { "● Host" } else { "Local" })
                                .font_size(10.0)
                                .foreground(Some(if host_connected {
                                    theme::brush_rgb(theme::COLOR_ACCENT)
                                } else {
                                    theme::brush_rgb(theme::COLOR_STATUS_LOCAL)
                                }))
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                });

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
            // Inverse of `pct = 100.0 * zoom.powf(0.45)` in `StudioAppState::sync_zoom_control`
            let target_zoom = (pct / 100.0).max(0.01).powf(1.0 / 0.45).clamp(0.05, 500.0);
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
        .min_width(if show_label { 46.0 } else { 25.0 })
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::new(if show_label { 5.0 } else { 0.0 }, 0.0, if show_label { 5.0 } else { 0.0 }, 0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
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
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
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
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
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
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| {
            toggle(&mut state.controller.borrow_mut());
            state.refresh();
        })
        .child(
            text_block()
                .text(label)
                .font_size(9.5)
                .vertical_alignment(VerticalAlignment::Center)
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
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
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
                .vertical_alignment(VerticalAlignment::Center)
                .foreground(Some(brush_text_muted())),
        );

    stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(0.0)
        .child(main_btn)
        .child(arrow_btn)
        .into()
}

fn units_flyout(cur_units: &str, state: Rc<StudioAppState>) -> Element {
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for fmt in ["Decimal", "Architectural", "Fractional"] {
        let mi = MenuItem::new();
        let checked = cur_units.eq_ignore_ascii_case(fmt);
        mi.set_header(Some(Rc::new(format!(
            "{} {fmt}",
            if checked { "●" } else { "○" }
        ))));
        let s_u = Rc::clone(&state);
        mi.click(move |_, _| {
            s_u.units_format.set(fmt.to_string());
            s_u.update_cursor_hud();
            s_u.controller
                .borrow_mut()
                .log_info(format!("Drawing display units set to {fmt}."));
            s_u.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_units_dlg = MenuItem::new();
    mi_units_dlg.set_header(Some(Rc::new("Drawing Units Settings… (UNITS)".to_string())));
    let s_ud = Rc::clone(&state);
    mi_units_dlg.click(move |_, _| s_ud.modal.set(StudioModal::DrawingUnits));
    fly.items().add(Some(Control::boxed(mi_units_dlg)));
    let short = match cur_units {
        "Architectural" => "ARCH",
        "Fractional" => "FRAC",
        _ => "DEC",
    };
    button()
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .tool_tip_tip(Some(
            Rc::new(format!("Drawing Units ({cur_units})")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text(format!("{short} ▴"))
                .font_size(9.5)
                .vertical_alignment(VerticalAlignment::Center)
                .foreground(Some(brush_text_primary())),
        )
        .into()
}

fn snap_button_with_flyout(
    active: bool,
    cur_spacing: f64,
    show_label: bool,
    state: Rc<StudioAppState>,
) -> Element {
    let main_btn = aid_icon_toggle(
        "snap",
        "SNAP",
        "Snap Mode (F9)",
        active,
        show_label,
        Rc::clone(&state),
        |c| c.aids.snap = !c.aids.snap,
    );
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for step in [0.5_f64, 1.0, 2.5, 5.0, 10.0, 25.0] {
        let mi = MenuItem::new();
        let checked = (cur_spacing - step).abs() < 0.01;
        mi.set_header(Some(Rc::new(format!(
            "{} Snap Spacing: {step}",
            if checked { "●" } else { "○" }
        ))));
        let s_m = Rc::clone(&state);
        mi.click(move |_, _| {
            let mut c = s_m.controller.borrow_mut();
            c.aids.snap_spacing = step;
            c.aids.snap = true;
            drop(c);
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_ds = MenuItem::new();
    mi_ds.set_header(Some(Rc::new("Snap Settings… (DSETTINGS)".to_string())));
    let s_ds = Rc::clone(&state);
    mi_ds.click(move |_, _| s_ds.modal.set(StudioModal::DraftingSettings));
    fly.items().add(Some(Control::boxed(mi_ds)));

    let arrow_btn = button()
        .width(14.0)
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(0.0, 1.0, 1.0, 0.0))
        .tool_tip_tip(Some(
            Rc::new(format!("Snap Spacing ({cur_spacing:.2})")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text("▴")
                .font_size(8.5)
                .vertical_alignment(VerticalAlignment::Center)
                .foreground(Some(brush_text_muted())),
        );
    stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(0.0)
        .child(main_btn)
        .child(arrow_btn)
        .into()
}

fn grid_button_with_flyout(
    active: bool,
    cur_spacing: f64,
    show_label: bool,
    state: Rc<StudioAppState>,
) -> Element {
    let main_btn = aid_icon_toggle(
        "grid",
        "GRID",
        "Display Grid (F7)",
        active,
        show_label,
        Rc::clone(&state),
        |c| c.aids.grid = !c.aids.grid,
    );
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);
    for step in [1.0_f64, 5.0, 10.0, 25.0, 50.0, 100.0] {
        let mi = MenuItem::new();
        let checked = (cur_spacing - step).abs() < 0.01;
        mi.set_header(Some(Rc::new(format!(
            "{} Grid Spacing: {step}",
            if checked { "●" } else { "○" }
        ))));
        let s_m = Rc::clone(&state);
        mi.click(move |_, _| {
            let mut c = s_m.controller.borrow_mut();
            c.aids.grid_spacing = step;
            c.aids.grid = true;
            drop(c);
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_ds = MenuItem::new();
    mi_ds.set_header(Some(Rc::new("Grid Settings… (DSETTINGS)".to_string())));
    let s_ds = Rc::clone(&state);
    mi_ds.click(move |_, _| s_ds.modal.set(StudioModal::DraftingSettings));
    fly.items().add(Some(Control::boxed(mi_ds)));

    let arrow_btn = button()
        .width(14.0)
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(0.0, 1.0, 1.0, 0.0))
        .tool_tip_tip(Some(
            Rc::new(format!("Grid Spacing ({cur_spacing:.1})")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text("▴")
                .font_size(8.5)
                .vertical_alignment(VerticalAlignment::Center)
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
        ("4:1", 0.25),
        ("2:1", 0.5),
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
            {
                let mut c = s_m.controller.borrow_mut();
                c.annotation_scale = val;
                c.set_annotation_scale(val);
            }
            s_m.refresh();
        });
        fly.items().add(Some(Control::boxed(mi)));
    }
    let mi_dlg = MenuItem::new();
    mi_dlg.set_header(Some(Rc::new("Custom Scale Dialog…".to_string())));
    let s_dlg = Rc::clone(&state);
    mi_dlg.click(move |_, _| s_dlg.modal.set(StudioModal::AnnotationScale));
    fly.items().add(Some(Control::boxed(mi_dlg)));

    let scale_label = netdxf_shadow_studio_ui::format_anno_scale(cur_scale);
    button()
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .tool_tip_tip(Some(
            Rc::new(format!("Annotation Scale ({scale_label})")) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(
            text_block()
                .text(format!("{scale_label} ▴"))
                .font_size(9.5)
                .vertical_alignment(VerticalAlignment::Center)
                .foreground(Some(brush_text_primary())),
        )
        .into()
}

fn workspace_gear_flyout(state: Rc<StudioAppState>) -> Element {
    let fly = MenuFlyout::new();
    fly.set_placement(PlacementMode::Top);

    let (active_ws, all_ws): (String, Vec<String>) = {
        let ctrl = state.controller.borrow();
        (
            ctrl.active_workspace_name.clone(),
            ctrl.workspace_profiles.iter().map(|p| p.name.clone()).collect(),
        )
    };
    for ws_name in all_ws {
        let mi = MenuItem::new();
        let is_cur = active_ws.eq_ignore_ascii_case(&ws_name);
        mi.set_header(Some(Rc::new(format!(
            "{} {ws_name}",
            if is_cur { "●" } else { "○" }
        ))));
        let s_w = Rc::clone(&state);
        let ws_target = ws_name.clone();
        mi.click(move |_, _| {
            s_w.controller
                .borrow_mut()
                .apply_workspace_profile(&ws_target);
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
        .width(25.0)
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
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
    let mi_all = MenuItem::new();
    mi_all.set_header(Some(Rc::new("Select All OSNAP Modes".to_string())));
    let s_all = Rc::clone(&state);
    mi_all.click(move |_, _| {
        let mut c = s_all.controller.borrow_mut();
        c.aids.osnap = true;
        c.aids.osnap_modes.endpoint = true;
        c.aids.osnap_modes.midpoint = true;
        c.aids.osnap_modes.center = true;
        c.aids.osnap_modes.quadrant = true;
        c.aids.osnap_modes.intersection = true;
        c.aids.osnap_modes.perpendicular = true;
        c.aids.osnap_modes.nearest = true;
        c.aids.osnap_modes.insertion = true;
        c.aids.osnap_modes.tangent = true;
        drop(c);
        s_all.refresh();
    });
    fly.items().add(Some(Control::boxed(mi_all)));

    let mi_clr = MenuItem::new();
    mi_clr.set_header(Some(Rc::new("Clear All OSNAP Modes".to_string())));
    let s_clr = Rc::clone(&state);
    mi_clr.click(move |_, _| {
        let mut c = s_clr.controller.borrow_mut();
        c.aids.osnap_modes.endpoint = false;
        c.aids.osnap_modes.midpoint = false;
        c.aids.osnap_modes.center = false;
        c.aids.osnap_modes.quadrant = false;
        c.aids.osnap_modes.intersection = false;
        c.aids.osnap_modes.perpendicular = false;
        c.aids.osnap_modes.nearest = false;
        c.aids.osnap_modes.insertion = false;
        c.aids.osnap_modes.tangent = false;
        drop(c);
        s_clr.refresh();
    });
    fly.items().add(Some(Control::boxed(mi_clr)));

    let mi_ds = MenuItem::new();
    mi_ds.set_header(Some(Rc::new("Object Snap Settings… (DSETTINGS)".to_string())));
    let s_ds = Rc::clone(&state);
    mi_ds.click(move |_, _| s_ds.modal.set(StudioModal::DraftingSettings));
    fly.items().add(Some(Control::boxed(mi_ds)));

    let arrow_btn = button()
        .width(14.0)
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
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
                .vertical_alignment(VerticalAlignment::Center)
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
        .width(25.0)
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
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
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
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
        .height(22.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(brush_status_off()))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
        .tool_tip_tip(Some(
            Rc::new("Customize Status Bar".to_string()) as BoxedValue,
        ))
        .flyout(Some(fly.upcast()))
        .child(shell_icon("menu", 12.0, theme::COLOR_TEXT_MUTED))
        .into()
}
