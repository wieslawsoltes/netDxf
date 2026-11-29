//! Crisp multi-color vector `RibbonIcon` assets for Shadow CAD Studio.
//! Uses `FerroRibbon`'s native `[viewbox=32;stroke=...;color=...]` path renderer.

use ferroribbon_core::model::{RibbonIcon, RibbonIconKind};
use ferroui_base::BoxedValue;
use std::rc::Rc;

pub fn icon_boxed(spec: &str) -> Option<BoxedValue> {
    let icon = RibbonIcon::new_with_options(
        RibbonIconKind::Path,
        Some(spec.into()),
        None,
        None,
        0.0,
    );
    Some(Rc::new(icon) as BoxedValue)
}

pub fn app_logo() -> Option<BoxedValue> {
    icon_boxed(
        "[viewbox=32;color=#2563EB]M7,3 H25 A4,4 0 0 1 29,7 V25 A4,4 0 0 1 25,29 H7 A4,4 0 0 1 3,25 V7 A4,4 0 0 1 7,3 Z|[stroke=2.6;color=#FFFFFF]M21,10 C15,8 10,11 11,15 C12,18 21,16 21,21 C21,25 14,25 10,22|[color=#F59E0B]M21,8 L24,8 L24,11 L21,11 Z M8,21 L11,21 L11,24 L8,24 Z",
    )
}

pub const NEW_DOC: &str = "[viewbox=32;stroke=1.8]M7,4 H19 L25,10 V28 H7 Z M19,4 V10 H25|[stroke=2.0;color=#3DA9F5]M16,14 V22 M12,18 H20";
pub const OPEN_DOC: &str = "[viewbox=32;stroke=1.8;color=#E8A33D]M4,8 H13 L16,11 H28 V26 H4 Z|[stroke=1.8]M4,13 H28";
pub const SAVE_DOC: &str = "[viewbox=32;stroke=1.8]M5,5 H23 L27,9 V27 H5 Z|[color=#3DA9F5]M9,5 H20 V13 H9 Z|[stroke=1.6;color=#E8A33D]M9,18 H23 V27 H9 Z";
pub const EXPORT: &str = "[viewbox=32;stroke=1.8]M5,6 H18 L24,12 V26 H5 Z|[stroke=2.0;color=#5CB85C]M15,17 H27 M22,12 L27,17 L22,22";
pub const UNDO: &str = "[viewbox=32;stroke=2.0;color=#3DA9F5]M11,10 L5,15 L11,20 M6,15 H20 A7,7 0 0 1 20,27 H14";
pub const REDO: &str = "[viewbox=32;stroke=2.0;color=#3DA9F5]M21,10 L27,15 L21,20 M26,15 H12 A7,7 0 0 0 12,27 H18";
pub const SELECT: &str = "[viewbox=32;stroke=1.8]M7,5 L24,16 L16,18 L13,26 Z|[color=#3DA9F5]M5.5,3.5 L8.5,3.5 L8.5,6.5 L5.5,6.5 Z";
pub const LINE: &str = "[viewbox=32;stroke=2.0]M5,26 L27,6|[color=#3DA9F5]M3.5,24.5 L6.5,24.5 L6.5,27.5 L3.5,27.5 Z M25.5,4.5 L28.5,4.5 L28.5,7.5 L25.5,7.5 Z";
pub const POLYLINE: &str = "[viewbox=32;stroke=2.0]M4,25 L12,10 L21,22 L28,7|[color=#3DA9F5]M2.5,23.5 L5.5,23.5 L5.5,26.5 L2.5,26.5 Z M10.5,8.5 L13.5,8.5 L13.5,11.5 L10.5,11.5 Z M19.5,20.5 L22.5,20.5 L22.5,23.5 L19.5,23.5 Z M26.5,5.5 L29.5,5.5 L29.5,8.5 L26.5,8.5 Z";
pub const RECTANGLE: &str = "[viewbox=32;stroke=1.8]M5,8 H27 V24 H5 Z|[color=#3DA9F5]M3.5,6.5 L6.5,6.5 L6.5,9.5 L3.5,9.5 Z M25.5,22.5 L28.5,22.5 L28.5,25.5 L25.5,25.5 Z";
pub const POLYGON: &str = "[viewbox=32;stroke=1.8]M16,4 L27,10.5 V21.5 L16,28 L5,21.5 V10.5 Z|[color=#E8A33D]M14.5,14.5 L17.5,14.5 L17.5,17.5 L14.5,17.5 Z";
pub const CIRCLE: &str = "[viewbox=32;stroke=1.8]M5,16 A11,11 0 1 1 27,16 A11,11 0 1 1 5,16 Z|[stroke=1.3;color=#E8A33D]M16,16 L23.8,8.2|[color=#3DA9F5]M14.5,14.5 L17.5,14.5 L17.5,17.5 L14.5,17.5 Z";
pub const ARC: &str = "[viewbox=32;stroke=1.8]M4.3,23.3 A12.5,12.5 0 1 1 27.7,23.3|[color=#3DA9F5]M2.8,21.8 L5.8,21.8 L5.8,24.8 L2.8,24.8 Z M14.5,5 L17.5,5 L17.5,8 L14.5,8 Z M26.2,21.8 L29.2,21.8 L29.2,24.8 L26.2,24.8 Z";
pub const ELLIPSE: &str = "[viewbox=32;stroke=1.8]M3,16 A13,8 0 1 1 29,16 A13,8 0 1 1 3,16 Z|[stroke=1.3;color=#E8A33D]M16,16 H29 M16,16 V8|[color=#3DA9F5]M14.5,14.5 L17.5,14.5 L17.5,17.5 L14.5,17.5 Z";
pub const SPLINE: &str = "[viewbox=32;stroke=2.0]M4,25 C8,6 24,26 28,7|[color=#3DA9F5]M2.5,23.5 L5.5,23.5 L5.5,26.5 L2.5,26.5 Z M14.5,14.5 L17.5,14.5 L17.5,17.5 L14.5,17.5 Z M26.5,5.5 L29.5,5.5 L29.5,8.5 L26.5,8.5 Z";
pub const POINT: &str = "[viewbox=32;stroke=1.8;color=#E8A33D]M16,6 V26 M6,16 H26|[color=#3DA9F5]M13,16 A3,3 0 1 1 19,16 A3,3 0 1 1 13,16 Z";
pub const HATCH: &str = "[viewbox=32;stroke=1.8]M5,5 H27 V27 H5 Z|[stroke=1.4;color=#E8A33D]M5,13 L13,5 M5,21 L21,5 M7,27 L27,7 M15,27 L27,15 M23,27 L27,23";
pub const TEXT: &str = "[viewbox=32;stroke=2.2]M7,7 H25 M16,7 V26 M11,26 H21|[color=#E8A33D]M5,5 H9 V9 H5 Z M23,5 H27 V9 H23 Z";
pub const MTEXT: &str = "[viewbox=32;stroke=2.0]M6,25 L14,6 L22,25 M9,19 H19|[stroke=1.6;color=#3DA9F5]M22,12 H29 M22,17 H29 M22,22 H27";
pub const DIMENSION: &str = "[viewbox=32;stroke=1.6]M6,26 V10 M26,26 V10|[stroke=1.8;color=#E8A33D]M6,14 H26 M10,11 L6,14 L10,17 M22,11 L26,14 L22,17";
pub const MOVE: &str = "[viewbox=32;stroke=1.8;color=#3DA9F5]M16,4 V28 M4,16 H28 M12,8 L16,4 L20,8 M12,24 L16,28 L20,24 M8,12 L4,16 L8,20 M24,12 L28,16 L24,20";
pub const COPY: &str = "[viewbox=32;stroke=1.8]M4,4 H16 V16 H4 Z|[stroke=1.8;color=#E8A33D]M16,16 H28 V28 H16 Z|[color=#3DA9F5]M14.5,14.5 L17.5,14.5 L17.5,17.5 L14.5,17.5 Z";
pub const STRETCH: &str = "[viewbox=32;stroke=1.8]M4,10 H16 V24 H4 Z|[stroke=1.8;color=#E8A33D]M16,10 H27 V24 H16|[stroke=1.8;color=#3DA9F5]M18,17 H26 M23,14 L26,17 L23,20";
pub const ROTATE: &str = "[viewbox=32;stroke=1.8]M6,22 H18 V10|[stroke=1.8;color=#E8A33D]M25,16 A9,9 0 1 0 16,25 M22,13 L25,16 L28,13";
pub const SCALE: &str = "[viewbox=32;stroke=1.8]M4,16 H16 V28 H4 Z|[stroke=1.8;color=#E8A33D]M4,4 H28 V28 H4 Z|[stroke=1.6;color=#3DA9F5]M16,16 L25,7 M20,7 H25 V12";
pub const MIRROR: &str = "[viewbox=32;stroke=1.8]M4,24 L12,8 V24 Z|[stroke=1.8;color=#E8A33D]M28,24 L20,8 V24 Z|[stroke=1.5;color=#3DA9F5]M16,4 V28";
pub const OFFSET: &str = "[viewbox=32;stroke=1.8]M4,22 A14,14 0 0 1 22,4|[stroke=1.8;color=#E8A33D]M10,28 A14,14 0 0 1 28,10|[stroke=1.5;color=#3DA9F5]M14,14 L20,20";
pub const TRIM: &str = "[viewbox=32;stroke=1.8]M4,24 L16,12|[stroke=1.8;color=#E05A5A]M16,12 L28,4|[stroke=2.0;color=#3DA9F5]M16,4 V28";
pub const EXTEND: &str = "[viewbox=32;stroke=1.8]M4,20 H16|[stroke=1.8;color=#5CB85C]M16,20 H26|[stroke=2.0;color=#3DA9F5]M26,4 V28";
pub const FILLET: &str = "[viewbox=32;stroke=1.8]M6,28 V16 M16,6 H28|[stroke=2.0;color=#E8A33D]M6,16 A10,10 0 0 1 16,6";
pub const CHAMFER: &str = "[viewbox=32;stroke=1.8]M6,28 V16 M16,6 H28|[stroke=2.0;color=#E8A33D]M6,16 L16,6";
pub const ARRAY: &str = "[viewbox=32;color=#E8A33D]M4,4 H10 V10 H4 Z|[stroke=1.6]M4,4 H10 V10 H4 Z M13,4 H19 V10 H13 Z M22,4 H28 V10 H22 Z M4,13 H10 V19 H4 Z M13,13 H19 V19 H13 Z M22,13 H28 V19 H22 Z M4,22 H10 V28 H4 Z M13,22 H19 V28 H13 Z M22,22 H28 V28 H22 Z";
pub const BREAK_CMD: &str = "[viewbox=32;stroke=1.8]M4,26 L12.5,18.8 M19.5,13.2 L28,6|[color=#E05A5A]M14,17 L18,15|[color=#3DA9F5]M11,17.3 H14 V20.3 H11 Z M18,11.7 H21 V14.7 H18 Z";
pub const JOIN_CMD: &str = "[viewbox=32;stroke=1.8]M4,16 H13 M19,16 H28|[stroke=2.0;color=#5CB85C]M13,16 H19|[color=#3DA9F5]M14.5,14.5 H17.5 V17.5 H14.5 Z";
pub const EXPLODE: &str = "[viewbox=32;stroke=1.8]M10,10 H22 V22 H10 Z|[stroke=1.8;color=#E8A33D]M4,4 L9,9 M28,4 L23,9 M4,28 L9,23 M28,28 L23,23";
pub const ERASE: &str = "[viewbox=32;stroke=1.8;color=#E05A5A]M6,22 L18,10 L26,18 L14,28 H8 Z|[stroke=1.8]M4,28 H28";
pub const LAYERS: &str = "[viewbox=32;stroke=1.8;color=#3DA9F5]M16,5 L28,11 L16,17 L4,11 Z|[stroke=1.8;color=#E8A33D]M4,17 L16,23 L28,17|[stroke=1.8]M4,22 L16,28 L28,22";
pub const ISOLATE: &str = "[viewbox=32;stroke=1.8;color=#E8A33D]M16,5 L28,11 L16,17 L4,11 Z|[stroke=1.4;opacity=0.45]M4,19 L16,25 L28,19";
pub const BLOCK: &str = "[viewbox=32;stroke=1.8]M4,4 H20 V20 H4 Z M7,12 A5,5 0 1 1 17,12 A5,5 0 1 1 7,12 Z|[stroke=2.2;color=#5CB85C]M21,25 H29 M25,21 V29";
pub const INSERT: &str = "[viewbox=32;stroke=1.8]M6,4 H26 V18 H6 Z|[stroke=2.0;color=#3DA9F5]M16,14 V28 M11,23 L16,28 L21,23";
pub const BLOCK_EDIT: &str = "[viewbox=32;stroke=1.8]M4,6 H22 V24 H4 Z|[stroke=2.0;color=#E8A33D]M16,27 L27,16 L24,13 L13,24 Z";
pub const SYMBOLS: &str = "[viewbox=32;stroke=1.8;color=#E8A33D]M5,9 L16,16 L5,23 Z M27,9 L16,16 L27,23 Z|[stroke=1.8]M16,16 V7 M11,7 H21";
pub const MEASURE: &str = "[viewbox=32;stroke=1.8;color=#E8A33D]M4,20 L20,4 L28,12 L12,28 Z|[stroke=1.4]M10,14 L13,17 M14,10 L17,13 M18,6 L21,9";
pub const ZOOM_EXTENTS: &str = "[viewbox=32;stroke=1.8]M4,11 V4 H11 M21,4 H28 V11 M28,21 V28 H21 M11,28 H4 V21|[stroke=1.8;color=#3DA9F5]M10,10 H22 V22 H10 Z";
pub const PAN: &str = "[viewbox=32;stroke=1.8]M10,16 V9 A1.5,1.5 0 0 1 13,9 V14 M13,14 V7 A1.5,1.5 0 0 1 16,7 V14 M16,14 V8 A1.5,1.5 0 0 1 19,8 V14 M19,14 V10 A1.5,1.5 0 0 1 22,10 V20 A7,7 0 0 1 15,27 H13 A6,6 0 0 1 7,21 V16 Z";
pub const GRAPH: &str = "[viewbox=32;stroke=1.6]M8,8 L24,12 M8,8 L14,24 M24,12 L14,24 M24,12 L26,25|[color=#3DA9F5]M5,8 A3,3 0 1 1 11,8 A3,3 0 1 1 5,8 Z M21,12 A3,3 0 1 1 27,12 A3,3 0 1 1 21,12 Z|[color=#E8A33D]M11,24 A3,3 0 1 1 17,24 A3,3 0 1 1 11,24 Z";
pub const HEALTH: &str = "[viewbox=32;stroke=1.8;color=#5CB85C]M16,4 L27,8 V16 C27,22 22,26 16,29 C10,26 5,22 5,16 V8 Z|[stroke=2.0;color=#FFFFFF]M11,16 L15,20 L22,12";
pub const PURGE: &str = "[viewbox=32;stroke=1.8]M7,9 H25 L23,27 H9 Z M12,9 V5 H20 V9|[stroke=1.6;color=#E05A5A]M13,14 V23 M19,14 V23";
pub const PROPERTIES: &str = "[viewbox=32;stroke=1.8]M5,5 H27 V27 H5 Z M5,11 H27 M13,11 V27|[stroke=1.6;color=#3DA9F5]M16,16 H24 M16,21 H24";
pub const MODULES: &str = "[viewbox=32;stroke=1.8;color=#3DA9F5]M4,4 H14 V14 H4 Z M18,18 H28 V28 H18 Z|[stroke=1.8;color=#E8A33D]M18,4 H28 V14 H18 Z M4,18 H14 V28 H4 Z";
pub const WORKSPACES: &str = "[viewbox=32;stroke=1.8]M4,6 H28 V26 H4 Z M4,11 H28 M18,11 V26|[color=#3DA9F5]M20,14 H26 V23 H20 Z";
pub const AGENTS: &str = "[viewbox=32;stroke=1.8;color=#3DA9F5]M16,4 L19,13 L28,16 L19,19 L16,28 L13,19 L4,16 L13,13 Z|[color=#E8A33D]M14,16 A2,2 0 1 1 18,16 A2,2 0 1 1 14,16 Z";
pub const SETTINGS: &str = "[viewbox=32;stroke=1.8]M11,16 A5,5 0 1 1 21,16 A5,5 0 1 1 11,16 Z|[stroke=2.2;color=#E8A33D]M16,4 V8 M16,24 V28 M4,16 H8 M24,16 H28 M7.5,7.5 L10.5,10.5 M21.5,21.5 L24.5,24.5 M24.5,7.5 L21.5,10.5 M10.5,21.5 L7.5,24.5";
pub const HELP: &str = "[viewbox=32;stroke=1.8;color=#3DA9F5]M5,16 A11,11 0 1 1 27,16 A11,11 0 1 1 5,16 Z|[stroke=2.0]M12.5,12.5 C12.5,10 19.5,10 19.5,13.5 C19.5,16 16,16.5 16,19|[color=#E8A33D]M14.8,22.5 A1.2,1.2 0 1 1 17.2,22.5 A1.2,1.2 0 1 1 14.8,22.5 Z";
pub const CLEAN_SCREEN: &str = "[viewbox=32;stroke=1.8]M4,11 V4 H11 M21,4 H28 V11 M28,21 V28 H21 M11,28 H4 V21|[stroke=1.6;color=#E8A33D]M10,10 H22 V22 H10 Z";
pub const CLOSE_EDITOR: &str = "[viewbox=32;stroke=1.8]M4,6 H24 V20 M4,6 V26 H16|[color=#5CB85C]M22,16.5 A7,7 0 1 1 22,30.5 A7,7 0 1 1 22,16.5 Z|[stroke=2;color=#FFFFFF]M18.5,23.5 L21,26 L25.5,21";
