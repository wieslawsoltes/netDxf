//! Authentic Shadow Studio CAD Ribbon iconography backed by `ferroui-cad-controls`.
//!
//! Maps every FerroRibbon command button directly to the exact verbatim 24x24 Shadow Studio
//! SVG paths and semantic tones (`#94CCEB` geometry, `#EDCF94` modify, `#C4B9EF` annotation,
//! `#A3D5BC` resource, `#C4D0DE` utility) via `RibbonIcon::stroke_with_options`.

use ferroribbon_core::model::{RibbonIcon, RibbonIconLayer};
use ferroui_base::BoxedValue;
use ferroui_cad_controls::icons::{cad_icon_path, icon_tone_color};
use std::rc::Rc;

pub fn icon_boxed(name: &str) -> Option<BoxedValue> {
    icon_boxed_with_stroke(name, 1.4)
}

pub fn icon_large_boxed(name: &str) -> Option<BoxedValue> {
    icon_boxed_with_stroke(name, 1.35)
}

fn icon_boxed_with_stroke(name: &str, stroke: f64) -> Option<BoxedValue> {
    let path = cad_icon_path(name);
    let color = format!("#{:06X}", icon_tone_color(name));
    let icon = RibbonIcon::stroke_with_options(
        Some(path.into()),
        stroke,
        24.0,
        Some(color.into()),
    );
    Some(Rc::new(icon) as BoxedValue)
}

/// Shadow Studio crimson "S" badge for the TitleBar Application Menu trigger (`#E63D47 -> #A61B2B`).
pub fn app_logo() -> Option<BoxedValue> {
    let bg = RibbonIconLayer::with_options(
        Some("M5,3 H27 A3,3 0 0 1 30,6 V26 A3,3 0 0 1 27,29 H5 A3,3 0 0 1 2,26 V6 A3,3 0 0 1 5,3 Z".into()),
        0.0,
        Some("#C62434".into()),
        1.0,
    );
    let s_glyph = RibbonIconLayer::with_options(
        Some("M21,10 C15,8 10,11 11,15 C12,18 21,16 21,21 C21,25 14,25 10,22".into()),
        2.8,
        Some("#FFFFFF".into()),
        1.0,
    );
    let icon = RibbonIcon::layers_from_items(32.0, &[bg, s_glyph]);
    Some(Rc::new(icon) as BoxedValue)
}

// Verbatim Shadow Studio icon keys matching `cad/ui.mjs:17-56` + dedicated CAD command icons
pub const SELECT: &str = "SELECT";
pub const LINE: &str = "LINE";
pub const POLYLINE: &str = "PLINE";
pub const CIRCLE: &str = "CIRCLE";
pub const ARC: &str = "ARC";
pub const RECTANGLE: &str = "RECTANG";
pub const POLYGON: &str = "POLYGON";
pub const ELLIPSE: &str = "ELLIPSE";
pub const SPLINE: &str = "SPLINE";
pub const POINT: &str = "POINT";
pub const HATCH: &str = "HATCH";
pub const HATCH_POLY: &str = "HATCHPOLY";
pub const MOVE: &str = "MOVE";
pub const COPY: &str = "COPY";
pub const ROTATE: &str = "ROTATE";
pub const SCALE: &str = "SCALE";
pub const MIRROR: &str = "MIRROR";
pub const OFFSET: &str = "OFFSET";
pub const STRETCH: &str = "STRETCH";
pub const TRIM: &str = "TRIM";
pub const EXTEND: &str = "EXTEND";
pub const FILLET: &str = "FILLET";
pub const CHAMFER: &str = "CHAMFER";
pub const BREAK_CMD: &str = "BREAK";
pub const BREAK_AT_POINT: &str = "BREAKATPOINT";
pub const ARRAY: &str = "ARRAY";
pub const JOIN_CMD: &str = "JOIN";
pub const EXPLODE: &str = "EXPLODE";
pub const ERASE: &str = "ERASE";
pub const TEXT: &str = "TEXT";
pub const MTEXT: &str = "MTEXT";
pub const TEXT_UP: &str = "text-up";
pub const TEXT_DOWN: &str = "text-down";
pub const ANNO_SCALE: &str = "anno-scale";
pub const DIMENSION: &str = "DIMLINEAR";
pub const DIM_ALIGNED: &str = "DIMALIGNED";
pub const DIM_ANGULAR: &str = "DIMANGULAR";
pub const DIM_RADIUS: &str = "DIMRADIUS";
pub const DIM_DIAMETER: &str = "DIMDIAMETER";
pub const MEASURE: &str = "DIST";
pub const AREA: &str = "AREA";
pub const LAYERS: &str = "layers";
pub const ISOLATE: &str = "layer-isolate";
pub const UNISOLATE: &str = "layer-unisolate";
pub const LAYER_FILTERS: &str = "layer-filters";
pub const LAYER_STATES: &str = "layer-states";
pub const MATCH_PROP: &str = "match-prop";
pub const UNITS: &str = "units";
pub const HATCH_ANSI31: &str = "hatch-ansi31";
pub const HATCH_SOLID: &str = "hatch-solid";
pub const HATCH_ANSI37: &str = "hatch-ansi37";
pub const HATCH_CROSS: &str = "hatch-cross";
pub const HATCH_DOTS: &str = "hatch-dots";
pub const HATCH_DASH: &str = "hatch-dash";
pub const HATCH_LINE: &str = "hatch-line";
pub const HATCH_NET: &str = "hatch-net";
pub const HATCH_BRICK: &str = "hatch-brick";
pub const BLOCK: &str = "BLOCK";
pub const BLOCK_EDIT: &str = "block-edit";
pub const CLOSE_EDITOR: &str = "block-close";
pub const INSERT: &str = "INSERT";
pub const SYMBOLS: &str = "blocks";
pub const SYM_VALVE: &str = "sym-valve";
pub const SYM_PUMP: &str = "sym-pump";
pub const SYM_MOTOR: &str = "sym-motor";
pub const SYM_FLANGE: &str = "sym-flange";
pub const PROPERTIES: &str = "properties";
pub const GRAPH: &str = "graph";
pub const GRAPH_OVERLAY: &str = "graph-overlay";
pub const GRAPH_COMPONENTS: &str = "graph-components";
pub const GRAPH_ORPHANS: &str = "graph-orphans";
pub const GRAPH_CYCLES: &str = "graph-cycles";
pub const GRAPH_BRIDGES: &str = "graph-bridges";
pub const DIFF_APPLY: &str = "diff-apply";
pub const HEALTH: &str = "diagnostics";
pub const MODULES: &str = "blocks";
pub const MOD_PID: &str = "mod-pid";
pub const MOD_ELEC: &str = "mod-elec";
pub const MOD_PIPE: &str = "mod-pipe";
pub const MOD_SCHEDULE: &str = "mod-schedule";
pub const MOD_VALIDATE: &str = "mod-validate";
pub const MOD_CONNECT: &str = "mod-connect";
pub const WORKSPACES: &str = "workspaces";
pub const AGENTS: &str = "agent";
pub const ATTACH_REF: &str = "attach-ref";
pub const MCP_CATALOG: &str = "mcp-catalog";
pub const PERM_READONLY: &str = "perm-readonly";
pub const PERM_APPROVE: &str = "perm-approve";
pub const PERM_FULL: &str = "perm-full";
pub const NEW_DOC: &str = "new";
pub const OPEN_DOC: &str = "open";
pub const SAVE_DOC: &str = "save";
pub const SAVE_ALL: &str = "save-all";
pub const EXPORT: &str = "output";
pub const EXPORT_PNG: &str = "export-png";
pub const EXPORT_CSV: &str = "export-csv";
pub const UNDO: &str = "undo";
pub const REDO: &str = "redo";
pub const PAN: &str = "pan";
pub const ZOOM_EXTENTS: &str = "fit";
pub const ZOOM_WINDOW: &str = "ZOOMWINDOW";
pub const ZOOM_IN: &str = "ZOOMIN";
pub const ZOOM_OUT: &str = "ZOOMOUT";
pub const REGEN: &str = "REGEN";
pub const UI_PROJECTION: &str = "ui-projection";
pub const UI_PALETTES: &str = "ui-palettes";
pub const UI_DOCK: &str = "ui-dock";
pub const UI_CMDLINE: &str = "ui-cmdline";
pub const UI_MENUBAR: &str = "ui-menubar";
pub const UI_TEXTWIN: &str = "ui-textwin";
pub const CLEAN_SCREEN: &str = "CLEAN";
pub const PURGE: &str = "PURGE";
pub const SETTINGS: &str = "settings";
pub const HELP: &str = "help";
