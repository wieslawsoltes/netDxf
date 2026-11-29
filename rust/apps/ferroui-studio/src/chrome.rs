use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_ribbon, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{ActiveTool, PaletteId, RibbonDisplayMode, RibbonTab};
use std::rc::Rc;

/// Builds the top Title Bar (File menu, Quick Access, Workspace Switcher, Title, Ctrl+K Search, LOCAL CAD badge, Help).
pub fn build_title_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_chrome()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (doc_title, ws_name, active_tool_name, dirty) = {
                let ctrl = s_dyn.controller.borrow();
                let doc = ctrl.active_doc();
                (
                    doc.title.clone(),
                    ctrl.active_workspace_name.clone(),
                    ctrl.active_tool.name().to_string(),
                    doc.dirty,
                )
            };

            let s_file = Rc::clone(&s_dyn);
            let s_new = Rc::clone(&s_dyn);
            let s_open = Rc::clone(&s_dyn);
            let s_save = Rc::clone(&s_dyn);
            let s_undo = Rc::clone(&s_dyn);
            let s_redo = Rc::clone(&s_dyn);
            let s_fit = Rc::clone(&s_dyn);
            let s_ws = Rc::clone(&s_dyn);
            let s_search = Rc::clone(&s_dyn);
            let s_help = Rc::clone(&s_dyn);

            let title_text = if dirty {
                format!("{doc_title}* — netDxf Shadow Studio [{active_tool_name}]")
            } else {
                format!("{doc_title} — netDxf Shadow Studio [{active_tool_name}]")
            };

            grid()
                .column_definitions("Auto,*,Auto")
                .child(
                    stack_panel()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .vertical_alignment(VerticalAlignment::Center)
                        .spacing(4.0)
                        .child(
                            button()
                                .name("FileMenu")
                                .background(Some(brush_accent()))
                                .foreground(Some(brush_text_primary()))
                                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                                .on_click(move |_| s_file.modal.set(StudioModal::FileMenu))
                                .child(text_block().text("S ▾").font_size(12.0)),
                        )
                        .child(chrome_btn("New", move || {
                            s_new.controller.borrow_mut().new_blank_document();
                            s_new.refresh();
                        }))
                        .child(chrome_btn("Open", move || {
                            s_open.modal.set(StudioModal::OpenFile);
                        }))
                        .child(chrome_btn("Save", move || {
                            s_save.modal.set(StudioModal::SaveFile);
                        }))
                        .child(chrome_btn("Undo", move || {
                            s_undo.controller.borrow_mut().undo();
                            s_undo.refresh();
                        }))
                        .child(chrome_btn("Redo", move || {
                            s_redo.controller.borrow_mut().redo();
                            s_redo.refresh();
                        }))
                        .child(chrome_btn("Fit", move || {
                            s_fit.controller.borrow_mut().zoom_extents();
                            s_fit.refresh();
                        }))
                        .child(chrome_btn(&format!("WS: {ws_name} ▾"), move || {
                            let next = {
                                let ctrl = s_ws.controller.borrow();
                                let idx = ctrl
                                    .workspace_profiles
                                    .iter()
                                    .position(|p| p.name == ctrl.active_workspace_name)
                                    .unwrap_or(0);
                                let next_idx = (idx + 1) % ctrl.workspace_profiles.len().max(1);
                                ctrl.workspace_profiles[next_idx].name.clone()
                            };
                            s_ws.controller.borrow_mut().apply_workspace_profile(&next);
                            s_ws.refresh();
                        })),
                )
                .child(
                    text_block()
                        .grid_column(1)
                        .text(title_text)
                        .font_size(12.0)
                        .foreground(Some(brush_text_primary()))
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .child(
                    stack_panel()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .vertical_alignment(VerticalAlignment::Center)
                        .spacing(6.0)
                        .child(chrome_btn("Search commands (Ctrl+K)", move || {
                            s_search.modal.set(StudioModal::CommandSearch);
                        }))
                        .child(
                            border()
                                .background(Some(brush_bg_card()))
                                .border_brush(Some(brush_accent()))
                                .border_thickness(Thickness::uniform(1.0))
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .child(
                                    text_block()
                                        .text("LOCAL CAD")
                                        .font_size(10.0)
                                        .foreground(Some(brush_text_accent())),
                                ),
                        )
                        .child(chrome_btn("?", move || {
                            s_help.modal.set(StudioModal::Help);
                        })),
                )
                .into()
        }))
        .into()
}

/// Builds the 8-tab Collapsible Ribbon Bar + contextual tool groups.
pub fn build_ribbon(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        let (active_tab, mode, active_tool) = {
            let ctrl = s_dyn.controller.borrow();
            (ctrl.ribbon_tab, ctrl.ribbon_mode, ctrl.active_tool)
        };
        if mode == RibbonDisplayMode::Hidden {
            return stack_panel().into();
        }

        let mut tab_row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(2.0);
        for tab in RibbonTab::ALL {
            let s_t = Rc::clone(&s_dyn);
            let is_active = tab == active_tab;
            let btn = button()
                .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                .background(Some(if is_active {
                    brush_bg_ribbon()
                } else {
                    brush_bg_chrome()
                }))
                .foreground(Some(if is_active {
                    brush_text_accent()
                } else {
                    brush_text_muted()
                }))
                .on_click(move |_| {
                    let mut ctrl = s_t.controller.borrow_mut();
                    ctrl.ribbon_tab = tab;
                    if ctrl.ribbon_mode == RibbonDisplayMode::TabsOnly {
                        ctrl.ribbon_mode = RibbonDisplayMode::Full;
                    }
                    drop(ctrl);
                    s_t.refresh();
                })
                .child(text_block().text(tab.label()).font_size(12.0));
            tab_row = tab_row.child(btn);
        }

        let s_cyc = Rc::clone(&s_dyn);
        let tab_bar = border()
            .background(Some(brush_bg_chrome()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(6.0, 0.0, 6.0, 0.0))
            .child(
                grid()
                    .column_definitions("*,Auto")
                    .child(tab_row.grid_column(0))
                    .child(
                        chrome_btn("⌃ Ribbon", move || {
                            let mut ctrl = s_cyc.controller.borrow_mut();
                            ctrl.ribbon_mode = ctrl.ribbon_mode.cycle();
                            drop(ctrl);
                            s_cyc.refresh();
                        })
                        .grid_column(1),
                    ),
            );

        let mut outer = stack_panel().child(tab_bar);
        if mode != RibbonDisplayMode::TabsOnly {
            let content = build_ribbon_tab_panel(Rc::clone(&s_dyn), active_tab, active_tool);
            outer = outer.child(
                border()
                    .background(Some(brush_bg_ribbon()))
                    .border_brush(Some(brush_border()))
                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .padding(Thickness::new(8.0, 5.0, 8.0, 5.0))
                    .child(content),
            );
        }
        outer.into()
    })
}

fn build_ribbon_tab_panel(
    state: Rc<StudioAppState>,
    tab: RibbonTab,
    active_tool: ActiveTool,
) -> Element {
    let mut strip = stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(10.0);

    match tab {
        RibbonTab::Home => {
            strip = strip
                .child(ribbon_group("Draw", vec![
                    tool_btn(Rc::clone(&state), "Select", ActiveTool::Select, active_tool),
                    tool_btn(Rc::clone(&state), "Line", ActiveTool::Line, active_tool),
                    tool_btn(Rc::clone(&state), "Polyline", ActiveTool::Polyline, active_tool),
                    tool_btn(Rc::clone(&state), "Rect", ActiveTool::Rectangle, active_tool),
                    tool_btn(Rc::clone(&state), "Circle", ActiveTool::Circle, active_tool),
                    tool_btn(Rc::clone(&state), "Arc", ActiveTool::Arc, active_tool),
                    tool_btn(Rc::clone(&state), "Ellipse", ActiveTool::Ellipse, active_tool),
                    tool_btn(Rc::clone(&state), "Hatch", ActiveTool::Hatch, active_tool),
                ]))
                .child(ribbon_group("Modify", vec![
                    tool_btn(Rc::clone(&state), "Move", ActiveTool::Move, active_tool),
                    tool_btn(Rc::clone(&state), "Copy", ActiveTool::Copy, active_tool),
                    tool_btn(Rc::clone(&state), "Rotate", ActiveTool::Rotate, active_tool),
                    tool_btn(Rc::clone(&state), "Scale", ActiveTool::Scale, active_tool),
                    tool_btn(Rc::clone(&state), "Mirror", ActiveTool::Mirror, active_tool),
                    tool_btn(Rc::clone(&state), "Offset", ActiveTool::Offset, active_tool),
                    cmd_btn(Rc::clone(&state), "Erase", "ERASE"),
                ]))
                .child(ribbon_group("Annotate", vec![
                    tool_btn(Rc::clone(&state), "Text", ActiveTool::Text, active_tool),
                    tool_btn(Rc::clone(&state), "MText", ActiveTool::MText, active_tool),
                    tool_btn(Rc::clone(&state), "DimLin", ActiveTool::DimLinear, active_tool),
                    tool_btn(Rc::clone(&state), "DimRad", ActiveTool::DimRadial, active_tool),
                ]))
                .child(ribbon_group("Layers & Block", vec![
                    palette_btn(Rc::clone(&state), "Layers", PaletteId::Layers),
                    cmd_btn(Rc::clone(&state), "Isolate", "LAYISO"),
                    cmd_btn(Rc::clone(&state), "Unisolate", "LAYUNISO"),
                    palette_btn(Rc::clone(&state), "Blocks", PaletteId::Blocks),
                    palette_btn(Rc::clone(&state), "Properties", PaletteId::Properties),
                ]));
        }
        RibbonTab::Insert => {
            strip = strip
                .child(ribbon_group("Blocks", vec![
                    tool_btn(Rc::clone(&state), "Insert Block", ActiveTool::InsertBlock, active_tool),
                    cmd_btn(Rc::clone(&state), "Create Block", "BLOCK"),
                    cmd_btn(Rc::clone(&state), "Block Editor", "BEDIT"),
                    cmd_btn(Rc::clone(&state), "Save Block", "BSAVE"),
                    cmd_btn(Rc::clone(&state), "Close Editor", "BCLOSE"),
                ]))
                .child(ribbon_group("Attributes", vec![
                    cmd_btn(Rc::clone(&state), "Sync Attributes", "ATTSYNC"),
                    palette_btn(Rc::clone(&state), "Block Library", PaletteId::Blocks),
                ]))
                .child(ribbon_group("Symbols & Samples", vec![
                    palette_btn(Rc::clone(&state), "Symbol Catalog", PaletteId::Symbols),
                    {
                        let s = Rc::clone(&state);
                        chrome_btn("Samples...", move || s.modal.set(StudioModal::SamplePicker))
                            .into()
                    },
                ]));
        }
        RibbonTab::Annotate => {
            strip = strip
                .child(ribbon_group("Text", vec![
                    tool_btn(Rc::clone(&state), "Single Text", ActiveTool::Text, active_tool),
                    tool_btn(Rc::clone(&state), "Multiline Text", ActiveTool::MText, active_tool),
                ]))
                .child(ribbon_group("Dimensions", vec![
                    tool_btn(Rc::clone(&state), "Linear", ActiveTool::DimLinear, active_tool),
                    tool_btn(Rc::clone(&state), "Aligned", ActiveTool::DimAligned, active_tool),
                    tool_btn(Rc::clone(&state), "Radius", ActiveTool::DimRadial, active_tool),
                    tool_btn(Rc::clone(&state), "Diameter", ActiveTool::DimDiametric, active_tool),
                ]))
                .child(ribbon_group("Measure", vec![
                    tool_btn(Rc::clone(&state), "Distance", ActiveTool::MeasureDistance, active_tool),
                    tool_btn(Rc::clone(&state), "Area", ActiveTool::MeasureArea, active_tool),
                ]));
        }
        RibbonTab::View => {
            strip = strip
                .child(ribbon_group("Navigate", vec![
                    tool_btn(Rc::clone(&state), "Pan", ActiveTool::Pan, active_tool),
                    cmd_btn(Rc::clone(&state), "Zoom Extents", "ZOOMEXTENTS"),
                    tool_btn(Rc::clone(&state), "Zoom Window", ActiveTool::ZoomWindow, active_tool),
                    cmd_btn(Rc::clone(&state), "Zoom In", "ZOOMIN"),
                    cmd_btn(Rc::clone(&state), "Zoom Out", "ZOOMOUT"),
                    cmd_btn(Rc::clone(&state), "Regen", "REGEN"),
                ]))
                .child(ribbon_group("Interface", vec![
                    cmd_btn(Rc::clone(&state), "Palettes", "PALETTES"),
                    cmd_btn(Rc::clone(&state), "Dock L/R", "DOCK"),
                    cmd_btn(Rc::clone(&state), "Clean Screen", "CLEANSCREEN"),
                    cmd_btn(Rc::clone(&state), "Cmd Line", "COMMANDLINE"),
                    cmd_btn(Rc::clone(&state), "Reset UI", "RESETUI"),
                ]));
        }
        RibbonTab::Manage => {
            strip = strip
                .child(ribbon_group("Layers & States", vec![
                    palette_btn(Rc::clone(&state), "Layer Manager", PaletteId::Layers),
                    cmd_btn(Rc::clone(&state), "Save State", "LAYERSTATE"),
                    cmd_btn(Rc::clone(&state), "Purge Unused", "PURGE"),
                ]))
                .child(ribbon_group("Snapshots & Exchange", vec![
                    palette_btn(Rc::clone(&state), "Workspaces", PaletteId::Workspaces),
                    {
                        let s = Rc::clone(&state);
                        chrome_btn("Drafting Settings", move || {
                            s.modal.set(StudioModal::DraftingSettings);
                        })
                        .into()
                    },
                    {
                        let s = Rc::clone(&state);
                        chrome_btn("Export DXF/SVG", move || {
                            s.modal.set(StudioModal::SaveFile);
                        })
                        .into()
                    },
                ]));
        }
        RibbonTab::Analyze => {
            strip = strip
                .child(ribbon_group("Health & Audit", vec![
                    cmd_btn(Rc::clone(&state), "Run Audit", "AUDIT"),
                    palette_btn(Rc::clone(&state), "Health Panel", PaletteId::Health),
                    palette_btn(Rc::clone(&state), "Object Explorer", PaletteId::Explorer),
                ]))
                .child(ribbon_group("Topology & References", vec![
                    palette_btn(Rc::clone(&state), "Graph Panel", PaletteId::Graph),
                    cmd_btn(Rc::clone(&state), "Toggle Overlay", "GRAPHOVERLAY"),
                    tool_btn(Rc::clone(&state), "Distance", ActiveTool::MeasureDistance, active_tool),
                    tool_btn(Rc::clone(&state), "Area", ActiveTool::MeasureArea, active_tool),
                ]));
        }
        RibbonTab::Modules => {
            strip = strip
                .child(ribbon_group("Discipline Modules", vec![
                    palette_btn(Rc::clone(&state), "Modules Panel", PaletteId::Modules),
                    palette_btn(Rc::clone(&state), "Symbol Library", PaletteId::Symbols),
                ]))
                .child(ribbon_group("Quick Samples", vec![
                    sample_btn(Rc::clone(&state), "P&ID Sample", "pid"),
                    sample_btn(Rc::clone(&state), "Electrical Sample", "electrical"),
                    sample_btn(Rc::clone(&state), "Piping Sample", "piping"),
                ]));
        }
        RibbonTab::Agents => {
            strip = strip.child(ribbon_group("Shadow AI & MCP", vec![
                palette_btn(Rc::clone(&state), "Agent Studio", PaletteId::Agents),
                {
                    let s = Rc::clone(&state);
                    chrome_btn("Audit via Agent", move || {
                        let mut ctrl = s.controller.borrow_mut();
                        ctrl.open_palette(PaletteId::Agents);
                        ctrl.send_agent_prompt("Audit drawing layers, blocks, stats, and orphans");
                        drop(ctrl);
                        s.refresh();
                    })
                    .into()
                },
                {
                    let s = Rc::clone(&state);
                    chrome_btn("Run MCP Stats", move || {
                        let mut ctrl = s.controller.borrow_mut();
                        ctrl.open_palette(PaletteId::Agents);
                        let _ = ctrl.run_mcp_tool("shadow.drawing.stats", "{}");
                        drop(ctrl);
                        s.refresh();
                    })
                    .into()
                },
            ]));
        }
    }

    strip.into()
}

/// Builds the Multi-Document Tab Bar (`+` New, open drawing tabs, Samples, Palettes, Clean Screen).
pub fn build_document_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_chrome()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (tabs, active_idx, palette_open, clean_screen) = {
                let ctrl = s_dyn.controller.borrow();
                let list: Vec<(usize, String, bool)> = ctrl
                    .documents
                    .iter()
                    .enumerate()
                    .map(|(i, d)| (i, d.title.clone(), d.dirty))
                    .collect();
                (list, ctrl.active_doc_index, ctrl.palette_open, ctrl.clean_screen)
            };

            let mut left = stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0);
            for (idx, title, dirty) in tabs {
                let is_active = idx == active_idx;
                let s_sel = Rc::clone(&s_dyn);
                let s_close = Rc::clone(&s_dyn);
                let label = if dirty { format!("{title}*") } else { title };
                let tab_chip = stack_panel()
                    .orientation(Orientation::Horizontal)
                    .spacing(2.0)
                    .child(
                        button()
                            .padding(Thickness::new(8.0, 2.0, 6.0, 2.0))
                            .background(Some(if is_active {
                                brush_accent()
                            } else {
                                brush_bg_card()
                            }))
                            .foreground(Some(brush_text_primary()))
                            .on_click(move |_| {
                                s_sel.controller.borrow_mut().switch_document(idx);
                                s_sel.refresh();
                            })
                            .child(text_block().text(label).font_size(11.0)),
                    )
                    .child(
                        button()
                            .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                            .background(Some(brush_bg_card()))
                            .foreground(Some(brush_text_muted()))
                            .on_click(move |_| {
                                s_close.controller.borrow_mut().close_document(idx);
                                s_close.refresh();
                            })
                            .child(text_block().text("×").font_size(11.0)),
                    );
                left = left.child(tab_chip);
            }

            let s_new = Rc::clone(&s_dyn);
            left = left.child(chrome_btn("+", move || {
                s_new.controller.borrow_mut().new_blank_document();
                s_new.refresh();
            }));

            let s_samples = Rc::clone(&s_dyn);
            let s_pal = Rc::clone(&s_dyn);
            let s_clean = Rc::clone(&s_dyn);
            let right = stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(chrome_btn("Samples", move || {
                    s_samples.modal.set(StudioModal::SamplePicker);
                }))
                .child(chrome_btn(
                    if palette_open { "Hide Palettes" } else { "Show Palettes" },
                    move || {
                        let mut ctrl = s_pal.controller.borrow_mut();
                        ctrl.palette_open = !ctrl.palette_open;
                        drop(ctrl);
                        s_pal.refresh();
                    },
                ))
                .child(chrome_btn(
                    if clean_screen { "Exit Clean" } else { "Clean Screen" },
                    move || {
                        s_clean.controller.borrow_mut().toggle_clean_screen();
                        s_clean.refresh();
                    },
                ));

            grid()
                .column_definitions("*,Auto")
                .child(left.grid_column(0))
                .child(right.grid_column(1))
                .into()
        }))
        .into()
}

fn ribbon_group(title: &'static str, items: Vec<Element>) -> Element {
    let mut row = stack_panel()
        .orientation(Orientation::Horizontal)
        .spacing(3.0);
    for item in items {
        row = row.child(item);
    }
    border()
        .background(Some(brush_bg_card()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::uniform(1.0))
        .padding(Thickness::new(6.0, 4.0, 6.0, 3.0))
        .child(
            stack_panel()
                .spacing(3.0)
                .child(row)
                .child(
                    text_block()
                        .text(title)
                        .font_size(9.5)
                        .foreground(Some(brush_text_muted()))
                        .horizontal_alignment(HorizontalAlignment::Center),
                ),
        )
        .into()
}

fn tool_btn(
    state: Rc<StudioAppState>,
    label: &'static str,
    tool: ActiveTool,
    active_tool: ActiveTool,
) -> Element {
    let active = tool == active_tool;
    button()
        .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
        .background(Some(if active {
            brush_accent()
        } else {
            brush_bg_chrome()
        }))
        .foreground(Some(brush_text_primary()))
        .on_click(move |_| {
            state.controller.borrow_mut().set_tool(tool);
            state.refresh();
        })
        .child(text_block().text(label).font_size(11.0))
        .into()
}

fn cmd_btn(state: Rc<StudioAppState>, label: &'static str, target: &'static str) -> Element {
    chrome_btn(label, move || {
        state
            .controller
            .borrow_mut()
            .dispatch_catalog_target(target, "");
        state.refresh();
    })
    .into()
}

fn palette_btn(state: Rc<StudioAppState>, label: &'static str, palette: PaletteId) -> Element {
    chrome_btn(label, move || {
        state.controller.borrow_mut().open_palette(palette);
        state.refresh();
    })
    .into()
}

fn sample_btn(state: Rc<StudioAppState>, label: &'static str, sample: &'static str) -> Element {
    chrome_btn(label, move || {
        state.controller.borrow_mut().open_sample_tab(sample);
        state.refresh();
    })
    .into()
}

pub fn chrome_btn(
    label: &str,
    on_click: impl Fn() + 'static,
) -> El<ferroui_controls::Button> {
    button()
        .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
        .background(Some(brush_bg_card()))
        .foreground(Some(brush_text_primary()))
        .on_click(move |_| on_click())
        .child(text_block().text(label.to_string()).font_size(11.0))
}
