//! Built-in FerroUI `TreeDataGrid` and `ColorPicker` builders & Fluent WinUI 3 dark graphite
//! theming for `netdxf-ferroui-studio`.
//!
//! Provides virtualized, sortable, column-resizable `FlatTreeDataGridSource` and
//! `HierarchicalTreeDataGridSource` tables for all CAD Studio palettes:
//! - Layer Properties Manager (On/Freeze/Lock/Plot checkboxes, Color swatches, Linetype, Lwt, Transp)
//! - Inline-Editable Grouped Properties Inspector (`General`, `Geometry`, `Text`, `Pattern`, `Block / Dim`, `Misc`)
//! - Virtualized Drawing Explorer (`Layer -> Entity Type -> Entity` + `Document Resources`)
//! - Hierarchical Blocks & Attributes (`Block -> ATTDEF`)
//! - Sortable Health & Diagnostics, Topology Graph, References, Module Schedules, Edit Previews,
//!   Workflows, Render Diagnostics, and Agent MCP/Efficiency tables.

use ferroui_base::collections::FerroList;
use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_base::media::Color;
use ferroui_base::metadata::from_markup_value;
use ferroui_base::styling::{IStyle, Selectors, Setter, Style};
use ferroui_base::utilities::UriRef;
use ferroui_base::{BoxedValue, CornerRadius, Ref, Thickness};
use ferroui_cad_controls::theme;
use ferroui_controls::primitives::TemplatedControl;
use ferroui_controls::templates::FuncDataTemplate;
use ferroui_controls::{Application, Border, Control, GridLength, GridUnitType, TextBlock};
use ferroui_controls_color_picker::{
    ColorChangedEventArgs, ColorSpectrumShape, FluentColorPalette, IColorPalette,
};
use ferroui_controls_treedatagrid::primitives::{TreeDataGridColumnHeader, TreeDataGridRow};
use ferroui_controls_treedatagrid::{
    HierarchicalTreeDataGridSourceExtensions, TreeDataGridSelectionMode,
    TreeDataGridSourceExtensions, TreeDataGridSourceRef,
};
use ferroui_markup_xaml::FerroXamlLoader;
use ferroui_treedatagrid_core::{
    Accessor, FlatTreeDataGridSource, HierarchicalTreeDataGridSource, Models,
};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn load_compiled_style_safe(uri: &str) -> Option<Rc<dyn IStyle>> {
    let parsed = UriRef::parse(uri).ok()?;
    let loaded = FerroXamlLoader::load(&parsed, None).ok()?;
    from_markup_value::<Rc<dyn IStyle>>(&Some(loaded))
}

/// Registers `TreeDataGrid` & `ColorPicker` XAML types, loads their `Fluent.xaml` dark themes,
/// and applies Fluent WinUI 3 dark graphite surface & hover overrides.
pub fn install_treedatagrid_and_colorpicker_themes(app: &Ref<Application>) {
    ferroui_controls_treedatagrid::register_types();
    ferroui_controls_color_picker::register_types();

    if let Some(style) =
        load_compiled_style_safe("ferres://FerroUI.Controls.TreeDataGrid/Themes/Fluent.xaml")
            .or_else(|| {
                load_compiled_style_safe(
                    "ferres://FerroUI.Controls.TreeDataGrid/Themes/Generic.xaml",
                )
            })
    {
        app.styles().add(style);
    }

    if let Some(style) = load_compiled_style_safe(
        "ferres://FerroUI.Controls.ColorPicker/Themes/Fluent/Fluent.xaml",
    ) {
        app.styles().add(style);
    }

    // Fluent WinUI 3 dark graphite grid line, header, and hover accents over TreeDataGrid
    let res = app.resources();
    let set_brush = |key: &str, rgb: u32| {
        let b = theme::brush_rgb(rgb);
        res.set(key.to_string(), Some(Rc::new(b) as BoxedValue));
    };
    set_brush("TreeDataGridGridLinesBrush", 0x2F3742);
    set_brush("TreeDataGridSelectedCellBackgroundBrush", theme::COLOR_SELECTED_ROW);
    set_brush("TreeDataGridHeaderBackgroundPointerOverBrush", theme::COLOR_HOVER_BG);
    set_brush("TreeDataGridHeaderBackgroundPressedBrush", theme::COLOR_PRESSED_BG);
    set_brush("TreeDataGridHeaderBorderBrushPointerOverBrush", theme::COLOR_BORDER_DOCK);
    set_brush("TreeDataGridHeaderBorderBrushPressedBrush", theme::COLOR_ACCENT);
    set_brush("TreeDataGridHeaderForegroundPointerOverBrush", theme::COLOR_TEXT_BRIGHT);
    set_brush("TreeDataGridHeaderForegroundPressedBrush", 0xFFFFFF);

    // Crisp dark graphite column headers + Fluent hover/selected row accents
    let col_hdr = Style::with_selector(Selectors::of_type::<TreeDataGridColumnHeader>());
    col_hdr.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(0x272E38)),
    ));
    col_hdr.setters().add(Setter::new(
        TemplatedControl::foreground_property(),
        Some(theme::brush_rgb(theme::COLOR_TEXT_MUTED)),
    ));
    col_hdr.setters().add(Setter::new(
        TemplatedControl::border_brush_property(),
        Some(theme::brush_rgb(0x36404F)),
    ));
    col_hdr.setters().add(Setter::new(
        TemplatedControl::border_thickness_property(),
        Thickness::new(0.0, 0.0, 0.0, 1.0),
    ));
    app.styles().add(col_hdr);

    // Subtle Fluent row hover & selected highlights on TreeDataGridRow
    let row_hover = Style::with_selector(Selectors::of_type::<TreeDataGridRow>().class(":pointerover"));
    row_hover.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_argb(0x38, theme::COLOR_ACCENT)),
    ));
    app.styles().add(row_hover);

    let row_sel = Style::with_selector(Selectors::of_type::<TreeDataGridRow>().class(":selected"));
    row_sel.setters().add(Setter::new(
        TemplatedControl::background_property(),
        Some(theme::brush_rgb(theme::COLOR_SELECTED_ROW)),
    ));
    app.styles().add(row_sel);
}

#[inline]
fn hdr(label: &str) -> Option<BoxedValue> {
    Some(Rc::new(label.to_string()) as BoxedValue)
}

#[inline]
fn rgb_from_argb(argb: u32) -> u32 {
    argb & 0x00FF_FFFF
}

/// Compact built-in FerroUI `ColorPicker` button styled for Fluent WinUI 3 dark CAD panels.
pub fn cad_color_picker(
    initial_argb: u32,
    on_change: impl Fn(u8, u8, u8) + 'static,
) -> Element {
    let on_change = Rc::new(on_change);
    let r = ((initial_argb >> 16) & 0xFF) as u8;
    let g = ((initial_argb >> 8) & 0xFF) as u8;
    let b = (initial_argb & 0xFF) as u8;
    color_picker()
        .color(Color::from_rgb(r, g, b))
        .is_alpha_enabled(false)
        .is_alpha_visible(false)
        .color_spectrum_shape(ColorSpectrumShape::Box)
        .palette(Some(Rc::new(FluentColorPalette) as Rc<dyn IColorPalette>))
        .height(24.0)
        .with(move |cp| {
            let cb = Rc::clone(&on_change);
            let _ = cp.color_changed(move |e: &ColorChangedEventArgs| {
                let c = e.new_color();
                cb(c.r, c.g, c.b);
            });
        })
        .into()
}

// =============================================================================
// 1. Layer Properties Manager TreeDataGrid
// =============================================================================

#[derive(PartialEq)]
pub struct LayerGridRow {
    pub name: String,
    pub status: String,
    pub on: Cell<bool>,
    pub frozen: Cell<bool>,
    pub locked: Cell<bool>,
    pub plot: Cell<bool>,
    pub color_argb: u32,
    pub color_label: String,
    pub linetype: String,
    pub lineweight: String,
    pub transparency_text: String,
    pub entity_count: i64,
}

pub fn build_layers_treedatagrid(
    rows: Vec<Rc<LayerGridRow>>,
    on_select: Rc<dyn Fn(String)>,
    on_toggle_flag: Rc<dyn Fn(String, &'static str)>,
) -> Element {
    let list = FerroList::new();
    for row in rows {
        list.add(row);
    }

    let swatch_tpl = FuncDataTemplate::for_type::<LayerGridRow>(
        |row, _| {
            let b = Border::new();
            b.set_width(14.0);
            b.set_height(14.0);
            b.set_corner_radius(CornerRadius::uniform(3.0));
            b.set_margin(Thickness::new(4.0, 2.0, 4.0, 2.0));
            b.set_background(Some(theme::brush_rgb(rgb_from_argb(row.color_argb))));
            b.set_border_brush(Some(theme::brush_rgb(theme::COLOR_BORDER_DOCK)));
            b.set_border_thickness(Thickness::uniform(1.0));
            Some(b.upcast::<Control>())
        },
        false,
    );

    let on_t1 = Rc::clone(&on_toggle_flag);
    let on_t2 = Rc::clone(&on_toggle_flag);
    let on_t3 = Rc::clone(&on_toggle_flag);
    let on_t4 = Rc::clone(&on_toggle_flag);

    let source = FlatTreeDataGridSource::new(Rc::new(list) as Models<LayerGridRow>)
        .with_text_column(
            hdr(""),
            Accessor::member("Status", |r: &Rc<LayerGridRow>| r.status.clone()),
            |o| {
                o.width = GridLength::from_pixels(20.0);
                o.can_user_resize = Some(false);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("Name"),
            Accessor::member("Name", |r: &Rc<LayerGridRow>| r.name.clone()),
            |o| {
                o.width = GridLength::from_pixels(92.0);
                o.min_width = GridLength::from_pixels(68.0);
                o.is_read_only = true;
            },
        )
        .with_check_box_column(
            hdr("On"),
            Accessor::member("On", |r: &Rc<LayerGridRow>| r.on.get()).with_setter(
                move |r: &Rc<LayerGridRow>, v: bool| {
                    if r.on.get() != v {
                        r.on.set(v);
                        on_t1(r.name.clone(), "IsVisible");
                    }
                },
            ),
            |o| {
                o.width = GridLength::from_pixels(28.0);
                o.can_user_resize = Some(false);
            },
        )
        .with_check_box_column(
            hdr("Frz"),
            Accessor::member("Frozen", |r: &Rc<LayerGridRow>| r.frozen.get()).with_setter(
                move |r: &Rc<LayerGridRow>, v: bool| {
                    if r.frozen.get() != v {
                        r.frozen.set(v);
                        on_t2(r.name.clone(), "IsFrozen");
                    }
                },
            ),
            |o| {
                o.width = GridLength::from_pixels(32.0);
                o.can_user_resize = Some(false);
            },
        )
        .with_check_box_column(
            hdr("Lck"),
            Accessor::member("Locked", |r: &Rc<LayerGridRow>| r.locked.get()).with_setter(
                move |r: &Rc<LayerGridRow>, v: bool| {
                    if r.locked.get() != v {
                        r.locked.set(v);
                        on_t3(r.name.clone(), "IsLocked");
                    }
                },
            ),
            |o| {
                o.width = GridLength::from_pixels(34.0);
                o.can_user_resize = Some(false);
            },
        )
        .with_template_column(hdr("Clr"), swatch_tpl, None, |o| {
            o.width = GridLength::from_pixels(26.0);
            o.can_user_resize = Some(false);
        })
        .with_text_column(
            hdr("Linetype"),
            Accessor::member("Linetype", |r: &Rc<LayerGridRow>| r.linetype.clone()),
            |o| {
                o.width = GridLength::from_pixels(82.0);
                o.min_width = GridLength::from_pixels(72.0);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("Lwt"),
            Accessor::member("Lineweight", |r: &Rc<LayerGridRow>| r.lineweight.clone()),
            |o| {
                o.width = GridLength::from_pixels(62.0);
                o.min_width = GridLength::from_pixels(54.0);
                o.is_read_only = true;
            },
        )
        .with_check_box_column(
            hdr("Plt"),
            Accessor::member("Plot", |r: &Rc<LayerGridRow>| r.plot.get()).with_setter(
                move |r: &Rc<LayerGridRow>, v: bool| {
                    if r.plot.get() != v {
                        r.plot.set(v);
                        on_t4(r.name.clone(), "Plot");
                    }
                },
            ),
            |o| {
                o.width = GridLength::from_pixels(32.0);
                o.can_user_resize = Some(false);
            },
        )
        .with_text_column(
            hdr("Tr"),
            Accessor::member("Transparency", |r: &Rc<LayerGridRow>| {
                r.transparency_text.clone()
            }),
            |o| {
                o.width = GridLength::from_pixels(36.0);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("#"),
            Accessor::member("Count", |r: &Rc<LayerGridRow>| r.entity_count),
            |o| {
                o.width = GridLength::from_pixels(32.0);
                o.is_read_only = true;
            },
        );

    if let Some(sel) = source.row_selection() {
        sel.base().set_single_select(true);
        sel.add_selection_changed(Rc::new(move |e| {
            if let Some(Some(row)) = e.selected_items().to_vec().first() {
                on_select(row.name.clone());
            }
        }));
    }

    tree_data_grid()
        .source(Some(TreeDataGridSourceRef::of(source)))
        .can_user_resize_columns(true)
        .can_user_sort_columns(true)
        .show_column_headers(true)
        .selection_mode(TreeDataGridSelectionMode::ROW)
        .font_size(11.0)
        .into()
}

// =============================================================================
// 2. Inline-Editable Grouped Hierarchical Properties Inspector TreeDataGrid
// =============================================================================

#[allow(dead_code)]
#[derive(PartialEq)]
pub struct PropTreeNode {
    pub label: String,
    pub value: RefCell<String>,
    pub writable: bool,
    pub is_category: bool,
    pub children: Vec<Rc<PropTreeNode>>,
}

#[allow(dead_code)]
pub fn build_properties_treedatagrid(
    roots: Vec<Rc<PropTreeNode>>,
    on_select: Rc<dyn Fn(String, String, bool)>,
    on_commit_edit: Rc<dyn Fn(String, String)>,
) -> Element {
    let source = HierarchicalTreeDataGridSource::new(Rc::new(roots) as Models<PropTreeNode>)
        .with_hierarchical_expander_text_column(
            hdr("Property"),
            Accessor::member("Label", |n: &Rc<PropTreeNode>| n.label.clone()),
            |n: &Rc<PropTreeNode>| {
                if n.children.is_empty() {
                    None
                } else {
                    Some(Rc::new(n.children.clone()) as Models<PropTreeNode>)
                }
            },
            |o| {
                o.width = GridLength::new(1.3, GridUnitType::Star);
                o.has_children = Some(Accessor::member("HasChildren", |n: &Rc<PropTreeNode>| {
                    !n.children.is_empty()
                }));
            },
        )
        .with_text_column(
            hdr("Value (F2 / Dbl-Click)"),
            Accessor::member("Value", |n: &Rc<PropTreeNode>| n.value.borrow().clone())
                .with_setter(move |n: &Rc<PropTreeNode>, next: String| {
                    if !n.is_category && n.writable && *n.value.borrow() != next {
                        *n.value.borrow_mut() = next.clone();
                        on_commit_edit(n.label.clone(), next);
                    }
                }),
            |o| {
                o.width = GridLength::new(1.5, GridUnitType::Star);
                o.is_read_only = false;
            },
        );
    source.expand_all();

    if let Some(sel) = source.row_selection() {
        sel.base().set_single_select(true);
        sel.add_selection_changed(Rc::new(move |e| {
            if let Some(Some(node)) = e.selected_items().to_vec().first()
                && !node.is_category
            {
                on_select(
                    node.label.clone(),
                    node.value.borrow().clone(),
                    node.writable,
                );
            }
        }));
    }

    tree_data_grid()
        .source(Some(TreeDataGridSourceRef::of(source)))
        .can_user_resize_columns(true)
        .can_user_sort_columns(false)
        .show_column_headers(true)
        .selection_mode(TreeDataGridSelectionMode::ROW)
        .font_size(11.0)
        .into()
}

// =============================================================================
// 3. Virtualized Hierarchical Drawing Explorer TreeDataGrid
// =============================================================================

#[derive(PartialEq)]
pub struct ExplorerTreeNode {
    pub name: String,
    pub kind: String,
    pub summary: String,
    pub entity_id: Option<String>,
    pub color_argb: Option<u32>,
    pub children: Vec<Rc<ExplorerTreeNode>>,
}

pub fn build_explorer_treedatagrid(
    roots: Vec<Rc<ExplorerTreeNode>>,
    expand_initially: bool,
    on_select_entity: Rc<dyn Fn(String)>,
) -> Element {
    let swatch_tpl = FuncDataTemplate::for_type::<ExplorerTreeNode>(
        |node, _| {
            let b = Border::new();
            b.set_width(12.0);
            b.set_height(12.0);
            b.set_corner_radius(CornerRadius::uniform(2.0));
            b.set_margin(Thickness::new(4.0, 2.0, 4.0, 2.0));
            if let Some(argb) = node.color_argb {
                b.set_background(Some(theme::brush_rgb(rgb_from_argb(argb))));
                b.set_border_brush(Some(theme::brush_rgb(0x475569)));
                b.set_border_thickness(Thickness::uniform(1.0));
            }
            Some(b.upcast::<Control>())
        },
        false,
    );

    let source = HierarchicalTreeDataGridSource::new(Rc::new(roots) as Models<ExplorerTreeNode>)
        .with_hierarchical_expander_text_column(
            hdr("Object / Group"),
            Accessor::member("Name", |n: &Rc<ExplorerTreeNode>| n.name.clone()),
            |n: &Rc<ExplorerTreeNode>| {
                if n.children.is_empty() {
                    None
                } else {
                    Some(Rc::new(n.children.clone()) as Models<ExplorerTreeNode>)
                }
            },
            |o| {
                o.width = GridLength::new(1.8, GridUnitType::Star);
                o.has_children = Some(Accessor::member(
                    "HasChildren",
                    |n: &Rc<ExplorerTreeNode>| !n.children.is_empty(),
                ));
            },
        )
        .with_template_column(hdr("Clr"), swatch_tpl, None, |o| {
            o.width = GridLength::from_pixels(26.0);
            o.can_user_resize = Some(false);
        })
        .with_text_column(
            hdr("Type"),
            Accessor::member("Kind", |n: &Rc<ExplorerTreeNode>| n.kind.clone()),
            |o| {
                o.width = GridLength::from_pixels(72.0);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("Summary"),
            Accessor::member("Summary", |n: &Rc<ExplorerTreeNode>| n.summary.clone()),
            |o| {
                o.width = GridLength::new(1.2, GridUnitType::Star);
                o.is_read_only = true;
            },
        );

    if expand_initially {
        source.expand_all();
    }

    if let Some(sel) = source.row_selection() {
        sel.base().set_single_select(true);
        sel.add_selection_changed(Rc::new(move |e| {
            if let Some(Some(node)) = e.selected_items().to_vec().first()
                && let Some(ref eid) = node.entity_id
            {
                on_select_entity(eid.clone());
            }
        }));
    }

    tree_data_grid()
        .source(Some(TreeDataGridSourceRef::of(source)))
        .can_user_resize_columns(true)
        .can_user_sort_columns(true)
        .show_column_headers(true)
        .selection_mode(TreeDataGridSelectionMode::ROW)
        .font_size(11.0)
        .into()
}

// =============================================================================
// 4. Sortable Health & Diagnostics TreeDataGrid
// =============================================================================

#[derive(PartialEq)]
pub struct HealthGridRow {
    pub original_index: usize,
    pub severity: String,
    pub code: String,
    pub message: String,
    pub target: String,
}

pub fn build_health_treedatagrid(
    rows: Vec<Rc<HealthGridRow>>,
    on_locate: Rc<dyn Fn(usize)>,
) -> Element {
    let sev_tpl = FuncDataTemplate::for_type::<HealthGridRow>(
        |row, _| {
            let (bg, fg) = match row.severity.as_str() {
                "Error" => (0x4D1F25, 0xFCA5A5),
                "Warning" => (0x4D3816, 0xFCD34D),
                _ => (0x1B364C, 0x7DD3FC),
            };
            let b = Border::new();
            b.set_background(Some(theme::brush_rgb(bg)));
            b.set_corner_radius(CornerRadius::uniform(3.0));
            b.set_padding(Thickness::new(6.0, 2.0, 6.0, 2.0));
            b.set_margin(Thickness::new(4.0, 0.0, 2.0, 0.0));
            b.set_horizontal_alignment(HorizontalAlignment::Left);
            b.set_vertical_alignment(VerticalAlignment::Center);
            let tb = TextBlock::new();
            tb.set_text(Some(row.severity.as_str()));
            tb.set_font_size(10.0);
            tb.set_horizontal_alignment(HorizontalAlignment::Center);
            tb.set_vertical_alignment(VerticalAlignment::Center);
            tb.set_foreground(Some(theme::brush_rgb(fg)));
            b.set_child(Some(tb.upcast()));
            Some(b.upcast::<Control>())
        },
        false,
    );

    let source = FlatTreeDataGridSource::new(Rc::new(rows) as Models<HealthGridRow>)
        .with_template_column(hdr("Sev"), sev_tpl, None, |o| {
            o.width = GridLength::from_pixels(62.0);
            o.can_user_resize = Some(false);
        })
        .with_text_column(
            hdr("Code"),
            Accessor::member("Code", |r: &Rc<HealthGridRow>| r.code.clone()),
            |o| {
                o.width = GridLength::from_pixels(68.0);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("Message"),
            Accessor::member("Message", |r: &Rc<HealthGridRow>| r.message.clone()),
            |o| {
                o.width = GridLength::new(2.5, GridUnitType::Star);
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr("Target"),
            Accessor::member("Target", |r: &Rc<HealthGridRow>| r.target.clone()),
            |o| {
                o.width = GridLength::from_pixels(64.0);
                o.is_read_only = true;
            },
        );

    if let Some(sel) = source.row_selection() {
        sel.base().set_single_select(true);
        sel.add_selection_changed(Rc::new(move |e| {
            if let Some(Some(row)) = e.selected_items().to_vec().first() {
                on_locate(row.original_index);
            }
        }));
    }

    tree_data_grid()
        .source(Some(TreeDataGridSourceRef::of(source)))
        .can_user_resize_columns(true)
        .can_user_sort_columns(true)
        .show_column_headers(true)
        .selection_mode(TreeDataGridSelectionMode::ROW)
        .font_size(11.0)
        .into()
}

// =============================================================================
// 5. Generic Sortable 3-Column & 4-Column Data Table TreeDataGrid
//    (Replaces raw JSON dumps across Graph, References, Modules, Blocks,
//     Edit Previews, Workflows, Render Diagnostics, and Agent MCP Tools)
// =============================================================================

#[derive(PartialEq)]
pub struct TableRow3 {
    pub key: String,
    pub col1: String,
    pub col2: String,
    pub col3: String,
}

pub fn build_table3_treedatagrid(
    headers: (&str, &str, &str),
    widths: (GridLength, GridLength, GridLength),
    rows: Vec<Rc<TableRow3>>,
    on_select: Option<Rc<dyn Fn(String)>>,
) -> Element {
    let source = FlatTreeDataGridSource::new(Rc::new(rows) as Models<TableRow3>)
        .with_text_column(
            hdr(headers.0),
            Accessor::member("C1", |r: &Rc<TableRow3>| r.col1.clone()),
            |o| {
                o.width = widths.0;
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr(headers.1),
            Accessor::member("C2", |r: &Rc<TableRow3>| r.col2.clone()),
            |o| {
                o.width = widths.1;
                o.is_read_only = true;
            },
        )
        .with_text_column(
            hdr(headers.2),
            Accessor::member("C3", |r: &Rc<TableRow3>| r.col3.clone()),
            |o| {
                o.width = widths.2;
                o.is_read_only = true;
            },
        );

    if let (Some(sel), Some(cb)) = (source.row_selection(), on_select) {
        sel.base().set_single_select(true);
        sel.add_selection_changed(Rc::new(move |e| {
            if let Some(Some(row)) = e.selected_items().to_vec().first() {
                cb(row.key.clone());
            }
        }));
    }

    tree_data_grid()
        .source(Some(TreeDataGridSourceRef::of(source)))
        .can_user_resize_columns(true)
        .can_user_sort_columns(true)
        .show_column_headers(true)
        .selection_mode(TreeDataGridSelectionMode::ROW)
        .font_size(11.0)
        .into()
}

/// Flattens an arbitrary `serde_json::Value` into clean human-readable `(section, field, value)`
/// rows so palettes never dump raw JSON blobs into a `TextBlock`.
pub fn flatten_json_to_table_rows(val: &serde_json::Value, max_rows: usize) -> Vec<Rc<TableRow3>> {
    let mut out = Vec::new();
    fn visit(
        prefix: &str,
        v: &serde_json::Value,
        out: &mut Vec<Rc<TableRow3>>,
        max_rows: usize,
    ) {
        if out.len() >= max_rows {
            return;
        }
        match v {
            serde_json::Value::Object(map) => {
                for (k, child) in map {
                    if out.len() >= max_rows {
                        break;
                    }
                    match child {
                        serde_json::Value::Object(inner) if !inner.is_empty() => {
                            let next = if prefix.is_empty() {
                                k.clone()
                            } else {
                                format!("{prefix}.{k}")
                            };
                            visit(&next, child, out, max_rows);
                        }
                        serde_json::Value::Array(arr) => {
                            let sec = if prefix.is_empty() {
                                k.clone()
                            } else {
                                format!("{prefix}.{k}")
                            };
                            if arr.is_empty() {
                                out.push(Rc::new(TableRow3 {
                                    key: sec.clone(),
                                    col1: sec,
                                    col2: "count".into(),
                                    col3: "0".into(),
                                }));
                            } else {
                                for (i, item) in arr.iter().take(64).enumerate() {
                                    if out.len() >= max_rows {
                                        break;
                                    }
                                    match item {
                                        serde_json::Value::Object(obj) => {
                                            let id = obj
                                                .get("id")
                                                .or_else(|| obj.get("name"))
                                                .or_else(|| obj.get("tag"))
                                                .or_else(|| obj.get("code"))
                                                .or_else(|| obj.get("entity"))
                                                .and_then(|x| x.as_str())
                                                .map(ToString::to_string)
                                                .unwrap_or_else(|| format!("#{i}"));
                                            let summary: Vec<String> = obj
                                                .iter()
                                                .filter(|(ok, _)| {
                                                    !matches!(
                                                        ok.as_str(),
                                                        "id" | "name" | "tag" | "code" | "entity"
                                                    )
                                                })
                                                .take(4)
                                                .map(|(ok, ov)| {
                                                    format!("{ok}={}", compact_json_val(ov))
                                                })
                                                .collect();
                                            out.push(Rc::new(TableRow3 {
                                                key: id.clone(),
                                                col1: sec.clone(),
                                                col2: id,
                                                col3: summary.join(" · "),
                                            }));
                                        }
                                        _ => {
                                            let s = compact_json_val(item);
                                            out.push(Rc::new(TableRow3 {
                                                key: s.clone(),
                                                col1: sec.clone(),
                                                col2: format!("#{i}"),
                                                col3: s,
                                            }));
                                        }
                                    }
                                }
                            }
                        }
                        _ => {
                            let sec = if prefix.is_empty() {
                                "Summary".to_string()
                            } else {
                                prefix.to_string()
                            };
                            out.push(Rc::new(TableRow3 {
                                key: k.clone(),
                                col1: sec,
                                col2: k.clone(),
                                col3: compact_json_val(child),
                            }));
                        }
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for (i, item) in arr.iter().take(max_rows).enumerate() {
                    let s = compact_json_val(item);
                    out.push(Rc::new(TableRow3 {
                        key: s.clone(),
                        col1: prefix.to_string(),
                        col2: format!("#{i}"),
                        col3: s,
                    }));
                }
            }
            other => {
                let s = compact_json_val(other);
                out.push(Rc::new(TableRow3 {
                    key: s.clone(),
                    col1: "Info".into(),
                    col2: prefix.to_string(),
                    col3: s,
                }));
            }
        }
    }
    visit("", val, &mut out, max_rows);
    out
}

fn compact_json_val(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "—".into(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if (f.fract()).abs() < 1e-9 && f.abs() < 1e12 {
                    format!("{}", f as i64)
                } else {
                    format!("{f:.3}")
                }
            } else {
                n.to_string()
            }
        }
        serde_json::Value::String(s) => s.chars().take(72).collect(),
        serde_json::Value::Array(a) => format!("[{} items]", a.len()),
        serde_json::Value::Object(m) => format!("{{{} fields}}", m.len()),
    }
}
