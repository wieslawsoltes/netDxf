//! Complete verbatim Shadow Studio SVG stroke iconography (`cad/ui.mjs`,
//! `cad/workspace-shell.mjs`, `cad/palette-docking.mjs`, `agents/render.mjs`).
//!
//! Renders crisp viewBox-accurate stroke icons using `Viewbox -> Canvas -> shapes::Path`,
//! and provides formatted `[viewbox=24;stroke=1.4;color=#RRGGBB]<path>` specs for `FerroRibbon`.

use crate::theme::{
    brush_rgb, TONE_ANNOTATION, TONE_GEOMETRY, TONE_MODIFY, TONE_RESOURCE, TONE_UTILITY,
};
use ferroui_base::media::{Geometry, PenLineCap, PenLineJoin, Stretch};
use ferroui_view::prelude::*;

/// Semantic icon tone matching `cad/ui.mjs:57-63` & `cad/ribbon.css:81-85`.
pub fn icon_tone_color(name: &str) -> u32 {
    match name {
        "LINE" | "PLINE" | "CIRCLE" | "ARC" | "RECTANG" | "ELLIPSE" | "POLYGON" | "SPLINE"
        | "POINT" | "fit" | "pan" | "ZOOMIN" | "ZOOMOUT" | "ZOOMWINDOW" | "REGEN"
        | "ui-projection" | "attach-ref" | "perm-approve" | "sym-flange" | "graph-overlay"
        | "graph-components" | "mod-pipe" | "mod-connect" => TONE_GEOMETRY,
        "MOVE" | "COPY" | "STRETCH" | "BREAK" | "BREAKATPOINT" | "ERASE" | "PURGE" | "ROTATE"
        | "MIRROR" | "SCALE" | "TRIM" | "EXTEND" | "OFFSET" | "FILLET" | "CHAMFER" | "ARRAY"
        | "JOIN" | "EXPLODE" | "perm-full" | "sym-motor" | "graph-orphans" | "graph-bridges"
        | "mod-elec" => TONE_MODIFY,
        n if n.starts_with("TEXT")
            || n.starts_with("MTEXT")
            || n.starts_with("DIM")
            || n == "font"
            || n.starts_with("attribute")
            || n == "annotation"
            || n == "text-styles"
            || n == "text-up"
            || n == "text-down"
            || n == "anno-scale"
            || n == "mcp-catalog"
            || n == "graph-cycles" =>
        {
            TONE_ANNOTATION
        }
        n if n.starts_with("BLOCK")
            || n == "INSERT"
            || n.starts_with("block")
            || n.starts_with("layer")
            || n.starts_with("HATCH")
            || n.starts_with("hatch")
            || n == "sym-valve"
            || n == "sym-pump"
            || n == "mod-pid"
            || n == "mod-validate"
            || n == "diff-apply"
            || n == "perm-readonly"
            || n == "export-png"
            || n == "export-csv" =>
        {
            TONE_RESOURCE
        }
        _ => TONE_UTILITY,
    }
}

/// Verbatim 24x24 Ribbon & CAD Command SVG path lookup (`cad/ui.mjs:17-56`).
pub fn cad_icon_path(name: &str) -> &'static str {
    let resolved = match name {
        "block-create" | "block-redefine" | "block-rename" | "block-edit" => "BLOCK",
        "block-insert" => "INSERT",
        "block-save" => "save",
        "block-library-import" => "open",
        "block-library-export" | "save-as" => "save",
        "hatch-create" => "HATCH",
        "hatch-edit" => "HATCHEDIT",
        "attributes" | "attribute-definitions" | "explorer" | "palette-picker" | "palette-lock"
        | "palette-reset" | "ribbon-customize" | "quick-access-customize" | "edit-previews" => {
            "properties"
        }
        "attribute-create" => "TEXT",
        "attribute-sync" => "COPY",
        "text-styles" => "font",
        "linetypes" | "linetype" => "PLINE",
        "ui-workspaces" => "workspaces",
        "command-line" | "command-history" => "MTEXT",
        "command-search" => "fit",
        "annotation" => "DIMALIGNED",
        "export-svg" => "output",
        "snapshots" => "snapshot",
        "health" => "diagnostics",
        "workflows" => "graph",
        other => other,
    };

    match resolved {
        "BLOCK" => "M3 3h12v12H3zM13 13h8v8h-8zM5 19h4M7 17v4",
        "HATCH" | "HATCHEDIT" => "M3 3h18v18H3zM3 10l7-7M3 17L17 3M7 21L21 7M14 21l7-7",
        "HATCHPOLY" => "M3 5l18-2l-3 18H5zM4 12l8-8M6 20L20 6M13 21l7-7",
        "LINE" => "M3 20L21 4M2 18h4v4H2zM19 2h4v4h-4z",
        "PLINE" => "M3 19L9 6L15 17L21 4",
        "RECTANG" => "M3 5h18v14H3z",
        "POLYGON" => "M12 2L22 9L18 21H6L2 9z",
        "CIRCLE" => "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0M10 12h4M12 10v4",
        "ARC" => "M3 20C-1 1 25-3 21 16M2 18h3v3H2zM20 14h3v3h-3z",
        "ELLIPSE" => "M22 12a10 6 0 1 1-20 0a10 6 0 1 1 20 0",
        "POINT" => "M12 2v20M2 12h20M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
        "SPLINE" => "M2 18C10-14 10 38 22 4",
        "TEXT" => "M3 4h18M12 4v17M8 21h8",
        "MTEXT" => "M3 3h18M3 8h18M3 13h13M3 18h16",
        "DIMALIGNED" => "M4 20L20 4M1 16l6 6M16 1l6 6M4 14v6h6M14 4h6v6",
        "DIMLINEAR" => "M3 3v18M21 3v18M3 16h18M7 13l-4 3l4 3M17 13l4 3l-4 3",
        "DIMRADIUS" => "M12 12m-8 0a8 8 0 1 0 16 0a8 8 0 1 0-16 0M12 12l6-5M15 7h3v3",
        "DIMDIAMETER" => "M12 12m-8 0a8 8 0 1 0 16 0a8 8 0 1 0-16 0M6 17L18 7",
        "DIMANGULAR" => "M4 20h17M4 20L18 5M14 20a10 10 0 0 0-3-7",
        "MOVE" => "M12 2v20M2 12h20M8 6l4-4l4 4M8 18l4 4l4-4M6 8l-4 4l4 4M18 8l4 4l-4 4",
        "COPY" => "M3 3h12v12H3zM9 9h12v12H9z",
        "STRETCH" => "M3 4h7v16H3zM14 4h7v16h-7M10 12h11M17 8l4 4l-4 4",
        "BREAK" => "M2 18L9 11M15 7l7-5M8 7l4 6M12 5l4 6",
        "BREAKATPOINT" => "M2 20L10 12M14 8l8-8M8 8h8v8H8z",
        "ROTATE" => "M5 7a8 8 0 1 1-1 9M5 2v6h6",
        "SCALE" => "M3 14h7v7H3zM3 3h18v18h-7M13 11l8-8M15 3h6v6",
        "MIRROR" => "M12 2v20M3 5l6 7l-6 7zM21 5l-6 7l6 7z",
        "ARRAY" => "M2 2h5v5H2zM10 2h5v5h-5zM18 2h5v5h-5zM2 10h5v5H2zM10 10h5v5h-5zM18 10h5v5h-5zM2 18h5v5H2zM10 18h5v5h-5zM18 18h5v5h-5z",
        "OFFSET" => "M3 21V3h18M8 21V8h13M13 21v-8h8",
        "TRIM" => "M4 3v18M2 7h20M14 3l7 8M21 3l-7 8",
        "EXTEND" => "M4 3v18M3 15h12M15 11l5 4l-5 4M21 3v18",
        "FILLET" => "M3 22V10a7 7 0 0 1 7-7h12",
        "CHAMFER" => "M3 22V11L11 3h11",
        "JOIN" => "M2 16h8M14 8h8M8 12h8M10 10l-2 2l2 2M14 10l2 2l-2 2",
        "EXPLODE" => "M7 7h10v10H7zM5 5L1 1M19 5l4-4M19 19l4 4M5 19l-4 4",
        "ERASE" => "M3 14L14 3l8 8l-11 11H9zM8 9l8 8M10 22h12",
        "INSERT" => "M3 3h12v12H3zM13 13h8v8h-8zM8 12l4 4M8 16h4v-4",
        "DIST" => "M2 17L19 2l4 4L6 21zM7 12l3 3M11 8l3 3M15 4l3 3",
        "AREA" => "M3 20V4h18v16zM7 4v16M12 4v16M17 4v16",
        "new" => "M5 2h10l5 5v15H5zM15 2v6h5M9 15h7M12 12v7",
        "open" => "M2 7V4h8l3 3h9v14H2zM2 11h20",
        "save" => "M3 2h16l3 3v17H3zM7 2v7h10V2M7 22v-9h11v9",
        "undo" => "M9 4L3 9l6 5M3 9h10a7 7 0 0 1 0 14",
        "redo" => "M15 4l6 5l-6 5M21 9H11a7 7 0 0 0 0 14",
        "fit" => "M3 9V3h6M15 3h6v6M21 15v6h-6M9 21H3v-6M8 8h8v8H8z",
        "pan" => "M12 2v20M2 12h20M8 6l4-4l4 4M8 18l4 4l4-4",
        "layers" => "M12 2L23 8L12 14L1 8zM1 12l11 6l11-6M1 16l11 6l11-6",
        "properties" => "M3 3h18v18H3zM10 3v18M3 9h18M3 15h18",
        "layer-manager" => "M9 3L17 7L9 11L1 7zM1 11l8 4l8-4M1 15l8 4l8-4M19 5h4M19 10h4M19 15h4M19 20h4",
        "layer-filters" => "M2 3h20l-7 9v8l-6-3v-5zM4 7h16",
        "layer-isolate" => "M9 18h6M10 22h4M9 16v-2a6 6 0 1 1 6 0v2M12 1v2M2 9H0M24 9h-2",
        "layer-unisolate" => "M12 7a5 5 0 1 1 0 10a5 5 0 1 1 0-10M12 1v3M12 20v3M1 12h3M20 12h3M4 4l2 2M18 18l2 2M4 20l2-2M18 6l2-2",
        "layer-states" => "M2 6h8l3 3h9v12H2zM2 6V3h8l3 3M6 13h12M6 17h9",
        "assign-layer" => "M8 2l7 4l-7 4l-7-4zM1 10l7 4l7-4M17 12v10M13 18l4 4l4-4",
        "layer-new" => "M9 2l8 4l-8 4l-8-4zM1 10l8 4l8-4M1 14l8 4M18 13v10M13 18h10",
        "blocks" => "M3 3h8v8H3zM13 13h8v8h-8zM13 3h8v8h-8zM3 13h8v8H3z",
        "graph" => "M4 4L20 8L12 20L4 4M1 1h6v6H1zM17 5h6v6h-6zM9 17h6v6H9z",
        "output" => "M5 2h14v6M5 16H2V8h20v8h-3M5 13h14v9H5z",
        "workspaces" => "M5 2v20M5 7h10a5 5 0 0 1 5 5v10M2 2h6v5H2zM17 17h6v5h-6z",
        "diagnostics" => "M3 21h18M6 18V9M12 18V3M18 18v-6",
        "font" => "M3 21L10 2h3l8 19M6 14h12",
        "snapshot" => "M2 6h5l2-3h6l2 3h5v15H2zM17 13a5 5 0 1 1-10 0a5 5 0 1 1 10 0",
        "agent" => "M8 4h8l4 4v8l-4 4H8l-4-4V8zM8 10h2M14 10h2M8 15h8M12 1v3M12 20v3M1 12h3M20 12h3",
        "help" => "M9 8a3 3 0 1 1 5 2c-2 1-2 2-2 4M12 18h.01M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0",
        "SELECT" => "M5 3l14 9l-6 2l-3 6z",
        "ZOOMIN" => "M10 4a6 6 0 1 1 0 12a6 6 0 1 1 0-12M14.5 14.5L21 21M7 10h6M10 7v6",
        "ZOOMOUT" => "M10 4a6 6 0 1 1 0 12a6 6 0 1 1 0-12M14.5 14.5L21 21M7 10h6",
        "ZOOMWINDOW" => "M2 6V2h4M10 2h4v4M2 9v4h4M19 15.5a3.5 3.5 0 1 1-7 0a3.5 3.5 0 1 1 7 0M18 18l4 4",
        "REGEN" => "M20 11a8 8 0 0 0-14.5-4.5M4 4v4h4M4 13a8 8 0 0 0 14.5 4.5M20 20v-4h-4",
        "CLEAN" => "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5M4 4l5 5M20 4l-5 5M20 20l-5-5M4 20l5-5",
        "PURGE" => "M15 2l-4 7M6 9h10l2 12H4zM8 15v6M12 15v6M15 15v6",
        "perm-readonly" => "M12 2l8 4v6c0 5-3.5 8.5-8 10c-4.5-1.5-8-5-8-10V6zM9 12a3 3 0 1 1 6 0a3 3 0 1 1-6 0",
        "perm-approve" => "M12 2l8 4v6c0 5-3.5 8.5-8 10c-4.5-1.5-8-5-8-10V6zM8.5 12l2.5 2.5l4.5-5",
        "perm-full" => "M13 2L4 14h7l-1 8l10-12h-7z",
        "attach-ref" => "M10 7l3-3a5 5 0 0 1 7 7l-3 3M14 17l-3 3a5 5 0 0 1-7-7l3-3M8 16l8-8",
        "mcp-catalog" => "M14.5 4.5a4.5 4.5 0 0 0-5.8 5.8L3 16l5 5l5.7-5.7a4.5 4.5 0 0 0 5.8-5.8l-3 3l-2-2z",
        "sym-valve" => "M3 6v12l9-6zM21 6v12l-9-6zM12 12V5M9 5h6",
        "sym-pump" => "M19 12a7 7 0 1 1-14 0a7 7 0 1 1 14 0M12 5h9M9 9l6 3l-6 3z",
        "sym-motor" => "M20 12a8 8 0 1 1-16 0a8 8 0 1 1 16 0M8 16V8l4 4l4-4v8",
        "sym-flange" => "M2 12h7M15 12h7M9 5v14M15 5v14M9 8h6M9 16h6",
        "text-up" => "M3 19L8.5 5l5.5 14M5 14h7M18 7v6M15 10h6",
        "text-down" => "M3 19L8.5 5l5.5 14M5 14h7M15 10h6",
        "anno-scale" => "M3 19L19 3M3 19h16M3 19V3M9 19v-3M14 19v-3M3 9h3M3 14h3",
        "graph-overlay" => "M3 3h18v18H3zM7 16l5-8l5 6M6 15h2v2H6zM11 7h2v2h-2zM16 13h2v2h-2z",
        "graph-components" => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6zM7 10v4M17 10v4",
        "graph-orphans" => "M12 12m-4 0a4 4 0 1 0 8 0a4 4 0 1 0-8 0M4 4l3 3M20 4l-3 3M4 20l3-3M20 20l-3-3",
        "graph-cycles" => "M12 4L4 19h16zM12 2v4M3 18h3M18 18h3",
        "graph-bridges" => "M3 8h5v8H3zM16 8h5v8h-5zM8 12h8M11 9l3 3l-3 3",
        "diff-apply" => "M4 4h16v16H4zM8 12l3 3l5-6",
        "mod-pid" => "M3 5h6v5H3zM15 14h6v5h-6zM9 7.5h4v9h2M15 5h6v5h-6zM9 7.5h6",
        "mod-elec" => "M13 2L5 13h6l-1 9l9-11h-6z",
        "mod-pipe" => "M3 16h8a5 5 0 0 0 5-5V3M3 20h8a9 9 0 0 0 9-9V3M3 14v8M14 3h8",
        "mod-schedule" => "M3 4h18v16H3zM3 9h18M3 14h18M9 9v11M15 9v11",
        "mod-validate" => "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0M8 12l3 3l5-6",
        "mod-connect" => "M5 5h4v4H5zM15 5h4v4h-4zM10 15h4v4h-4zM9 7h6M7 9l4 6M17 9l-4 6",
        "ui-palettes" => "M3 4h18v16H3zM14 4v16M16 8h3M16 12h3M16 16h3",
        "ui-dock" => "M3 4h18v16H3zM8 4v16M16 4v16",
        "ui-cmdline" => "M3 4h18v16H3zM7 10l3 2.5L7 15M12 15h5",
        "ui-menubar" => "M3 4h18v16H3zM3 9h18M6 6.5h2M10 6.5h2M14 6.5h2",
        "ui-textwin" => "M3 4h18v16H3zM6 8h12M6 12h10M6 16h8",
        "ui-projection" => "M12 2l9 5v10l-9 5l-9-5V7zM12 22V12M12 12l9-5M12 12L3 7",
        "save-all" => "M4 4h13l3 3v13H4zM8 4v5h7V4M8 20v-7h8v7M2 8v14h14",
        "export-png" => "M3 4h18v16H3zM4 17l5-5l4 4l3-3l4 4M9 9a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0",
        "export-csv" => "M3 4h18v16H3zM3 9h18M3 14h18M9 4v16M15 4v16",
        "block-close" => "M4 4h11v16H4zM13 12h8M18 9l3 3l-3 3M7 10l2 2l3-4",
        "match-prop" => "M14 3l7 7l-6 6l-7-7zM10 13l-7 7M7 16l-3-3M17 6l-3 3",
        "units" => "M2 8h20v8H2zM6 8v4M10 8v3M14 8v4M18 8v3",
        "hatch-ansi31" => "M3 3h18v18H3zM3 10l7-7M3 17L17 3M7 21L21 7M14 21l7-7",
        "hatch-solid" => "M3 3h18v18H3zM5 5h14v14H5zM7 7h10v10H7zM9 9h6v6H9z",
        "hatch-ansi37" => "M3 3h18v18H3zM3 12l9-9M3 21L21 3M12 21l9-9M12 3l9 9M3 3l18 18M3 12l9 9",
        "hatch-cross" => "M3 3h18v18H3zM9 3v18M15 3v18M3 9h18M3 15h18",
        "hatch-dots" => "M3 3h18v18H3zM7 7h1M12 7h1M17 7h1M7 12h1M12 12h1M17 12h1M7 17h1M12 17h1M17 17h1",
        "hatch-dash" => "M3 3h18v18H3zM5 8h5M13 8h6M5 12h6M14 12h5M5 16h5M13 16h6",
        "hatch-line" => "M3 3h18v18H3zM3 8h18M3 12h18M3 16h18",
        "hatch-net" => "M3 3h18v18H3zM7 3v18M12 3v18M17 3v18M3 7h18M3 12h18M3 17h18",
        "hatch-brick" => "M3 3h18v18H3zM3 9h18M3 15h18M12 3v6M8 9v6M16 9v6M12 15v6",
        _ => "M12 4a8 8 0 1 1 0 16a8 8 0 1 1 0-16M12 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6M12 1v3M12 20v3M1 12h3M20 12h3",
    }
}

/// Verbatim 24x24 Shell Chrome, NavBar, Command Line & Status Bar SVG paths (`cad/workspace-shell.mjs:8-24`).
pub fn shell_icon_path(name: &str) -> &'static str {
    match name {
        "menu" => "M4 6h16M4 12h16M4 18h16",
        "chevron" => "M8 10l4 4l4-4",
        "close" => "M6 6l12 12M6 18L18 6",
        "lock" => "M6 10h12v11H6zM8 10V6a4 4 0 0 1 8 0v4M12 14v3",
        "plus" => "M12 5v14M5 12h14",
        "minus" => "M5 12h14",
        "search" => "M16 16l5 5M18 10a8 8 0 1 1-16 0a8 8 0 1 1 16 0",
        "window" => "M3 4h18v16H3zM3 9h18M8 9v11",
        "workspace" => "M3 4h18v16H3zM3 8h18M8 8v12M16 8v12",
        "clean" => "M3 9V3h6M15 3h6v6M21 15v6h-6M9 21H3v-6",
        "float" => "M4 9v11h12M9 4h11v11H9zM13 7h4v4M17 7l-5 5",
        "grip" => "M8 4h1M15 4h1M8 9h1M15 9h1M8 14h1M15 14h1M8 19h1M15 19h1",
        "resize" => "M8 20l12-12M14 20l6-6M20 20h.01",
        "command" => "M4 7l5 5l-5 5M12 18h8",
        "grid" => "M4 4h16v16H4zM4 9h16M4 15h16M9 4v16M15 4v16",
        "snap" => "M4 4h1M12 4h1M20 4h1M4 12h1M12 12h1M20 12h1M4 20h1M12 20h1M20 20h1",
        "ortho" => "M5 3v17h16M5 14h6v6",
        "polar" => "M4 20L19 5M4 20h17M13 20a9 9 0 0 0-3-7M15 3h6v6",
        "osnap" => "M4 4h16v16H4zM8 12h8M12 8v8",
        "tracking" => "M3 18h15V3M4 9h5M9 4v5M18 18l3-3M18 18l-3 3",
        "dynamic" => "M3 6h18v12H3zM7 9v6M10 9h7M10 13h4",
        "selectionCycling" => "M3 3h12v12H3zM9 9h12v12H9z",
        "layout" => "M3 3h18v18H3zM6 6h12v9H6zM6 18h6M15 18h3",
        "pan" => "M12 2v20M2 12h20M8 6l4-4l4 4M8 18l4 4l4-4M6 8l-4 4l4 4M18 8l4 4l-4 4",
        "settings" => "M12 4a8 8 0 1 1 0 16a8 8 0 1 1 0-16M12 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6M12 1v3M12 20v3M1 12h3M20 12h3",
        "help" => "M9 8a3 3 0 1 1 5 2c-2 1-2 2-2 4M12 18h.01M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0",
        _ => "M3 4h18v16H3zM3 9h18M8 9v11",
    }
}

/// Verbatim 16x16 Palette Docking Chrome SVG paths (`cad/palette-docking.mjs:20-27`).
pub fn dock_icon_path(name: &str) -> &'static str {
    match name {
        "move" => "M5 3h1M10 3h1M5 7h1M10 7h1M5 11h1M10 11h1",
        "pin" => "M5 2h6M6 2v5l-2 3h8l-2-3V2M8 10v4",
        "close" => "M4 4l8 8M12 4l-8 8",
        "float" => "M6 2h8v8H6zM3 6H2v8h8v-1",
        "dock" => "M2 2h12v12H2zM9 2v12M11 5h1M11 8h1M11 11h1",
        "menu" | "expand" => "M4 6l4 4l4-4",
        "collapse" => "M4 10l4-4l4 4",
        _ => "M4 6l4 4l4-4",
    }
}

/// Verbatim 24x24 Agent Workspace SVG paths (`agents/render.mjs:17-36`).
pub fn agent_icon_path(name: &str) -> &'static str {
    match name {
        "agent" => "M8 4h8l4 4v8l-4 4H8l-4-4V8zM8 10h2M14 10h2M8 15h8M12 1v3M12 20v3M1 12h3M20 12h3",
        "close" => "m6 6 12 12M18 6 6 18",
        "expand" => "M8 3H3v5M16 3h5v5M3 16v5h5M21 16v5h-5",
        "send" => "m3 3 18 9-18 9 4-9-4-9M7 12h14",
        "stop" => "M5 5h14v14H5z",
        "settings" => "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2",
        "chat" => "M3 4h18v13H9l-5 4v-4H3zM7 8h10M7 12h7",
        "tools" => "m4 4 5 5M3 3l4 1-3 3zM9 9l-6 9 3 3 9-6M15 3a6 6 0 0 0-6 6M15 3v5h6M21 8a6 6 0 0 1-6 6M15 14l6 7",
        "file" => "M5 2h10l5 5v15H5zM15 2v6h5M8 12h9M8 16h7",
        "context" => "M3 5h18v14H3zM7 9h10M7 13h7M7 17h4M7 2v3M17 2v3M7 19v3M17 19v3",
        "refresh" => "M20 7a9 9 0 1 0 1 9M20 2v6h-6",
        "plus" => "M12 4v16M4 12h16",
        "copy" => "M8 8h13v13H8zM16 5V2H2v14h3",
        "download" => "M12 2v13M7 10l5 5 5-5M3 16v5h18v-5",
        "upload" => "M12 16V3M7 8l5-5 5 5M3 16v5h18v-5",
        "pin" => "m8 2 8 2-1 5 3 4-6 1-5 8 2-9-3-4 3-2z",
        "check" => "m4 12 5 5L20 6",
        "search" => "M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0m-2 6 6 6",
        "key" => "M14 9a5 5 0 1 1-10 0 5 5 0 0 1 10 0m-2 4 8 8m-3-3 3-3m-6 0 3-3",
        "link" => "M10 7l3-3a5 5 0 0 1 7 7l-3 3M14 17l-3 3a5 5 0 0 1-7-7l3-3M8 16l8-8",
        "arrow" => "M4 12h16M14 6l6 6-6 6",
        "retry" => "M3 9a9 9 0 1 1 1 8M3 3v7h7",
        "folder" => "M3 5h7l2 3h9v12H3zM3 8h9",
        "archive" => "M3 3h18v5H3zM5 8v13h14V8M9 12h6",
        "play" => "m7 4 14 8-14 8z",
        "trash" => "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7M14 10v7",
        "storage" => "M4 5c0-4 16-4 16 0s-16 4-16 0v14c0 4 16 4 16 0V5M4 12c0 4 16 4 16 0",
        _ => "M8 4h8l4 4v8l-4 4H8l-4-4V8zM8 10h2M14 10h2M8 15h8M12 1v3M12 20v3M1 12h3M20 12h3",
    }
}

/// Formats an authentic Shadow Studio icon string for `FerroRibbon`'s `RibbonIcon`
/// using the exact `[viewbox=24;stroke=1.4;color=#RRGGBB]<path>` convention.
pub fn ribbon_icon_str(name: &str) -> String {
    let tone = icon_tone_color(name);
    let path = cad_icon_path(name);
    format!("[viewbox=24;stroke=1.4;color=#{tone:06X}]{path}")
}

/// Renders any stroke-based SVG path string inside a fixed `vb × vb` coordinate space
/// scaled uniformly to `size × size`.
fn stroke_svg_viewbox(
    svg_path: &str,
    vb: f64,
    size: f64,
    color_hex: u32,
    stroke_width: f64,
) -> Element {
    let geom = Geometry::parse(svg_path).ok();
    let inner = canvas()
        .width(vb)
        .height(vb)
        .child(
            path()
                .data(geom)
                .stroke(Some(brush_rgb(color_hex)))
                .stroke_thickness(stroke_width)
                .stroke_line_cap(PenLineCap::Round)
                .stroke_join(PenLineJoin::Round)
                .stretch(Stretch::None),
        )
        .into_element()
        .mount();
    let vb_ctrl = ferroui_controls::Viewbox::new();
    vb_ctrl.set_width(size);
    vb_ctrl.set_height(size);
    vb_ctrl.set_stretch(Stretch::Uniform);
    vb_ctrl.set_horizontal_alignment(ferroui_base::layout::HorizontalAlignment::Center);
    vb_ctrl.set_vertical_alignment(ferroui_base::layout::VerticalAlignment::Center);
    vb_ctrl.set_child(Some(inner));
    vb_ctrl.into_element()
}

/// Crisp Shadow Studio CAD command icon (`viewBox="0 0 24 24"`, colored by semantic tone).
pub fn cad_icon(name: &str, size: f64) -> Element {
    let sw = if size >= 28.0 { 1.35 } else { 1.4 };
    stroke_svg_viewbox(cad_icon_path(name), 24.0, size, icon_tone_color(name), sw)
}

/// Crisp Shadow Studio Shell / NavBar / Status Bar icon (`viewBox="0 0 24 24"`).
pub fn shell_icon(name: &str, size: f64, color_hex: u32) -> Element {
    stroke_svg_viewbox(shell_icon_path(name), 24.0, size, color_hex, 1.5)
}

/// Crisp Shadow Studio Palette Docking Chrome icon (`viewBox="0 0 16 16"`).
pub fn dock_icon(name: &str, size: f64, color_hex: u32) -> Element {
    let sw = if name == "move" { 2.0 } else { 1.2 };
    stroke_svg_viewbox(dock_icon_path(name), 16.0, size, color_hex, sw)
}

/// Crisp Shadow Studio Agent Workspace icon (`viewBox="0 0 24 24"`).
pub fn agent_icon(name: &str, size: f64, color_hex: u32) -> Element {
    stroke_svg_viewbox(agent_icon_path(name), 24.0, size, color_hex, 1.6)
}
