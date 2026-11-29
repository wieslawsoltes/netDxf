use crate::state::{
    brush_accent, brush_bg_card, brush_bg_chrome, brush_bg_panel, brush_border,
    brush_text_accent, brush_text_muted, brush_text_primary, StudioAppState, StudioModal,
};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::Thickness;
use ferroui_view::prelude::*;
use netdxf_shadow_studio_ui::PaletteDockSide;
use std::rc::Rc;

/// Optional Classic CAD Menu Bar (`MENUBAR=1`) below the Ribbon.
pub fn build_classic_menu_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    dynamic(move || -> Element {
        let _ = s_dyn.rev.get();
        if !s_dyn.controller.borrow().aids.show_menu_bar {
            return stack_panel().into();
        }
        let entries: [(&str, StudioModal, Option<&str>); 10] = [
            ("File", StudioModal::SaveFile, None),
            ("Edit", StudioModal::None, Some("UNDO")),
            ("View", StudioModal::None, Some("ZOOMEXTENTS")),
            ("Insert", StudioModal::BlockManagerDialog, None),
            ("Format", StudioModal::LayerStateTransfer, None),
            ("Tools", StudioModal::DraftingSettings, None),
            ("Draw", StudioModal::None, Some("LINE")),
            ("Dimension", StudioModal::None, Some("DIMLINEAR")),
            ("Modify", StudioModal::None, Some("MOVE")),
            ("Help", StudioModal::Help, None),
        ];
        let mut row = stack_panel()
            .orientation(Orientation::Horizontal)
            .spacing(4.0);
        for (label, modal, target) in entries {
            let s = Rc::clone(&s_dyn);
            row = row.child(chrome_btn(label, move || {
                if let Some(t) = target {
                    s.controller.borrow_mut().dispatch_catalog_target(t, "");
                    s.refresh();
                } else {
                    s.modal.set(modal);
                }
            }));
        }
        border()
            .background(Some(brush_bg_chrome()))
            .border_brush(Some(brush_border()))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
            .child(row)
            .into()
    })
}

/// Builds the Multi-Document Tab Bar (`Drawing1`, `+ New`, `Samples`, `UI Workspaces`, `Palettes`, `Dock`, `Clean Screen`).
pub fn build_document_bar(state: Rc<StudioAppState>) -> Element {
    let s_dyn = Rc::clone(&state);
    border()
        .background(Some(brush_bg_panel()))
        .border_brush(Some(brush_border()))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(6.0, 3.0, 6.0, 3.0))
        .child(dynamic(move || -> Element {
            let _ = s_dyn.rev.get();
            let (tabs, active_idx, palette_open, dock_side, clean_screen) = {
                let ctrl = s_dyn.controller.borrow();
                let list: Vec<(usize, String, bool)> = ctrl
                    .documents
                    .iter()
                    .enumerate()
                    .map(|(i, d)| (i, d.title.clone(), d.dirty))
                    .collect();
                (
                    list,
                    ctrl.active_doc_index,
                    ctrl.palette_open,
                    ctrl.palette_dock,
                    ctrl.clean_screen,
                )
            };

            let mut left = stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(4.0);

            for (idx, title, dirty) in tabs {
                let is_active = idx == active_idx;
                let s_sw = Rc::clone(&s_dyn);
                let s_cl = Rc::clone(&s_dyn);
                let display = if dirty {
                    format!("{title}*")
                } else {
                    title
                };

                let tab_chip = border()
                    .background(Some(if is_active {
                        brush_bg_card()
                    } else {
                        brush_bg_panel()
                    }))
                    .border_brush(Some(if is_active {
                        brush_accent()
                    } else {
                        brush_border()
                    }))
                    .border_thickness(Thickness::uniform(1.0))
                    .child(
                        stack_panel()
                            .orientation(Orientation::Horizontal)
                            .spacing(2.0)
                            .child(
                                button()
                                    .padding(Thickness::new(8.0, 2.0, 4.0, 2.0))
                                    .background(Some(if is_active {
                                        brush_bg_card()
                                    } else {
                                        brush_bg_panel()
                                    }))
                                    .foreground(Some(if is_active {
                                        brush_text_primary()
                                    } else {
                                        brush_text_muted()
                                    }))
                                    .on_click(move |_| {
                                        s_sw.controller.borrow_mut().switch_document(idx);
                                        s_sw.refresh();
                                    })
                                    .child(text_block().text(display).font_size(11.0)),
                            )
                            .child(
                                button()
                                    .padding(Thickness::new(4.0, 2.0, 6.0, 2.0))
                                    .background(Some(if is_active {
                                        brush_bg_card()
                                    } else {
                                        brush_bg_panel()
                                    }))
                                    .foreground(Some(brush_text_muted()))
                                    .on_click(move |_| {
                                        s_cl.controller.borrow_mut().close_document(idx);
                                        s_cl.refresh();
                                    })
                                    .child(text_block().text("×").font_size(11.0)),
                            ),
                    );
                left = left.child(tab_chip);
            }

            let s_new = Rc::clone(&s_dyn);
            let s_smp = Rc::clone(&s_dyn);
            left = left
                .child(chrome_btn("+ New", move || {
                    s_new.controller.borrow_mut().new_blank_document();
                    s_new.refresh();
                }))
                .child(chrome_btn("Samples…", move || {
                    s_smp.modal.set(StudioModal::SamplePicker);
                }));

            let s_ws_dlg = Rc::clone(&s_dyn);
            let s_pal = Rc::clone(&s_dyn);
            let s_dock = Rc::clone(&s_dyn);
            let s_clean = Rc::clone(&s_dyn);
            let dock_label = match dock_side {
                PaletteDockSide::Right => "Dock: Right",
                PaletteDockSide::Left => "Dock: Left",
                PaletteDockSide::Dual => "Dock: Dual",
            };
            let right = stack_panel()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(4.0)
                .child(chrome_btn("UI Workspaces…", move || {
                    let json = s_ws_dlg.controller.borrow().export_ui_workspaces_json();
                    s_ws_dlg.transfer_json_input.set(json);
                    s_ws_dlg.modal.set(StudioModal::WorkspaceTransfer);
                }))
                .child(chrome_btn(
                    if palette_open { "Palettes: On" } else { "Palettes: Off" },
                    move || {
                        let mut ctrl = s_pal.controller.borrow_mut();
                        ctrl.palette_open = !ctrl.palette_open;
                        drop(ctrl);
                        s_pal.refresh();
                    },
                ))
                .child(chrome_btn(dock_label, move || {
                    s_dock.controller.borrow_mut().toggle_palette_dock();
                    s_dock.refresh();
                }))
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

pub fn chrome_btn(label: &str, on_press: impl Fn() + 'static) -> El<ferroui_controls::Button> {
    button()
        .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
        .background(Some(brush_bg_card()))
        .foreground(Some(brush_text_primary()))
        .on_click(move |_| on_press())
        .child(text_block().text(label.to_string()).font_size(11.0))
}

pub fn accent_btn(label: &str, on_press: impl Fn() + 'static) -> El<ferroui_controls::Button> {
    button()
        .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
        .background(Some(brush_accent()))
        .foreground(Some(brush_text_primary()))
        .on_click(move |_| on_press())
        .child(text_block().text(label.to_string()).font_size(11.0))
}

pub fn muted_header(text: &str) -> El<ferroui_controls::TextBlock> {
    text_block()
        .text(text.to_string())
        .font_size(11.0)
        .foreground(Some(brush_text_accent()))
}
