use crate::state::{
    brush_accent_line, brush_bg_doc_bar, brush_bg_menubar, brush_border, brush_border_subtle,
    brush_text_bright, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::{BoxedValue, CornerRadius, Thickness};
use ferroui_cad_controls::icons::{agent_icon, shell_icon};
use ferroui_cad_controls::theme;
use ferroui_controls::{ContextMenu, Control, MenuFlyout, MenuItem, PlacementMode};
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::{PaletteDockSide, PaletteId};
use std::rc::Rc;

fn cmd_menu_item(
    label: &str,
    cmd: &'static str,
    state: Rc<StudioAppState>,
) -> El<ferroui_controls::MenuItem> {
    menu_item()
        .header(label.to_string())
        .on_click(move |_| state.execute_command(cmd))
}

fn fn_menu_item(
    label: &str,
    f: impl Fn() + 'static,
) -> El<ferroui_controls::MenuItem> {
    menu_item()
        .header(label.to_string())
        .on_click(move |_| f())
}

/// Classic CAD Menu Bar (`MENUBAR=1`, `24px`, `#252A31`) with all 11 original Shadow Studio
/// dropdown menus (`File`, `Edit`, `View`, `Insert`, `Format`, `Tools`, `Draw`, `Dimension`,
/// `Modify`, `Window`, `Help`) using native FerroUI `Menu` & `MenuItem` controls.
pub fn build_classic_menubar(state: Rc<StudioAppState>) -> Element {
    let s = Rc::clone(&state);
    dynamic(move || -> Element {
        if !s.show_menu_bar.get() {
            return border().height(0.0).into();
        }

        let s_open = Rc::clone(&s);
        let s_font = Rc::clone(&s);
        let s_save = Rc::clone(&s);
        let s_saveas = Rc::clone(&s);
        let s_svg = Rc::clone(&s);
        let s_png = Rc::clone(&s);
        let s_adv = Rc::clone(&s);
        let s_samples = Rc::clone(&s);
        let s_close = Rc::clone(&s);
        let file_menu = menu_item()
            .header("File")
            .child(cmd_menu_item("New Blank Drawing\tCtrl+N", "NEW", Rc::clone(&s)))
            .child(fn_menu_item("Open…\tCtrl+O", move || {
                s_open.open_file_native();
            }))
            .child(fn_menu_item("Load SHX Vector Font…", move || {
                s_font.open_shx_font_native();
            }))
            .child(fn_menu_item("Open Sample Drawing…", move || {
                s_samples.modal.set(StudioModal::SamplePicker);
            }))
            .child(separator())
            .child(fn_menu_item("Save\tCtrl+S", move || {
                s_save.save_active_direct();
            }))
            .child(fn_menu_item("Save As…\tCtrl+Shift+S", move || {
                s_saveas.save_file_as_native(None);
            }))
            .child(cmd_menu_item("Save All Open Drawings", "SAVEALL", Rc::clone(&s)))
            .child(separator())
            .child(fn_menu_item("Export SVG…", move || {
                s_svg.save_file_as_native(Some("svg"));
            }))
            .child(fn_menu_item("Export PNG…", move || {
                s_png.save_file_as_native(Some("png"));
            }))
            .child(fn_menu_item("Advanced Format / Export Options…", move || {
                s_adv.modal.set(StudioModal::SaveFile);
            }))
            .child(fn_menu_item("Page Setup / Plot…", {
                let s_ps = Rc::clone(&s);
                move || s_ps.modal.set(StudioModal::PageSetup)
            }))
            .child(separator())
            .child(fn_menu_item("Close Active Drawing\tCtrl+W", move || {
                let idx = s_close.controller.borrow().active_doc_index;
                s_close.controller.borrow_mut().close_document(idx);
                s_close.refresh();
            }));

        let edit_menu = menu_item()
            .header("Edit")
            .child(cmd_menu_item("Undo\tCtrl+Z", "UNDO", Rc::clone(&s)))
            .child(cmd_menu_item("Redo\tCtrl+Y", "REDO", Rc::clone(&s)))
            .child(separator())
            .child(cmd_menu_item("Select All\tCtrl+A", "SELECTALL", Rc::clone(&s)))
            .child(cmd_menu_item("Quick Select Similar", "QSELECT", Rc::clone(&s)))
            .child(cmd_menu_item("Match Properties", "MATCHPROP", Rc::clone(&s)))
            .child(cmd_menu_item("Erase Selected\tDel", "ERASE", Rc::clone(&s)));

        let s_clean = Rc::clone(&s);
        let s_pal = Rc::clone(&s);
        let s_agent = Rc::clone(&s);
        let s_proj = Rc::clone(&s);
        let view_menu = menu_item()
            .header("View")
            .child(cmd_menu_item("Zoom Extents", "ZOOM", Rc::clone(&s)))
            .child(cmd_menu_item("Pan", "PAN", Rc::clone(&s)))
            .child(fn_menu_item("Cycle Projection (2D / Iso / Persp)", move || {
                s_proj.controller.borrow_mut().cycle_viewport_projection();
                s_proj.refresh();
            }))
            .child(separator())
            .child(fn_menu_item("Toggle Palettes\tCtrl+Shift+H", move || {
                let mut c = s_pal.controller.borrow_mut();
                c.palette_open = !c.palette_open;
                drop(c);
                s_pal.sync_dock_layout();
                s_pal.refresh();
            }))
            .child(fn_menu_item("Toggle Agents Dock\tCtrl+Shift+A", move || {
                s_agent.toggle_agent_dock();
            }))
            .child(fn_menu_item("Clean Screen\tCtrl+0", move || {
                s_clean.controller.borrow_mut().toggle_clean_screen();
                s_clean.sync_dock_layout();
                s_clean.refresh();
            }))
            .child(cmd_menu_item("Hide Menu Bar", "MENUBAR", Rc::clone(&s)));

        let s_blk = Rc::clone(&s);
        let s_sym = Rc::clone(&s);
        let s_att = Rc::clone(&s);
        let insert_menu = menu_item()
            .header("Insert")
            .child(fn_menu_item("Blocks Palette…", move || {
                s_blk.controller.borrow_mut().open_palette(PaletteId::Blocks);
                s_blk.sync_dock_active_palette();
                s_blk.refresh();
            }))
            .child(fn_menu_item("Discipline Symbols…", move || {
                s_sym.controller.borrow_mut().open_palette(PaletteId::Symbols);
                s_sym.sync_dock_active_palette();
                s_sym.refresh();
            }))
            .child(separator())
            .child(cmd_menu_item("Create Block (BLOCK)", "BLOCK", Rc::clone(&s)))
            .child(cmd_menu_item("Edit Block Definition (BEDIT)", "BEDIT", Rc::clone(&s)))
            .child(fn_menu_item("Block Attributes (BATTMAN/EATTEDIT)…", move || {
                s_att.modal.set(StudioModal::BlockManagerDialog);
            }));

        let s_lay = Rc::clone(&s);
        let s_lf = Rc::clone(&s);
        let s_las = Rc::clone(&s);
        let s_lt = Rc::clone(&s);
        let s_ts = Rc::clone(&s);
        let s_an = Rc::clone(&s);
        let format_menu = menu_item()
            .header("Format")
            .child(fn_menu_item("Layers Palette…", move || {
                s_lay.controller.borrow_mut().open_palette(PaletteId::Layers);
                s_lay.sync_dock_active_palette();
                s_lay.refresh();
            }))
            .child(fn_menu_item("Layer Filters & Isolation…", move || {
                s_lf.modal.set(StudioModal::LayerFilters);
            }))
            .child(fn_menu_item("Layer States (LAS)…", move || {
                s_las.modal.set(StudioModal::LayerStateTransfer);
            }))
            .child(separator())
            .child(fn_menu_item("Linetype Manager…", move || {
                s_lt.modal.set(StudioModal::LinetypeManager);
            }))
            .child(fn_menu_item("Text Style Manager…", move || {
                s_ts.modal.set(StudioModal::TextStyleManager);
            }))
            .child(fn_menu_item("Annotation Scale…", move || {
                s_an.modal.set(StudioModal::AnnotationScale);
            }))
            .child(fn_menu_item("Dimension Style… (DIMSTYLE)", {
                let s_ds = Rc::clone(&s);
                move || s_ds.modal.set(StudioModal::DimensionStyleManager)
            }))
            .child(fn_menu_item("Drawing Units… (UNITS)", {
                let s_un = Rc::clone(&s);
                move || s_un.modal.set(StudioModal::DrawingUnits)
            }));

        let s_set = Rc::clone(&s);
        let s_cmd = Rc::clone(&s);
        let s_f2 = Rc::clone(&s);
        let s_ws = Rc::clone(&s);
        let tools_menu = menu_item()
            .header("Tools")
            .child(fn_menu_item("Command Search…\tCtrl+K", move || {
                s_cmd.modal.set(StudioModal::CommandSearch);
            }))
            .child(fn_menu_item("Drafting Settings…", move || {
                s_set.modal.set(StudioModal::DraftingSettings);
            }))
            .child(fn_menu_item("Command Text Window…\tCtrl+F2", move || {
                s_f2.modal.set(StudioModal::CommandTextWindow);
            }))
            .child(separator())
            .child(cmd_menu_item("Measure Distance (DIST)", "DIST", Rc::clone(&s)))
            .child(cmd_menu_item("Measure Area (AREA)", "AREA", Rc::clone(&s)))
            .child(cmd_menu_item("Drawing Health Check", "HEALTH", Rc::clone(&s)))
            .child(fn_menu_item("UI Workspaces Manager…", move || {
                s_ws.modal.set(StudioModal::WorkspaceTransfer);
            }));

        let draw_menu = menu_item()
            .header("Draw")
            .child(cmd_menu_item("Line (L)", "LINE", Rc::clone(&s)))
            .child(cmd_menu_item("Polyline (PL)", "PLINE", Rc::clone(&s)))
            .child(cmd_menu_item("Rectangle (REC)", "RECTANG", Rc::clone(&s)))
            .child(cmd_menu_item("Polygon (POL)", "POLYGON", Rc::clone(&s)))
            .child(cmd_menu_item("Circle (C)", "CIRCLE", Rc::clone(&s)))
            .child(cmd_menu_item("Arc (A)", "ARC", Rc::clone(&s)))
            .child(cmd_menu_item("Ellipse (EL)", "ELLIPSE", Rc::clone(&s)))
            .child(cmd_menu_item("Spline (SPL)", "SPLINE", Rc::clone(&s)))
            .child(cmd_menu_item("Point (PO)", "POINT", Rc::clone(&s)))
            .child(separator())
            .child(cmd_menu_item("Hatch (H)", "HATCH", Rc::clone(&s)))
            .child(cmd_menu_item("Hatch Polygon (HP)", "HATCHPOLY", Rc::clone(&s)))
            .child(cmd_menu_item("Single-Line Text (DT)", "TEXT", Rc::clone(&s)))
            .child(cmd_menu_item("Multiline Text (MT)", "MTEXT", Rc::clone(&s)));

        let dim_menu = menu_item()
            .header("Dimension")
            .child(cmd_menu_item("Linear Dimension (DLI)", "DIMLINEAR", Rc::clone(&s)))
            .child(cmd_menu_item("Aligned Dimension (DAL)", "DIMALIGNED", Rc::clone(&s)))
            .child(cmd_menu_item("Radius Dimension (DRA)", "DIMRADIUS", Rc::clone(&s)))
            .child(cmd_menu_item("Diameter Dimension (DDI)", "DIMDIAMETER", Rc::clone(&s)))
            .child(cmd_menu_item("Angular Dimension (DAN)", "DIMANGULAR", Rc::clone(&s)));

        let modify_menu = menu_item()
            .header("Modify")
            .child(cmd_menu_item("Move (M)", "MOVE", Rc::clone(&s)))
            .child(cmd_menu_item("Copy (CO)", "COPY", Rc::clone(&s)))
            .child(cmd_menu_item("Rotate (RO)", "ROTATE", Rc::clone(&s)))
            .child(cmd_menu_item("Scale (SC)", "SCALE", Rc::clone(&s)))
            .child(cmd_menu_item("Mirror (MI)", "MIRROR", Rc::clone(&s)))
            .child(cmd_menu_item("Stretch (S)", "STRETCH", Rc::clone(&s)))
            .child(separator())
            .child(cmd_menu_item("Offset (O)", "OFFSET", Rc::clone(&s)))
            .child(cmd_menu_item("Trim (TR)", "TRIM", Rc::clone(&s)))
            .child(cmd_menu_item("Extend (EX)", "EXTEND", Rc::clone(&s)))
            .child(cmd_menu_item("Fillet (F)", "FILLET", Rc::clone(&s)))
            .child(cmd_menu_item("Chamfer (CHA)", "CHAMFER", Rc::clone(&s)))
            .child(cmd_menu_item("Break (BR)", "BREAK", Rc::clone(&s)))
            .child(cmd_menu_item("Array (AR)", "ARRAY", Rc::clone(&s)))
            .child(cmd_menu_item("Join (J)", "JOIN", Rc::clone(&s)))
            .child(cmd_menu_item("Explode (X)", "EXPLODE", Rc::clone(&s)));

        let s_d1 = Rc::clone(&s);
        let s_d2 = Rc::clone(&s);
        let s_d3 = Rc::clone(&s);
        let s_w1 = Rc::clone(&s);
        let s_w2 = Rc::clone(&s);
        let s_w3 = Rc::clone(&s);
        let window_menu = menu_item()
            .header("Window")
            .child(fn_menu_item("Dock Palettes Right", move || {
                s_d1.controller.borrow_mut().palette_dock = PaletteDockSide::Right;
                s_d1.sync_dock_layout();
                s_d1.refresh();
            }))
            .child(fn_menu_item("Dock Palettes Left", move || {
                s_d2.controller.borrow_mut().palette_dock = PaletteDockSide::Left;
                s_d2.sync_dock_layout();
                s_d2.refresh();
            }))
            .child(fn_menu_item("Dual Dock (Left + Right)", move || {
                s_d3.controller.borrow_mut().palette_dock = PaletteDockSide::Dual;
                s_d3.sync_dock_layout();
                s_d3.refresh();
            }))
            .child(separator())
            .child(fn_menu_item("Workspace: Drafting & Annotation", move || {
                s_w1.controller
                    .borrow_mut()
                    .apply_workspace_profile("Drafting & Annotation");
                s_w1.sync_dock_layout();
                s_w1.refresh();
            }))
            .child(fn_menu_item("Workspace: Graph Analysis", move || {
                s_w2.controller
                    .borrow_mut()
                    .apply_workspace_profile("Graph Analysis");
                s_w2.sync_dock_layout();
                s_w2.refresh();
            }))
            .child(fn_menu_item("Workspace: Discipline Analysis", {
                let s_w4 = Rc::clone(&s);
                move || {
                    s_w4.controller
                        .borrow_mut()
                        .apply_workspace_profile("Discipline Analysis");
                    s_w4.sync_dock_layout();
                    s_w4.refresh();
                }
            }))
            .child(fn_menu_item("Workspace: Agents & Automation", move || {
                s_w3.controller
                    .borrow_mut()
                    .apply_workspace_profile("Agents & Automation");
                s_w3.sync_dock_layout();
                s_w3.refresh();
            }));

        let s_help = Rc::clone(&s);
        let s_rst = Rc::clone(&s);
        let help_menu = menu_item()
            .header("Help")
            .child(fn_menu_item("Shortcuts & Command Guide\tF1", move || {
                s_help.modal.set(StudioModal::Help);
            }))
            .child(fn_menu_item("Reset UI Layout", move || {
                s_rst.controller.borrow_mut().reset_ui();
                s_rst.reset_dock_layout();
            }));

        border()
            .height(24.0)
            .background(Some(brush_bg_menubar()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(4.0, 0.0, 4.0, 0.0))
            .child(
                menu()
                    .background(Some(brush_bg_menubar()))
                    .foreground(Some(brush_text_primary()))
                    .font_size(11.5)
                    .child(file_menu)
                    .child(edit_menu)
                    .child(view_menu)
                    .child(insert_menu)
                    .child(format_menu)
                    .child(tools_menu)
                    .child(draw_menu)
                    .child(dim_menu)
                    .child(modify_menu)
                    .child(window_menu)
                    .child(help_menu),
            )
            .into()
    })
}

/// Shadow Studio Document Bar (`31px`, `#20242B`, matching `studio-shell.html:21` &
/// `workspace-shell.css:19-28`):
/// `[Drawing List ☰] [Document Tabs...] [+ New] [Agents Badge] <spacer> [Workspaces] [Dock] [Palettes] [Clean Screen]`
pub fn build_document_tabs(state: Rc<StudioAppState>) -> Element {
    let s = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s.rev.get();
        let agent_open = s.agent_dock_open.get();
        let (tabs, active, pal_vis, dock_side, clean, agent_count) = {
            let ctrl = s.controller.borrow();
            let list: Vec<(usize, String, bool, String)> = ctrl
                .documents
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let path_tip = d
                        .file_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| format!("{} (unsaved drawing)", d.title));
                    (i, d.title.clone(), d.dirty, path_tip)
                })
                .collect();
            (
                list,
                ctrl.active_doc_index,
                ctrl.palette_open,
                ctrl.palette_dock,
                ctrl.clean_screen,
                ctrl.agent_session.transcript().len(),
            )
        };

        let mut tab_strip = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Bottom);

        // Native Drawing List MenuFlyout (open drawings + New/Open/Samples)
        let list_fly = MenuFlyout::new();
        list_fly.set_placement(PlacementMode::Bottom);
        for (idx, title, dirty, _) in &tabs {
            let mi = MenuItem::new();
            let prefix = if *idx == active { "● " } else { "  " };
            let mark = if *dirty { " *" } else { "" };
            mi.set_header(Some(Rc::new(format!("{prefix}{title}{mark}"))));
            let s_sw = Rc::clone(&s);
            let target_idx = *idx;
            mi.click(move |_, _| {
                s_sw.controller.borrow_mut().switch_document(target_idx);
                s_sw.refresh();
            });
            list_fly.items().add(Some(Control::boxed(mi)));
        }
        let mi_new = MenuItem::new();
        mi_new.set_header(Some(Rc::new("+ New Blank Drawing (Ctrl+N)".to_string())));
        let s_ln = Rc::clone(&s);
        mi_new.click(move |_, _| {
            s_ln.controller.borrow_mut().new_blank_document();
            s_ln.refresh();
        });
        list_fly.items().add(Some(Control::boxed(mi_new)));

        let mi_open = MenuItem::new();
        mi_open.set_header(Some(Rc::new("Open DXF / DWG… (Ctrl+O)".to_string())));
        let s_lo = Rc::clone(&s);
        mi_open.click(move |_, _| s_lo.open_file_native());
        list_fly.items().add(Some(Control::boxed(mi_open)));

        let mi_samp = MenuItem::new();
        mi_samp.set_header(Some(Rc::new("Open Built-in Sample…".to_string())));
        let s_ls = Rc::clone(&s);
        mi_samp.click(move |_, _| s_ls.modal.set(StudioModal::SamplePicker));
        list_fly.items().add(Some(Control::boxed(mi_samp)));

        tab_strip = tab_strip.child(
            button()
                .width(27.0)
                .height(25.0)
                .padding(Thickness::uniform(0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .class("cad-icon-btn")
                .border_thickness(Thickness::uniform(0.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                .tool_tip_tip(Some(
                    Rc::new("Open Drawings & Samples".to_string()) as BoxedValue,
                ))
                .flyout(Some(list_fly.upcast()))
                .child(shell_icon("menu", 14.0, theme::COLOR_TEXT_PRIMARY)),
        );

        let total_tabs = tabs.len();
        for (idx, title, dirty, path_tip) in tabs {
            let is_active = idx == active;
            let s_sel = Rc::clone(&s);
            let s_close = Rc::clone(&s);
            let label = if dirty { format!("● {title}") } else { title };
            let tab_bg = if is_active {
                theme::brush_rgb(theme::COLOR_DOC_TAB_ACTIVE)
            } else {
                theme::brush_rgb(theme::COLOR_DOC_TAB_INACTIVE)
            };
            let top_accent = if is_active {
                theme::brush_rgb(theme::COLOR_DOC_TAB_ACCENT)
            } else {
                brush_border()
            };

            // Pro CAD right-click ContextMenu on every drawing tab (attached to outer tab border!)
            let tab_ctx = ContextMenu::new();
            let cm_new = MenuItem::new();
            cm_new.set_header(Some(Rc::new("New Drawing (Ctrl+N)".to_string())));
            let s_cn = Rc::clone(&s);
            cm_new.click(move |_, _| {
                s_cn.controller.borrow_mut().new_blank_document();
                s_cn.refresh();
            });
            tab_ctx.items().add(Some(Control::boxed(cm_new)));

            let cm_save = MenuItem::new();
            cm_save.set_header(Some(Rc::new("Save Drawing".to_string())));
            let s_cs = Rc::clone(&s);
            cm_save.click(move |_, _| {
                s_cs.controller.borrow_mut().switch_document(idx);
                s_cs.save_active_direct();
            });
            tab_ctx.items().add(Some(Control::boxed(cm_save)));

            let cm_saveas = MenuItem::new();
            cm_saveas.set_header(Some(Rc::new("Save As…".to_string())));
            let s_csas = Rc::clone(&s);
            cm_saveas.click(move |_, _| {
                s_csas.controller.borrow_mut().switch_document(idx);
                s_csas.save_file_as_native(None);
            });
            tab_ctx.items().add(Some(Control::boxed(cm_saveas)));

            let cm_saveall = MenuItem::new();
            cm_saveall.set_header(Some(Rc::new("Save All Open Drawings".to_string())));
            let s_csa = Rc::clone(&s);
            cm_saveall.click(move |_, _| s_csa.execute_command("SAVEALL"));
            tab_ctx.items().add(Some(Control::boxed(cm_saveall)));

            let cm_close = MenuItem::new();
            cm_close.set_header(Some(Rc::new("Close (Ctrl+W)".to_string())));
            let s_cc = Rc::clone(&s);
            cm_close.click(move |_, _| {
                s_cc.controller.borrow_mut().close_document(idx);
                s_cc.refresh();
            });
            tab_ctx.items().add(Some(Control::boxed(cm_close)));

            if total_tabs > 1 {
                let cm_others = MenuItem::new();
                cm_others.set_header(Some(Rc::new("Close Other Drawings".to_string())));
                let s_co = Rc::clone(&s);
                cm_others.click(move |_, _| {
                    let mut ctrl = s_co.controller.borrow_mut();
                    let count = ctrl.documents.len();
                    for i in (0..count).rev() {
                        if i != idx {
                            ctrl.close_document(i);
                        }
                    }
                    drop(ctrl);
                    s_co.refresh();
                });
                tab_ctx.items().add(Some(Control::boxed(cm_others)));

                let cm_all = MenuItem::new();
                cm_all.set_header(Some(Rc::new("Close All Drawings".to_string())));
                let s_ca = Rc::clone(&s);
                cm_all.click(move |_, _| {
                    let mut ctrl = s_ca.controller.borrow_mut();
                    let count = ctrl.documents.len();
                    for i in (0..count).rev() {
                        ctrl.close_document(i);
                    }
                    drop(ctrl);
                    s_ca.refresh();
                });
                tab_ctx.items().add(Some(Control::boxed(cm_all)));
            }

            tab_strip = tab_strip.child(
                border()
                    .height(26.0)
                    .background(Some(tab_bg))
                    .border_brush(Some(top_accent))
                    .border_thickness(Thickness::new(
                        1.0,
                        if is_active { 2.0 } else { 1.0 },
                        1.0,
                        0.0,
                    ))
                    .corner_radius(CornerRadius::new(3.0, 3.0, 0.0, 0.0))
                    .padding(Thickness::new(8.0, 0.0, 4.0, 0.0))
                    .tool_tip_tip(Some(Rc::new(path_tip) as BoxedValue))
                    .with(move |b| {
                        b.set_context_menu(Some(tab_ctx.clone()));
                    })
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(4.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .child(
                                button()
                                    .height(22.0)
                                    .min_height(0.0)
                                    .padding(Thickness::new(2.0, 0.0, 2.0, 0.0))
                                    .vertical_content_alignment(VerticalAlignment::Center)
                                    .background(Some(theme::brush_argb(0, 0)))
                                    .border_thickness(Thickness::uniform(0.0))
                                    .foreground(Some(if is_active {
                                        brush_text_bright()
                                    } else {
                                        brush_text_muted()
                                    }))
                                    .on_click(move |_| {
                                        s_sel.controller.borrow_mut().switch_document(idx);
                                        s_sel.refresh();
                                    })
                                    .child(
                                        text_block()
                                            .text(label)
                                            .font_size(11.0)
                                            .vertical_alignment(VerticalAlignment::Center),
                                    ),
                            )
                            .child(
                                button()
                                    .width(18.0)
                                    .height(18.0)
                                    .min_height(0.0)
                                    .padding(Thickness::uniform(0.0))
                                    .horizontal_content_alignment(HorizontalAlignment::Center)
                                    .vertical_content_alignment(VerticalAlignment::Center)
                                    .class("cad-icon-btn")
                                    .border_thickness(Thickness::uniform(0.0))
                                    .corner_radius(CornerRadius::uniform(theme::RADIUS_SM))
                                    .tool_tip_tip(Some(
                                        Rc::new("Close Drawing".to_string()) as BoxedValue,
                                    ))
                                    .on_click(move |_| {
                                        s_close.controller.borrow_mut().close_document(idx);
                                        s_close.refresh();
                                    })
                                    .child(shell_icon("close", 9.5, theme::COLOR_TEXT_MUTED)),
                            ),
                    ),
            );
        }

        let s_new = Rc::clone(&s);
        tab_strip = tab_strip.child(icon_chrome_btn(
            "plus",
            "New Blank Drawing (Ctrl+N)",
            move || {
                s_new.controller.borrow_mut().new_blank_document();
                s_new.refresh();
            },
        ));

        let s_ag = Rc::clone(&s);
        let ag_bg = if agent_open {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON)
        } else {
            theme::brush_rgb(theme::COLOR_AGENT_PANEL)
        };
        let ag_border = if agent_open {
            theme::brush_rgb(theme::COLOR_AGENT_ACCENT)
        } else {
            theme::brush_rgb(theme::COLOR_AGENT_EDGE)
        };
        tab_strip = tab_strip.child(
            button()
                .height(24.0)
                .min_height(0.0)
                .margin(Thickness::new(6.0, 0.0, 0.0, 2.0))
                .padding(Thickness::new(8.0, 0.0, 7.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_content_alignment(HorizontalAlignment::Center)
                .vertical_content_alignment(VerticalAlignment::Center)
                .background(Some(ag_bg))
                .border_brush(Some(ag_border))
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
                .tool_tip_tip(Some(
                    Rc::new("Toggle Shadow Agent Workspace (Ctrl+Shift+A)".to_string())
                        as BoxedValue,
                ))
                .on_click(move |_| {
                    s_ag.toggle_agent_dock();
                })
                .child(
                    stack_panel()
                        .orientation(Orientation::Horizontal)
                        .spacing(5.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .child(agent_icon("agent", 13.5, theme::COLOR_AGENT_ACCENT))
                        .child(
                            text_block()
                                .text("Agents")
                                .font_size(11.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(Some(brush_text_bright())),
                        )
                        .child(
                            border()
                                .height(15.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .background(Some(theme::brush_rgb(theme::COLOR_AGENT_BG)))
                                .corner_radius(CornerRadius::uniform(7.5))
                                .padding(Thickness::new(5.0, 0.0, 5.0, 0.0))
                                .child(
                                    text_block()
                                        .text(format!("{agent_count}"))
                                        .font_size(9.5)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .foreground(Some(theme::brush_rgb(
                                            theme::COLOR_AGENT_ACCENT,
                                        ))),
                                ),
                        ),
                ),
        );

        let s_pal = Rc::clone(&s);
        let s_dock = Rc::clone(&s);
        let s_clean = Rc::clone(&s);

        // Quick-jump MenuFlyout for ALL 14 CAD Tool Palettes (including Shadow Agents)
        let pal_fly = MenuFlyout::new();
        pal_fly.set_placement(PlacementMode::Bottom);
        let (active_pal, active_ws, all_ws) = {
            let ctrl = s.controller.borrow();
            (
                ctrl.active_palette,
                ctrl.active_workspace_name.clone(),
                ctrl.workspace_profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
            )
        };
        for pid in PaletteId::ALL {
            let mi = MenuItem::new();
            let mark = if pid == PaletteId::Agents {
                if agent_open { "✓ " } else { "○ " }
            } else if pid == active_pal && pal_vis {
                "● "
            } else {
                "  "
            };
            mi.set_header(Some(Rc::new(format!("{mark}{}", pid.title()))));
            let s_p = Rc::clone(&s);
            mi.click(move |_, _| {
                if pid == PaletteId::Agents {
                    s_p.toggle_agent_dock();
                } else {
                    s_p.controller.borrow_mut().open_palette(pid);
                    s_p.sync_dock_active_palette();
                    s_p.refresh();
                }
            });
            pal_fly.items().add(Some(Control::boxed(mi)));
        }

        let pal_jump_btn = button()
            .height(24.0)
            .min_height(0.0)
            .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
            .horizontal_content_alignment(HorizontalAlignment::Center)
            .vertical_content_alignment(VerticalAlignment::Center)
            .class("cad-chrome-btn")
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
            .tool_tip_tip(Some(
                Rc::new("Jump to Any CAD Tool Palette (14 palettes)".to_string()) as BoxedValue,
            ))
            .flyout(Some(pal_fly.upcast()))
            .child(
                text_block()
                    .text("Palettes ▾")
                    .font_size(11.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .foreground(Some(brush_text_primary())),
            );

        // Live Workspace Switcher MenuFlyout (all preset + custom profiles + Reset + Transfer JSON)
        let ws_fly = MenuFlyout::new();
        ws_fly.set_placement(PlacementMode::Bottom);
        for ws_name in all_ws {
            let mi = MenuItem::new();
            let is_cur = active_ws.eq_ignore_ascii_case(&ws_name);
            mi.set_header(Some(Rc::new(format!(
                "{} {ws_name}",
                if is_cur { "●" } else { "○" }
            ))));
            let s_w = Rc::clone(&s);
            let target = ws_name.clone();
            mi.click(move |_, _| {
                s_w.controller.borrow_mut().apply_workspace_profile(&target);
                s_w.sync_dock_layout();
                s_w.refresh();
            });
            ws_fly.items().add(Some(Control::boxed(mi)));
        }
        let mi_ws_rst = MenuItem::new();
        mi_ws_rst.set_header(Some(Rc::new("Reset FerroDock Layout".to_string())));
        let s_wr = Rc::clone(&s);
        mi_ws_rst.click(move |_, _| s_wr.reset_dock_layout());
        ws_fly.items().add(Some(Control::boxed(mi_ws_rst)));

        let mi_ws_mgr = MenuItem::new();
        mi_ws_mgr.set_header(Some(Rc::new("Customize & Transfer Workspaces…".to_string())));
        let s_wm = Rc::clone(&s);
        mi_ws_mgr.click(move |_, _| s_wm.modal.set(StudioModal::WorkspaceTransfer));
        ws_fly.items().add(Some(Control::boxed(mi_ws_mgr)));

        let ws_btn = button()
            .height(24.0)
            .min_height(0.0)
            .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
            .horizontal_content_alignment(HorizontalAlignment::Center)
            .vertical_content_alignment(VerticalAlignment::Center)
            .class("cad-chrome-btn")
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
            .tool_tip_tip(Some(
                Rc::new(format!("Switch Workspace (Current: {active_ws})")) as BoxedValue,
            ))
            .flyout(Some(ws_fly.upcast()))
            .child(
                stack_panel()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .child(shell_icon("workspace", 13.0, theme::COLOR_TEXT_PRIMARY))
                    .child(
                        text_block()
                            .text("Workspaces ▾")
                            .font_size(11.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .foreground(Some(brush_text_primary())),
                    ),
            );

        let s_float = Rc::clone(&s);
        let right_tools = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(3.0)
            .vertical_alignment(VerticalAlignment::Center)
            .horizontal_alignment(HorizontalAlignment::Right)
            .child(pal_jump_btn)
            .child(ws_btn)
            .child(icon_text_btn(
                "layout",
                match dock_side {
                    PaletteDockSide::Right => "Dock: Right",
                    PaletteDockSide::Left => "Dock: Left",
                    PaletteDockSide::Dual => "Dock: Dual",
                },
                pal_vis,
                "Cycle Palette Dock Side (Left / Dual / Right)",
                move || {
                    s_dock.controller.borrow_mut().toggle_palette_dock();
                    s_dock.sync_dock_layout();
                    s_dock.refresh();
                },
            ))
            .child(icon_toggle_btn(
                "float",
                false,
                "Float Active Palette into Movable Window",
                move || {
                    if let Some(host) = s_float.dock_host.borrow().clone() {
                        let pid = s_float.controller.borrow().active_palette;
                        host.float_palette(pid);
                    }
                    s_float.refresh();
                },
            ))
            .child(icon_toggle_btn(
                "window",
                pal_vis,
                "Show / Hide Palettes (Ctrl+Shift+H)",
                move || {
                    let mut c = s_pal.controller.borrow_mut();
                    c.palette_open = !c.palette_open;
                    drop(c);
                    s_pal.sync_dock_layout();
                    s_pal.refresh();
                },
            ))
            .child(icon_toggle_btn(
                "clean",
                clean,
                "Clean Screen (Ctrl+0)",
                move || {
                    s_clean.controller.borrow_mut().toggle_clean_screen();
                    s_clean.sync_dock_layout();
                    s_clean.refresh();
                },
            ));

        let tab_scroll = scroll_viewer()
            .horizontal_scroll_bar_visibility(ferroui_controls::primitives::ScrollBarVisibility::Auto)
            .vertical_scroll_bar_visibility(ferroui_controls::primitives::ScrollBarVisibility::Disabled)
            .child(tab_strip);

        border()
            .height(31.0)
            .background(Some(brush_bg_doc_bar()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 1.0))
            .padding(Thickness::new(4.0, 0.0, 6.0, 0.0))
            .child(
                grid()
                    .column_definitions("*,Auto")
                    .child(tab_scroll.grid_column(0))
                    .child(right_tools.grid_column(1)),
            )
            .into()
    })
}

pub fn icon_chrome_btn(
    icon_name: &'static str,
    tooltip: &'static str,
    on_click: impl Fn() + 'static,
) -> El<ferroui_controls::Button> {
    button()
        .width(26.0)
        .height(24.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .vertical_alignment(VerticalAlignment::Center)
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .class("cad-icon-btn")
        .border_thickness(Thickness::uniform(0.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| on_click())
        .child(shell_icon(icon_name, 13.5, theme::COLOR_TEXT_PRIMARY))
}

pub fn icon_toggle_btn(
    icon_name: &'static str,
    active: bool,
    tooltip: &'static str,
    on_click: impl Fn() + 'static,
) -> El<ferroui_controls::Button> {
    button()
        .width(26.0)
        .height(24.0)
        .min_height(0.0)
        .padding(Thickness::uniform(0.0))
        .vertical_alignment(VerticalAlignment::Center)
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(if active {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_ON)
        } else {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_OFF)
        }))
        .border_brush(Some(if active {
            brush_accent_line()
        } else {
            brush_border_subtle()
        }))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| on_click())
        .child(shell_icon(
            icon_name,
            13.5,
            if active {
                theme::COLOR_TEXT_BRIGHT
            } else {
                theme::COLOR_TEXT_MUTED
            },
        ))
}

pub fn icon_text_btn(
    icon_name: &'static str,
    label: &str,
    active: bool,
    tooltip: &'static str,
    on_click: impl Fn() + 'static,
) -> El<ferroui_controls::Button> {
    button()
        .height(24.0)
        .min_height(0.0)
        .padding(Thickness::new(7.0, 0.0, 7.0, 0.0))
        .vertical_alignment(VerticalAlignment::Center)
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .background(Some(if active {
            theme::brush_rgb(theme::COLOR_DOC_TAB_ACTIVE)
        } else {
            theme::brush_rgb(theme::COLOR_STATUS_BTN_OFF)
        }))
        .border_brush(Some(brush_border_subtle()))
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .tool_tip_tip(Some(Rc::new(tooltip.to_string()) as BoxedValue))
        .on_click(move |_| on_click())
        .child(
            stack_panel()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .vertical_alignment(VerticalAlignment::Center)
                .child(shell_icon(icon_name, 13.0, theme::COLOR_TEXT_PRIMARY))
                .child(
                    text_block()
                        .text(label.to_string())
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .foreground(Some(brush_text_primary())),
                ),
        )
}

pub fn chrome_btn(label: &str, on_click: impl Fn() + 'static) -> El<ferroui_controls::Button> {
    button()
        .min_height(22.0)
        .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .class("cad-chrome-btn")
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .foreground(Some(brush_text_primary()))
        .on_click(move |_| on_click())
        .child(
            text_block()
                .text(label.to_string())
                .font_size(11.0)
                .vertical_alignment(VerticalAlignment::Center),
        )
}

pub fn accent_btn(label: &str, on_click: impl Fn() + 'static) -> El<ferroui_controls::Button> {
    button()
        .min_height(24.0)
        .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
        .horizontal_content_alignment(HorizontalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .class("cad-accent-btn")
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(theme::RADIUS_MD))
        .foreground(Some(brush_text_bright()))
        .on_click(move |_| on_click())
        .child(
            text_block()
                .text(label.to_string())
                .font_size(11.5)
                .vertical_alignment(VerticalAlignment::Center),
        )
}

pub fn muted_header(label: &str) -> El<ferroui_controls::TextBlock> {
    text_block()
        .text(label.to_string())
        .font_size(10.5)
        .foreground(Some(brush_text_muted()))
}
