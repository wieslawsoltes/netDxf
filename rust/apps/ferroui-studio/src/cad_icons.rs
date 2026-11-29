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
    let path = cad_icon_path(name);
    let color = format!("#{:06X}", icon_tone_color(name));
    let icon = RibbonIcon::stroke_with_options(
        Some(path.into()),
        1.55,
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

// Verbatim Shadow Studio icon keys matching `cad/ui.mjs:17-56`
pub const SELECT: &str = "fit";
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
pub const ARRAY: &str = "ARRAY";
pub const JOIN_CMD: &str = "JOIN";
pub const EXPLODE: &str = "EXPLODE";
pub const ERASE: &str = "ERASE";
pub const TEXT: &str = "TEXT";
pub const MTEXT: &str = "MTEXT";
pub const DIMENSION: &str = "DIMLINEAR";
pub const MEASURE: &str = "DIST";
pub const LAYERS: &str = "layers";
pub const ISOLATE: &str = "layer-isolate";
pub const BLOCK: &str = "BLOCK";
pub const BLOCK_EDIT: &str = "block-edit";
pub const CLOSE_EDITOR: &str = "block-close";
pub const INSERT: &str = "INSERT";
pub const SYMBOLS: &str = "blocks";
pub const PROPERTIES: &str = "properties";
pub const GRAPH: &str = "graph";
pub const HEALTH: &str = "diagnostics";
pub const MODULES: &str = "blocks";
pub const WORKSPACES: &str = "workspaces";
pub const AGENTS: &str = "agent";
pub const NEW_DOC: &str = "new";
pub const OPEN_DOC: &str = "open";
pub const SAVE_DOC: &str = "save";
pub const EXPORT: &str = "output";
pub const UNDO: &str = "undo";
pub const REDO: &str = "redo";
pub const PAN: &str = "pan";
pub const ZOOM_EXTENTS: &str = "fit";
pub const CLEAN_SCREEN: &str = "fit";
pub const PURGE: &str = "ERASE";
pub const SETTINGS: &str = "settings";
pub const HELP: &str = "help";
