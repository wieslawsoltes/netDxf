use netdxf_shadow::Vec3;
use serde::Serialize;

/// Declarative Studio command catalog entry mirroring `command-catalog.mjs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StudioCommandEntry {
    pub id: &'static str,
    pub target: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub aliases: &'static [&'static str],
    pub shortcut: &'static str,
    pub description: &'static str,
}

/// Parsed command-line coordinate or scalar input.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedCoordInput {
    Point(Vec3),
    Scalar(f64),
}

/// Complete CAD command catalog & fuzzy command search engine (`command-catalog.mjs`).
pub struct StudioCommandCatalog;

impl StudioCommandCatalog {
    pub fn entries() -> &'static [StudioCommandEntry] {
        &CATALOG
    }

    /// Resolves an AutoCAD command name or alias (case-insensitive) to its catalog entry.
    pub fn resolve(token: &str) -> Option<&'static StudioCommandEntry> {
        let needle = token.trim().to_ascii_uppercase();
        if needle.is_empty() {
            return None;
        }
        CATALOG.iter().find(|e| {
            e.target.eq_ignore_ascii_case(&needle)
                || e.id.eq_ignore_ascii_case(&needle)
                || e.aliases.iter().any(|a| a.eq_ignore_ascii_case(&needle))
        })
    }

    /// Fuzzy-searches commands across label, target, category, aliases, and description.
    pub fn search(query: &str, limit: usize) -> Vec<&'static StudioCommandEntry> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return CATALOG.iter().take(limit).collect();
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(i32, usize, &'static StudioCommandEntry)> = Vec::new();
        for (idx, entry) in CATALOG.iter().enumerate() {
            let mut score = 0i32;
            let target_l = entry.target.to_ascii_lowercase();
            let label_l = entry.label.to_ascii_lowercase();
            let cat_l = entry.category.to_ascii_lowercase();
            let desc_l = entry.description.to_ascii_lowercase();

            if target_l == q || entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(&q)) {
                score += 100;
            } else if target_l.starts_with(&q) || label_l.starts_with(&q) {
                score += 60;
            }

            let mut matched_all = true;
            for w in &words {
                if target_l.contains(w) {
                    score += 30;
                } else if entry
                    .aliases
                    .iter()
                    .any(|a| a.to_ascii_lowercase().contains(w))
                {
                    score += 25;
                } else if label_l.contains(w) {
                    score += 20;
                } else if cat_l.contains(w) || desc_l.contains(w) {
                    score += 10;
                } else {
                    matched_all = false;
                    break;
                }
            }
            if matched_all && score > 0 {
                scored.push((score, idx, entry));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, _, e)| e).collect()
    }

    /// Parses AutoCAD coordinate inputs:
    /// - Absolute: `10,20` or `10,20,5`
    /// - Relative Cartesian: `@10,20` or `@10,20,5`
    /// - Relative Polar: `@50<45`
    /// - Scalar: `25.5`
    pub fn parse_coordinate(input: &str, last_point: Option<Vec3>) -> Option<ParsedCoordInput> {
        let s = input.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(rest) = s.strip_prefix('@') {
            let origin = last_point.unwrap_or(Vec3::ZERO);
            if let Some((dist_s, ang_s)) = rest.split_once('<') {
                let dist = dist_s.trim().parse::<f64>().ok()?;
                let deg = ang_s.trim().parse::<f64>().ok()?;
                let rad = deg.to_radians();
                return Some(ParsedCoordInput::Point(Vec3::new(
                    origin.x + dist * rad.cos(),
                    origin.y + dist * rad.sin(),
                    origin.z,
                )));
            }
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.len() == 2 || parts.len() == 3 {
                let dx = parts[0].trim().parse::<f64>().ok()?;
                let dy = parts[1].trim().parse::<f64>().ok()?;
                let dz = if parts.len() == 3 {
                    parts[2].trim().parse::<f64>().ok()?
                } else {
                    0.0
                };
                return Some(ParsedCoordInput::Point(Vec3::new(
                    origin.x + dx,
                    origin.y + dy,
                    origin.z + dz,
                )));
            }
            return None;
        }

        if let Some((dist_s, ang_s)) = s.split_once('<') {
            let dist = dist_s.trim().parse::<f64>().ok()?;
            let deg = ang_s.trim().parse::<f64>().ok()?;
            let rad = deg.to_radians();
            return Some(ParsedCoordInput::Point(Vec3::new(
                dist * rad.cos(),
                dist * rad.sin(),
                0.0,
            )));
        }

        let parts: Vec<&str> = s.split(',').collect();
        if parts.len() == 2 || parts.len() == 3 {
            let x = parts[0].trim().parse::<f64>().ok()?;
            let y = parts[1].trim().parse::<f64>().ok()?;
            let z = if parts.len() == 3 {
                parts[2].trim().parse::<f64>().ok()?
            } else {
                0.0
            };
            return Some(ParsedCoordInput::Point(Vec3::new(x, y, z)));
        }

        s.parse::<f64>().ok().map(ParsedCoordInput::Scalar)
    }
}

const CATALOG: [StudioCommandEntry; 74] = [
    // File
    StudioCommandEntry { id: "action:new", target: "NEW", label: "New Drawing", category: "File", aliases: &["QNEW"], shortcut: "Ctrl+N", description: "Create a new blank CAD drawing tab" },
    StudioCommandEntry { id: "action:open", target: "OPEN", label: "Open DXF / DWG", category: "File", aliases: &["IMPORT"], shortcut: "Ctrl+O", description: "Open a DXF or DWG drawing from disk" },
    StudioCommandEntry { id: "action:save", target: "SAVE", label: "Save DXF (ASCII)", category: "File", aliases: &["QSAVE"], shortcut: "Ctrl+S", description: "Save the active drawing as ASCII DXF" },
    StudioCommandEntry { id: "action:save-binary", target: "SAVEBIN", label: "Save DXF (Binary)", category: "File", aliases: &["SAVEBINARY"], shortcut: "", description: "Save the active drawing as Binary DXF" },
    StudioCommandEntry { id: "action:save-r12", target: "SAVER12", label: "Save DXF (R12)", category: "File", aliases: &["R12"], shortcut: "", description: "Export the active drawing as AutoCAD R12 DXF" },
    StudioCommandEntry { id: "action:export-svg", target: "EXPORTSVG", label: "Export SVG", category: "File", aliases: &["SVG"], shortcut: "", description: "Export current viewport scene to SVG" },
    StudioCommandEntry { id: "action:export-png", target: "EXPORTPNG", label: "Export Raster Image", category: "File", aliases: &["PNG"], shortcut: "", description: "Export current viewport via Skia rasterizer" },
    StudioCommandEntry { id: "action:close", target: "CLOSE", label: "Close Drawing", category: "File", aliases: &["CLOSEWIN"], shortcut: "Ctrl+W", description: "Close the active drawing tab" },
    StudioCommandEntry { id: "action:close-others", target: "CLOSEALLOTHER", label: "Close Other Drawings", category: "File", aliases: &[], shortcut: "", description: "Close all drawing tabs except the active one" },
    StudioCommandEntry { id: "action:close-all", target: "CLOSEALL", label: "Close All Drawings", category: "File", aliases: &[], shortcut: "", description: "Close all open drawing tabs" },
    StudioCommandEntry { id: "action:demo", target: "DEMO", label: "Open Sample Drawing", category: "File", aliases: &["SAMPLE"], shortcut: "", description: "Open a built-in CAD sample drawing" },

    // History
    StudioCommandEntry { id: "action:undo", target: "UNDO", label: "Undo", category: "History", aliases: &["U"], shortcut: "Ctrl+Z", description: "Undo the last drawing edit" },
    StudioCommandEntry { id: "action:redo", target: "REDO", label: "Redo", category: "History", aliases: &[], shortcut: "Ctrl+Y", description: "Redo the previously undone edit" },

    // Navigate
    StudioCommandEntry { id: "action:fit", target: "ZOOMEXTENTS", label: "Zoom Extents", category: "Navigate", aliases: &["ZE", "Z", "ZOOM", "FIT"], shortcut: "", description: "Fit all visible drawing entities in viewport" },
    StudioCommandEntry { id: "action:zoom-in", target: "ZOOMIN", label: "Zoom In", category: "Navigate", aliases: &["ZI"], shortcut: "", description: "Zoom viewport in by 25%" },
    StudioCommandEntry { id: "action:zoom-out", target: "ZOOMOUT", label: "Zoom Out", category: "Navigate", aliases: &["ZO"], shortcut: "", description: "Zoom viewport out by 20%" },
    StudioCommandEntry { id: "action:zoom-window", target: "ZOOMWINDOW", label: "Zoom Window", category: "Navigate", aliases: &["ZW"], shortcut: "", description: "Zoom to a dragged rectangular window" },
    StudioCommandEntry { id: "action:pan", target: "PAN", label: "Pan", category: "Navigate", aliases: &["P"], shortcut: "", description: "Pan the drawing viewport" },
    StudioCommandEntry { id: "action:regen", target: "REGEN", label: "Regenerate Drawing", category: "Navigate", aliases: &["RE"], shortcut: "", description: "Rebuild CAD scene and render cache" },

    // Draw
    StudioCommandEntry { id: "command:SELECT", target: "SELECT", label: "Select", category: "Draw", aliases: &["SEL", "ESC"], shortcut: "Esc", description: "Return to selection pointer tool" },
    StudioCommandEntry { id: "command:LINE", target: "LINE", label: "Line", category: "Draw", aliases: &["L"], shortcut: "", description: "Draw straight line segments from point to point" },
    StudioCommandEntry { id: "command:PLINE", target: "PLINE", label: "Polyline", category: "Draw", aliases: &["PL", "POLYLINE"], shortcut: "", description: "Draw connected 2D polyline segments (Enter to finish)" },
    StudioCommandEntry { id: "command:RECTANG", target: "RECTANG", label: "Rectangle", category: "Draw", aliases: &["REC", "RECT"], shortcut: "", description: "Draw a closed rectangular polyline from two corners" },
    StudioCommandEntry { id: "command:CIRCLE", target: "CIRCLE", label: "Circle", category: "Draw", aliases: &["C"], shortcut: "", description: "Draw a circle from center point and radius point/value" },
    StudioCommandEntry { id: "command:ARC", target: "ARC", label: "Arc (3-Point)", category: "Draw", aliases: &["A"], shortcut: "", description: "Draw an arc through three points" },
    StudioCommandEntry { id: "command:ELLIPSE", target: "ELLIPSE", label: "Ellipse", category: "Draw", aliases: &["EL"], shortcut: "", description: "Draw an ellipse from center, major axis, and minor radius" },
    StudioCommandEntry { id: "command:HATCH", target: "HATCH", label: "Hatch", category: "Hatch", aliases: &["H", "BHATCH"], shortcut: "", description: "Create a hatch pattern over selected boundaries or region" },

    // Annotate
    StudioCommandEntry { id: "command:TEXT", target: "TEXT", label: "Single-Line Text", category: "Annotate", aliases: &["T", "DT", "DTEXT"], shortcut: "", description: "Place single-line DXF text at a point" },
    StudioCommandEntry { id: "command:MTEXT", target: "MTEXT", label: "Multiline Text", category: "Annotate", aliases: &["MT"], shortcut: "", description: "Place multiline formatted MText at a point" },
    StudioCommandEntry { id: "command:DIMLINEAR", target: "DIMLINEAR", label: "Linear Dimension", category: "Annotate", aliases: &["DLI"], shortcut: "", description: "Create a horizontal or vertical linear dimension" },
    StudioCommandEntry { id: "command:DIMALIGNED", target: "DIMALIGNED", label: "Aligned Dimension", category: "Annotate", aliases: &["DAL"], shortcut: "", description: "Create an aligned linear dimension between two points" },
    StudioCommandEntry { id: "command:DIMRADIUS", target: "DIMRADIUS", label: "Radius Dimension", category: "Annotate", aliases: &["DRA"], shortcut: "", description: "Create a radial dimension from center to arc/circle" },
    StudioCommandEntry { id: "command:DIMDIAMETER", target: "DIMDIAMETER", label: "Diameter Dimension", category: "Annotate", aliases: &["DDI"], shortcut: "", description: "Create a diametric dimension across a circle" },

    // Modify
    StudioCommandEntry { id: "command:MOVE", target: "MOVE", label: "Move", category: "Modify", aliases: &["M"], shortcut: "", description: "Move selected entities by a displacement vector" },
    StudioCommandEntry { id: "command:COPY", target: "COPY", label: "Copy", category: "Modify", aliases: &["CO", "CP"], shortcut: "", description: "Duplicate selected entities by a displacement vector" },
    StudioCommandEntry { id: "command:ROTATE", target: "ROTATE", label: "Rotate", category: "Modify", aliases: &["RO"], shortcut: "", description: "Rotate selected entities around a base point" },
    StudioCommandEntry { id: "command:SCALE", target: "SCALE", label: "Scale", category: "Modify", aliases: &["SC"], shortcut: "", description: "Scale selected entities from a base point" },
    StudioCommandEntry { id: "command:MIRROR", target: "MIRROR", label: "Mirror", category: "Modify", aliases: &["MI"], shortcut: "", description: "Mirror selected entities across a line defined by two points" },
    StudioCommandEntry { id: "command:OFFSET", target: "OFFSET", label: "Offset", category: "Modify", aliases: &["O"], shortcut: "", description: "Offset selected lines/circles by a distance" },
    StudioCommandEntry { id: "command:ERASE", target: "ERASE", label: "Erase Selection", category: "Modify", aliases: &["E", "DEL", "DELETE"], shortcut: "Del", description: "Delete the currently selected entities" },

    // Measure
    StudioCommandEntry { id: "command:DIST", target: "DIST", label: "Measure Distance", category: "Measure", aliases: &["DI"], shortcut: "", description: "Measure distance and delta between two points" },
    StudioCommandEntry { id: "command:AREA", target: "AREA", label: "Measure Area", category: "Measure", aliases: &["AA"], shortcut: "", description: "Measure enclosed polygon area and perimeter" },

    // Layers & Resources
    StudioCommandEntry { id: "action:layers", target: "LAYER", label: "Layer Manager", category: "Resources", aliases: &["LA", "LAYERS"], shortcut: "", description: "Open the Layer Manager palette" },
    StudioCommandEntry { id: "action:layer-isolate", target: "LAYISO", label: "Isolate Selected Layers", category: "Resources", aliases: &["ISOLATE"], shortcut: "", description: "Hide all layers except those of the current selection" },
    StudioCommandEntry { id: "action:layer-unisolate", target: "LAYUNISO", label: "Unisolate Layers", category: "Resources", aliases: &["UNISOLATE"], shortcut: "", description: "Restore visibility of previously isolated layers" },
    StudioCommandEntry { id: "action:layer-states", target: "LAYERSTATE", label: "Layer States", category: "Resources", aliases: &["LAS"], shortcut: "", description: "Capture, restore, or export .las layer states" },
    StudioCommandEntry { id: "action:font", target: "LOADFONT", label: "Load SHX Font", category: "Resources", aliases: &["SHX"], shortcut: "", description: "Load an AutoCAD .shx/.shp vector font" },

    // Blocks & Attributes
    StudioCommandEntry { id: "action:blocks", target: "BLOCKS", label: "Blocks Palette", category: "Blocks", aliases: &[], shortcut: "", description: "Open the Block Library and Editor palette" },
    StudioCommandEntry { id: "command:BLOCK", target: "BLOCK", label: "Create Block", category: "Blocks", aliases: &["B"], shortcut: "", description: "Create a named block definition from selection" },
    StudioCommandEntry { id: "command:INSERT", target: "INSERT", label: "Insert Block", category: "Blocks", aliases: &["I", "-INSERT"], shortcut: "", description: "Insert a block instance into the drawing" },
    StudioCommandEntry { id: "action:block-edit", target: "BEDIT", label: "Edit Block Definition", category: "Blocks", aliases: &["BE"], shortcut: "", description: "Open the active block in the Block Editor" },
    StudioCommandEntry { id: "action:block-save", target: "BSAVE", label: "Save Block Edits", category: "Blocks", aliases: &[], shortcut: "", description: "Save changes and exit the Block Editor" },
    StudioCommandEntry { id: "action:block-close", target: "BCLOSE", label: "Close Block Editor", category: "Blocks", aliases: &[], shortcut: "", description: "Close the Block Editor" },
    StudioCommandEntry { id: "action:attribute-sync", target: "ATTSYNC", label: "Synchronize Attributes", category: "Blocks", aliases: &["BATTMAN", "EATTEDIT", "ATTEDIT", "ATE"], shortcut: "", description: "Synchronize block insert attributes with definitions" },

    // Graph & Inspect
    StudioCommandEntry { id: "action:properties", target: "PROPERTIES", label: "Properties Inspector", category: "Inspect", aliases: &["PR", "MO"], shortcut: "Ctrl+1", description: "Show the Properties Inspector palette" },
    StudioCommandEntry { id: "action:explorer", target: "EXPLORER", label: "Object Explorer", category: "Inspect", aliases: &["LIST"], shortcut: "", description: "Show the Drawing Object Explorer palette" },
    StudioCommandEntry { id: "action:graph", target: "GRAPH", label: "Topology & Reference Graph", category: "Graph", aliases: &["TOPOLOGY", "REFGRAPH"], shortcut: "", description: "Open the Topology & Object Reference Graph palette" },
    StudioCommandEntry { id: "action:graph-overlay", target: "GRAPHOVERLAY", label: "Toggle Topology Overlay", category: "Graph", aliases: &[], shortcut: "", description: "Show or hide the topology graph overlay on the canvas" },
    StudioCommandEntry { id: "action:health", target: "AUDIT", label: "Drawing Health & Audit", category: "Inspect", aliases: &["HEALTH"], shortcut: "", description: "Analyze drawing for duplicates, tiny gaps, and integrity issues" },
    StudioCommandEntry { id: "action:purge", target: "PURGE", label: "Purge Unused Objects", category: "Inspect", aliases: &["PU"], shortcut: "", description: "Remove unused layers/blocks where safe" },

    // Disciplines & Symbols
    StudioCommandEntry { id: "action:symbols", target: "SYMBOLS", label: "Discipline Symbol Palette", category: "Modules", aliases: &["SYM"], shortcut: "", description: "Open the P&ID / Electrical / Piping symbol catalog" },
    StudioCommandEntry { id: "action:modules", target: "MODULES", label: "Discipline Modules", category: "Modules", aliases: &["PID", "ELECTRICAL", "PIPING"], shortcut: "", description: "Open Discipline Modules (Schedules, Validation, Connectivity)" },

    // Agents & MCP
    StudioCommandEntry { id: "action:agents", target: "AGENTS", label: "Shadow AI Agent & MCP", category: "Agents", aliases: &["AI", "MCP"], shortcut: "", description: "Open the Shadow AI Agent, MCP tools, and Approvals palette" },

    // Workspace & Chrome
    StudioCommandEntry { id: "action:workspaces", target: "WORKSPACE", label: "Workspaces & Snapshots", category: "Workspace", aliases: &["WSSAVE", "SNAPSHOT"], shortcut: "", description: "Manage drawing snapshot branches and UI workspace layouts" },
    StudioCommandEntry { id: "action:command-search", target: "CMDSEARCH", label: "Search Commands", category: "Workspace", aliases: &[], shortcut: "Ctrl+K", description: "Open fuzzy command palette search" },
    StudioCommandEntry { id: "action:palette", target: "PALETTES", label: "Show / Hide Palettes", category: "Workspace", aliases: &["HIDEPALETTES", "SHOWPALETTES"], shortcut: "Ctrl+Shift+H", description: "Toggle visibility of the docked palette sidebar" },
    StudioCommandEntry { id: "action:dock", target: "DOCK", label: "Toggle Palette Dock Side", category: "Workspace", aliases: &[], shortcut: "", description: "Switch docked palettes between left and right sides" },
    StudioCommandEntry { id: "action:clean", target: "CLEANSCREEN", label: "Clean Screen", category: "Workspace", aliases: &["CLEANSCREENON", "CLEANSCREENOFF"], shortcut: "Ctrl+0", description: "Maximize canvas by hiding ribbon and palettes" },
    StudioCommandEntry { id: "action:ribbon-cycle", target: "RIBBON", label: "Cycle Ribbon Display", category: "Workspace", aliases: &["RIBBONCLOSE"], shortcut: "", description: "Cycle ribbon between Full, Compact, Tabs Only, and Hidden" },
    StudioCommandEntry { id: "action:command-line", target: "COMMANDLINE", label: "Show / Hide Command Line", category: "Workspace", aliases: &["COMMANDLINEHIDE"], shortcut: "Ctrl+9", description: "Toggle the bottom command line bar" },
    StudioCommandEntry { id: "action:command-history", target: "TEXTSCR", label: "Show / Hide Command History", category: "Workspace", aliases: &[], shortcut: "F2", description: "Toggle expanded command history log" },
    StudioCommandEntry { id: "action:reset-ui", target: "RESETUI", label: "Reset Interface", category: "Workspace", aliases: &[], shortcut: "", description: "Restore default ribbon, palettes, and drafting aids" },

    // Drafting Aids & Help
    StudioCommandEntry { id: "action:settings", target: "OPTIONS", label: "Drafting Settings", category: "Settings", aliases: &["OSNAP", "DSETTINGS"], shortcut: "", description: "Toggle grid, ortho, polar, and object snap settings" },
    StudioCommandEntry { id: "action:help", target: "HELP", label: "Command Help", category: "Settings", aliases: &["?"], shortcut: "F1", description: "Show available commands and keyboard shortcuts" },
];
