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

/// Unified autocomplete suggestion returned for the Command Bar popup (commands + system variables).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutocompleteItem {
    pub token: String,
    pub badge: &'static str,
    pub label: String,
    pub description: String,
    pub is_sysvar: bool,
}

/// Complete CAD command catalog & fuzzy command search engine (`command-catalog.mjs`).
pub struct StudioCommandCatalog;

impl StudioCommandCatalog {
    pub fn entries() -> &'static [StudioCommandEntry] {
        CATALOG
    }

    /// Resolves a CAD command name or alias (case-insensitive) to its catalog entry.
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
                score += 120;
            } else if target_l.starts_with(&q) {
                score += 80;
            } else if entry
                .aliases
                .iter()
                .any(|a| a.to_ascii_lowercase().starts_with(&q))
            {
                score += 70;
            } else if label_l.starts_with(&q) {
                score += 55;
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

    /// Unified Command Bar autocomplete combining commands and `[VAR]` system variables.
    pub fn autocomplete(query: &str, limit: usize) -> Vec<AutocompleteItem> {
        let q_raw = query.trim();
        let q = q_raw.strip_prefix('\'').unwrap_or(q_raw).to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut ranked: Vec<(i32, usize, AutocompleteItem)> = Vec::new();
        for (idx, e) in CATALOG.iter().enumerate() {
            let target_l = e.target.to_ascii_lowercase();
            let label_l = e.label.to_ascii_lowercase();
            let score = if target_l == q || e.aliases.iter().any(|a| a.eq_ignore_ascii_case(&q)) {
                130
            } else if target_l.starts_with(&q) {
                95
            } else if e.aliases.iter().any(|a| a.to_ascii_lowercase().starts_with(&q)) {
                85
            } else if label_l.starts_with(&q) {
                65
            } else if target_l.contains(&q) || label_l.contains(&q) {
                35
            } else {
                0
            };
            if score > 0 {
                ranked.push((
                    score,
                    idx,
                    AutocompleteItem {
                        token: e.target.to_string(),
                        badge: e.category,
                        label: e.label.to_string(),
                        description: e.description.to_string(),
                        is_sysvar: false,
                    },
                ));
            }
        }
        for (idx, sv) in crate::studio_sysvars::SysVarRegistry::entries().iter().enumerate() {
            let name_l = sv.name.to_ascii_lowercase();
            let desc_l = sv.description.to_ascii_lowercase();
            let score = if name_l == q {
                125
            } else if name_l.starts_with(&q) {
                90
            } else if name_l.contains(&q) {
                40
            } else if desc_l.contains(&q) {
                15
            } else {
                0
            };
            if score > 0 {
                ranked.push((
                    score,
                    1000 + idx,
                    AutocompleteItem {
                        token: sv.name.to_string(),
                        badge: "VAR",
                        label: sv.category.to_string(),
                        description: sv.description.to_string(),
                        is_sysvar: true,
                    },
                ));
            }
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for (_, _, item) in ranked {
            if seen.insert(item.token.clone()) {
                out.push(item);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }

    /// Parses CAD coordinate inputs with arithmetic expression support (`10+5`, `pi*2`, `sqrt(2)`):
    /// - Absolute: `10,20`, `#10,20`, or `10,20,5`
    /// - Relative Cartesian: `@10,20` or `@10,20,5`
    /// - Relative Polar: `@50<45`
    /// - Scalar: `25.5` or `10+5*2`
    pub fn parse_coordinate(input: &str, last_point: Option<Vec3>) -> Option<ParsedCoordInput> {
        let s = input.trim();
        let explicit_abs = s.starts_with('#');
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.is_empty() {
            return None;
        }
        if let Some(rest) = s.strip_prefix('@') {
            let origin = last_point.unwrap_or(Vec3::ZERO);
            if let Some((dist_s, ang_s)) = rest.split_once('<') {
                let dist = eval_expr(dist_s)?;
                let deg = eval_expr(ang_s)?;
                let rad = deg.to_radians();
                return Some(ParsedCoordInput::Point(Vec3::new(
                    origin.x + dist * rad.cos(),
                    origin.y + dist * rad.sin(),
                    origin.z,
                )));
            }
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.len() == 2 || parts.len() == 3 {
                let dx = eval_expr(parts[0])?;
                let dy = eval_expr(parts[1])?;
                let dz = if parts.len() == 3 {
                    eval_expr(parts[2])?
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
            let dist = eval_expr(dist_s)?;
            let deg = eval_expr(ang_s)?;
            let rad = deg.to_radians();
            // Relative polar by default when an active anchor point exists unless `#` forces absolute
            let origin = if explicit_abs {
                Vec3::ZERO
            } else {
                last_point.unwrap_or(Vec3::ZERO)
            };
            return Some(ParsedCoordInput::Point(Vec3::new(
                origin.x + dist * rad.cos(),
                origin.y + dist * rad.sin(),
                origin.z,
            )));
        }

        let parts: Vec<&str> = s.split(',').collect();
        if parts.len() == 2 || parts.len() == 3 {
            let x = eval_expr(parts[0])?;
            let y = eval_expr(parts[1])?;
            let z = if parts.len() == 3 {
                eval_expr(parts[2])?
            } else {
                0.0
            };
            return Some(ParsedCoordInput::Point(Vec3::new(x, y, z)));
        }

        eval_expr(s).map(ParsedCoordInput::Scalar)
    }

    /// Evaluates CAD arithmetic expressions (`=`, `+`, `-`, `*`, `/`, `^`, `( )`, `pi`, `e`,
    /// `sqrt`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `abs`, `round`, `floor`, `ceil`, `ln`, `exp`, `min`, `max`).
    pub fn eval_numeric(input: &str) -> Option<f64> {
        eval_expr(input)
    }
}

fn eval_expr(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    let trimmed = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = trimmed.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    let bytes = trimmed.as_bytes();
    let mut pos = 0usize;
    let val = parse_add_sub(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], p: &mut usize) {
    while *p < b.len() && b[*p].is_ascii_whitespace() {
        *p += 1;
    }
}

fn parse_add_sub(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut lhs = parse_mul_div(b, p)?;
    loop {
        skip_ws(b, p);
        if *p >= b.len() {
            break;
        }
        match b[*p] {
            b'+' => {
                *p += 1;
                lhs += parse_mul_div(b, p)?;
            }
            b'-' => {
                *p += 1;
                lhs -= parse_mul_div(b, p)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul_div(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut lhs = parse_power(b, p)?;
    loop {
        skip_ws(b, p);
        if *p >= b.len() {
            break;
        }
        match b[*p] {
            b'*' => {
                *p += 1;
                lhs *= parse_power(b, p)?;
            }
            b'/' => {
                *p += 1;
                let rhs = parse_power(b, p)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                lhs /= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_power(b: &[u8], p: &mut usize) -> Option<f64> {
    let base = parse_unary(b, p)?;
    skip_ws(b, p);
    if *p < b.len() && b[*p] == b'^' {
        *p += 1;
        let exp = parse_power(b, p)?;
        let res = base.powf(exp);
        return res.is_finite().then_some(res);
    }
    Some(base)
}

fn parse_unary(b: &[u8], p: &mut usize) -> Option<f64> {
    skip_ws(b, p);
    if *p < b.len() && b[*p] == b'-' {
        *p += 1;
        return Some(-parse_unary(b, p)?);
    }
    if *p < b.len() && b[*p] == b'+' {
        *p += 1;
        return parse_unary(b, p);
    }
    parse_primary(b, p)
}

fn parse_primary(b: &[u8], p: &mut usize) -> Option<f64> {
    skip_ws(b, p);
    if *p >= b.len() {
        return None;
    }
    if b[*p] == b'(' {
        *p += 1;
        let v = parse_add_sub(b, p)?;
        skip_ws(b, p);
        if *p < b.len() && b[*p] == b')' {
            *p += 1;
            return Some(v);
        }
        return None;
    }
    let start = *p;
    if b[*p].is_ascii_alphabetic() {
        while *p < b.len() && b[*p].is_ascii_alphanumeric() {
            *p += 1;
        }
        let ident = std::str::from_utf8(&b[start..*p]).ok()?.to_ascii_lowercase();
        if ident == "pi" {
            return Some(std::f64::consts::PI);
        }
        if ident == "e" {
            return Some(std::f64::consts::E);
        }
        skip_ws(b, p);
        if *p < b.len() && b[*p] == b'(' {
            *p += 1;
            let arg1 = parse_add_sub(b, p)?;
            skip_ws(b, p);
            let arg2 = if *p < b.len() && b[*p] == b',' {
                *p += 1;
                Some(parse_add_sub(b, p)?)
            } else {
                None
            };
            skip_ws(b, p);
            if *p < b.len() && b[*p] == b')' {
                *p += 1;
                return match (ident.as_str(), arg2) {
                    ("sqrt", None) => (arg1 >= 0.0).then(|| arg1.sqrt()),
                    ("sin", None) => Some(arg1.to_radians().sin()),
                    ("cos", None) => Some(arg1.to_radians().cos()),
                    ("tan", None) => Some(arg1.to_radians().tan()),
                    ("asin", None) => ((-1.0..=1.0).contains(&arg1)).then(|| arg1.asin().to_degrees()),
                    ("acos", None) => ((-1.0..=1.0).contains(&arg1)).then(|| arg1.acos().to_degrees()),
                    ("atan", None) => Some(arg1.atan().to_degrees()),
                    ("atan2", Some(x)) => Some(arg1.atan2(x).to_degrees()),
                    ("abs", None) => Some(arg1.abs()),
                    ("round", None) => Some(arg1.round()),
                    ("floor", None) => Some(arg1.floor()),
                    ("ceil", None) => Some(arg1.ceil()),
                    ("ln", None) => (arg1 > 0.0).then(|| arg1.ln()),
                    ("exp", None) => {
                        let r = arg1.exp();
                        r.is_finite().then_some(r)
                    }
                    ("min", Some(b2)) => Some(arg1.min(b2)),
                    ("max", Some(b2)) => Some(arg1.max(b2)),
                    ("pow", Some(b2)) => {
                        let r = arg1.powf(b2);
                        r.is_finite().then_some(r)
                    }
                    _ => None,
                };
            }
        }
        return None;
    }
    while *p < b.len() && (b[*p].is_ascii_digit() || b[*p] == b'.') {
        *p += 1;
    }
    if *p == start {
        return None;
    }
    std::str::from_utf8(&b[start..*p]).ok()?.parse::<f64>().ok()
}

const CATALOG: &[StudioCommandEntry] = &[
    // File
    StudioCommandEntry { id: "action:new", target: "NEW", label: "New Drawing", category: "File", aliases: &["QNEW"], shortcut: "Ctrl+N", description: "Create a new blank CAD drawing tab" },
    StudioCommandEntry { id: "action:open", target: "OPEN", label: "Open DXF / DWG", category: "File", aliases: &["IMPORT"], shortcut: "Ctrl+O", description: "Open a DXF or DWG drawing from disk" },
    StudioCommandEntry { id: "action:save", target: "SAVE", label: "Save DXF (ASCII)", category: "File", aliases: &["QSAVE"], shortcut: "Ctrl+S", description: "Save the active drawing as ASCII DXF" },
    StudioCommandEntry { id: "action:save-as", target: "SAVEAS", label: "Save Drawing As...", category: "File", aliases: &[], shortcut: "Ctrl+Shift+S", description: "Save the active drawing to a new file path" },
    StudioCommandEntry { id: "action:save-all", target: "SAVEALL", label: "Save All Drawings", category: "File", aliases: &[], shortcut: "", description: "Save all modified open drawings with file paths" },
    StudioCommandEntry { id: "action:save-binary", target: "SAVEBIN", label: "Save DXF (Binary)", category: "File", aliases: &["SAVEBINARY"], shortcut: "", description: "Save the active drawing as Binary DXF" },
    StudioCommandEntry { id: "action:save-r12", target: "SAVER12", label: "Save DXF (R12)", category: "File", aliases: &["R12"], shortcut: "", description: "Export the active drawing as R12 ASCII DXF" },
    StudioCommandEntry { id: "action:plot", target: "PLOT", label: "Plot / Print Drawing", category: "File", aliases: &["PRINT"], shortcut: "Ctrl+P", description: "Open Plot & Page Setup dialog to export or print the active drawing" },
    StudioCommandEntry { id: "action:page-setup", target: "PAGESETUP", label: "Page Setup Manager", category: "File", aliases: &[], shortcut: "", description: "Configure paper size, orientation, scale, and plot style" },
    StudioCommandEntry { id: "action:dwgprops", target: "DWGPROPS", label: "Drawing Properties", category: "File", aliases: &["PROPS"], shortcut: "", description: "Inspect and edit drawing metadata, title, author, and statistics" },
    StudioCommandEntry { id: "action:export-dwg", target: "EXPORTDWG", label: "Export DWG", category: "File", aliases: &["DWG"], shortcut: "", description: "Export active drawing to DWG via configured converter" },
    StudioCommandEntry { id: "action:export-svg", target: "EXPORTSVG", label: "Export SVG", category: "File", aliases: &["SVG"], shortcut: "", description: "Export current viewport scene to SVG" },
    StudioCommandEntry { id: "action:export-png", target: "EXPORTPNG", label: "Export PNG Image", category: "File", aliases: &["PNG"], shortcut: "", description: "Export current viewport to a PNG image via ProGPU or Skia rasterizer" },
    StudioCommandEntry { id: "action:export-json", target: "EXPORTJSON", label: "Export Snapshot JSON", category: "File", aliases: &["JSON"], shortcut: "", description: "Export shadow graph snapshot as structured JSON" },
    StudioCommandEntry { id: "action:close", target: "CLOSE", label: "Close Drawing", category: "File", aliases: &["CLOSEWIN"], shortcut: "Ctrl+W", description: "Close the active drawing tab" },
    StudioCommandEntry { id: "action:close-others", target: "CLOSEALLOTHER", label: "Close Other Drawings", category: "File", aliases: &[], shortcut: "", description: "Close all drawing tabs except the active one" },
    StudioCommandEntry { id: "action:close-all", target: "CLOSEALL", label: "Close All Drawings", category: "File", aliases: &[], shortcut: "", description: "Close all open drawing tabs" },
    StudioCommandEntry { id: "action:demo", target: "DEMO", label: "Open Sample Drawing", category: "File", aliases: &["SAMPLE"], shortcut: "", description: "Open a built-in CAD sample drawing" },

    // History & Clipboard
    StudioCommandEntry { id: "action:undo", target: "UNDO", label: "Undo", category: "History", aliases: &["U"], shortcut: "Ctrl+Z", description: "Undo the last drawing edit" },
    StudioCommandEntry { id: "action:redo", target: "REDO", label: "Redo", category: "History", aliases: &[], shortcut: "Ctrl+Y", description: "Redo the previously undone edit" },
    StudioCommandEntry { id: "action:oops", target: "OOPS", label: "Restore Last Erased", category: "History", aliases: &[], shortcut: "", description: "Restore objects removed by the most recent ERASE command" },
    StudioCommandEntry { id: "action:copyclip", target: "COPYCLIP", label: "Copy to Clipboard", category: "Clipboard", aliases: &[], shortcut: "Ctrl+C", description: "Copy selected entities to the CAD clipboard" },
    StudioCommandEntry { id: "action:cutclip", target: "CUTCLIP", label: "Cut to Clipboard", category: "Clipboard", aliases: &[], shortcut: "Ctrl+X", description: "Cut selected entities to the CAD clipboard" },
    StudioCommandEntry { id: "action:copybase", target: "COPYBASE", label: "Copy with Base Point", category: "Clipboard", aliases: &[], shortcut: "Ctrl+Shift+C", description: "Copy selected entities with an explicit base point" },
    StudioCommandEntry { id: "action:pasteclip", target: "PASTECLIP", label: "Paste from Clipboard", category: "Clipboard", aliases: &[], shortcut: "Ctrl+V", description: "Paste copied entities at the current cursor or coordinate" },

    // Navigate
    StudioCommandEntry { id: "action:zoom", target: "ZOOM", label: "Zoom (All/Extents/Prev/Win/Factor)", category: "Navigate", aliases: &["Z"], shortcut: "", description: "Zoom viewport: Z E (Extents), Z W (Window), Z P (Previous), Z I/O, or Z 2x" },
    StudioCommandEntry { id: "action:fit", target: "ZOOMEXTENTS", label: "Zoom Extents", category: "Navigate", aliases: &["ZE", "FIT"], shortcut: "", description: "Fit all visible drawing entities in viewport" },
    StudioCommandEntry { id: "action:zoom-in", target: "ZOOMIN", label: "Zoom In", category: "Navigate", aliases: &["ZI"], shortcut: "", description: "Zoom viewport in by 25%" },
    StudioCommandEntry { id: "action:zoom-out", target: "ZOOMOUT", label: "Zoom Out", category: "Navigate", aliases: &["ZO"], shortcut: "", description: "Zoom viewport out by 20%" },
    StudioCommandEntry { id: "action:zoom-window", target: "ZOOMWINDOW", label: "Zoom Window", category: "Navigate", aliases: &["ZW"], shortcut: "", description: "Zoom to a dragged rectangular window" },
    StudioCommandEntry { id: "action:pan", target: "PAN", label: "Pan", category: "Navigate", aliases: &["P"], shortcut: "", description: "Pan the drawing viewport" },
    StudioCommandEntry { id: "action:regen", target: "REGEN", label: "Regenerate Drawing", category: "Navigate", aliases: &["RE", "REGENALL"], shortcut: "", description: "Rebuild CAD scene and render cache" },
    StudioCommandEntry { id: "action:redraw", target: "REDRAW", label: "Redraw Viewport", category: "Navigate", aliases: &["R", "REDRAWALL"], shortcut: "", description: "Refresh viewport display and clear transient markers" },
    StudioCommandEntry { id: "action:select-all", target: "SELECTALL", label: "Select All", category: "Navigate", aliases: &["AI_SELALL"], shortcut: "Ctrl+A", description: "Select all visible entities in the current layout" },
    StudioCommandEntry { id: "action:select-similar", target: "SELECTSIMILAR", label: "Select Similar", category: "Navigate", aliases: &[], shortcut: "", description: "Select all entities matching the selected object's type and layer" },

    // Draw
    StudioCommandEntry { id: "command:SELECT", target: "SELECT", label: "Select", category: "Draw", aliases: &["SEL", "ESC"], shortcut: "Esc", description: "Return to selection pointer tool" },
    StudioCommandEntry { id: "command:LINE", target: "LINE", label: "Line", category: "Draw", aliases: &["L"], shortcut: "", description: "Draw straight line segments from point to point (U to undo, C to close)" },
    StudioCommandEntry { id: "command:PLINE", target: "PLINE", label: "Polyline", category: "Draw", aliases: &["PL", "POLYLINE"], shortcut: "", description: "Draw connected 2D polyline segments (Enter to finish, C to close, U to undo vertex)" },
    StudioCommandEntry { id: "command:RECTANG", target: "RECTANG", label: "Rectangle", category: "Draw", aliases: &["REC", "RECT"], shortcut: "", description: "Draw a closed rectangular polyline from two corners" },
    StudioCommandEntry { id: "command:POLYGON", target: "POLYGON", label: "Polygon", category: "Draw", aliases: &["POL"], shortcut: "", description: "Draw a regular N-sided polygon from center and radius" },
    StudioCommandEntry { id: "command:CIRCLE", target: "CIRCLE", label: "Circle", category: "Draw", aliases: &["C"], shortcut: "", description: "Draw a circle from center point and radius or diameter" },
    StudioCommandEntry { id: "command:ARC", target: "ARC", label: "Arc (3-Point)", category: "Draw", aliases: &["A"], shortcut: "", description: "Draw an arc through three points" },
    StudioCommandEntry { id: "command:ELLIPSE", target: "ELLIPSE", label: "Ellipse", category: "Draw", aliases: &["EL"], shortcut: "", description: "Draw an ellipse from center, major axis, and minor radius" },
    StudioCommandEntry { id: "command:SPLINE", target: "SPLINE", label: "Spline (Fit)", category: "Draw", aliases: &["SPL"], shortcut: "", description: "Draw a smooth curve through fit points (Enter to finish)" },
    StudioCommandEntry { id: "command:POINT", target: "POINT", label: "Point", category: "Draw", aliases: &["PO"], shortcut: "", description: "Place point markers at clicked coordinates" },
    StudioCommandEntry { id: "command:HATCH", target: "HATCH", label: "Hatch", category: "Hatch", aliases: &["H", "BHATCH"], shortcut: "", description: "Create a hatch pattern over selected boundaries or region" },
    StudioCommandEntry { id: "command:HATCHPOLY", target: "HATCHPOLY", label: "Polygon Hatch", category: "Hatch", aliases: &["HP"], shortcut: "", description: "Pick vertices of a closed polygon to fill with the active hatch pattern" },
    StudioCommandEntry { id: "command:HATCHEDIT", target: "HATCHEDIT", label: "Edit Hatch Pattern", category: "Hatch", aliases: &["HE"], shortcut: "", description: "Apply active hatch pattern, scale, and angle to selected hatch" },

    // Annotate
    StudioCommandEntry { id: "command:TEXT", target: "TEXT", label: "Single-Line Text", category: "Annotate", aliases: &["T", "DT", "DTEXT"], shortcut: "", description: "Place single-line DXF text at a point" },
    StudioCommandEntry { id: "command:MTEXT", target: "MTEXT", label: "Multiline Text", category: "Annotate", aliases: &["MT"], shortcut: "", description: "Place multiline formatted MText at a point" },
    StudioCommandEntry { id: "command:DIMLINEAR", target: "DIMLINEAR", label: "Linear Dimension", category: "Annotate", aliases: &["DLI"], shortcut: "", description: "Create a horizontal or vertical linear dimension" },
    StudioCommandEntry { id: "command:DIMALIGNED", target: "DIMALIGNED", label: "Aligned Dimension", category: "Annotate", aliases: &["DAL"], shortcut: "", description: "Create an aligned linear dimension between two points" },
    StudioCommandEntry { id: "command:DIMANGULAR", target: "DIMANGULAR", label: "Angular Dimension", category: "Annotate", aliases: &["DAN"], shortcut: "", description: "Measure and annotate the angle between three points" },
    StudioCommandEntry { id: "command:DIMRADIUS", target: "DIMRADIUS", label: "Radius Dimension", category: "Annotate", aliases: &["DRA"], shortcut: "", description: "Create a radial dimension from center to arc/circle" },
    StudioCommandEntry { id: "command:DIMDIAMETER", target: "DIMDIAMETER", label: "Diameter Dimension", category: "Annotate", aliases: &["DDI"], shortcut: "", description: "Create a diametric dimension across a circle" },
    StudioCommandEntry { id: "action:dimstyle", target: "DIMSTYLE", label: "Dimension Style Manager", category: "Annotate", aliases: &["D", "DDIM"], shortcut: "", description: "Configure dimension scale, text height, arrow size, and precision" },
    StudioCommandEntry { id: "action:textstyle", target: "STYLE", label: "Text Style Manager", category: "Annotate", aliases: &["ST", "TEXTSTYLE"], shortcut: "", description: "Configure text font, height, width factor, and style settings" },
    StudioCommandEntry { id: "action:cannoscale", target: "CANNOSCALE", label: "Annotation Scale", category: "Annotate", aliases: &["ANNOSCALE"], shortcut: "", description: "View or set current annotation scale (e.g. 1:1, 1:50)" },

    // Modify
    StudioCommandEntry { id: "command:MOVE", target: "MOVE", label: "Move", category: "Modify", aliases: &["M"], shortcut: "", description: "Move selected entities by a displacement vector" },
    StudioCommandEntry { id: "command:COPY", target: "COPY", label: "Copy", category: "Modify", aliases: &["CO", "CP"], shortcut: "", description: "Duplicate selected entities by a displacement vector" },
    StudioCommandEntry { id: "command:STRETCH", target: "STRETCH", label: "Stretch", category: "Modify", aliases: &["S"], shortcut: "", description: "Stretch vertices inside a crossing window by a displacement vector" },
    StudioCommandEntry { id: "command:ROTATE", target: "ROTATE", label: "Rotate", category: "Modify", aliases: &["RO"], shortcut: "", description: "Rotate selected entities around a base point" },
    StudioCommandEntry { id: "command:SCALE", target: "SCALE", label: "Scale", category: "Modify", aliases: &["SC"], shortcut: "", description: "Scale selected entities from a base point" },
    StudioCommandEntry { id: "command:MIRROR", target: "MIRROR", label: "Mirror", category: "Modify", aliases: &["MI"], shortcut: "", description: "Mirror selected entities across a line defined by two points" },
    StudioCommandEntry { id: "command:OFFSET", target: "OFFSET", label: "Offset", category: "Modify", aliases: &["O"], shortcut: "", description: "Create parallel lines or concentric circles at an offset distance" },
    StudioCommandEntry { id: "command:TRIM", target: "TRIM", label: "Trim", category: "Modify", aliases: &["TR"], shortcut: "", description: "Trim a line segment to the nearest intersecting boundary" },
    StudioCommandEntry { id: "command:EXTEND", target: "EXTEND", label: "Extend", category: "Modify", aliases: &["EX"], shortcut: "", description: "Extend a line segment to meet the nearest boundary edge" },
    StudioCommandEntry { id: "command:FILLET", target: "FILLET", label: "Fillet", category: "Modify", aliases: &["F"], shortcut: "", description: "Round or join corners between two lines with tangent fillet arc" },
    StudioCommandEntry { id: "command:CHAMFER", target: "CHAMFER", label: "Chamfer", category: "Modify", aliases: &["CHA"], shortcut: "", description: "Bevel the corner between two lines by chamfer distances" },
    StudioCommandEntry { id: "command:ARRAY", target: "ARRAY", label: "Rectangular Array", category: "Modify", aliases: &["AR", "ARRAYRECT"], shortcut: "", description: "Distribute copies of selected entities into rows and columns" },
    StudioCommandEntry { id: "command:ARRAYPOLAR", target: "ARRAYPOLAR", label: "Polar Array", category: "Modify", aliases: &[], shortcut: "", description: "Distribute copies of selected entities evenly around a center point" },
    StudioCommandEntry { id: "command:BREAK", target: "BREAK", label: "Break", category: "Modify", aliases: &["BR"], shortcut: "", description: "Break a line between two picked points" },
    StudioCommandEntry { id: "command:BREAKATPOINT", target: "BREAKATPOINT", label: "Break at Point", category: "Modify", aliases: &["BRP"], shortcut: "", description: "Split a line into two segments at a single picked point" },
    StudioCommandEntry { id: "command:JOIN", target: "JOIN", label: "Join", category: "Modify", aliases: &["J"], shortcut: "", description: "Join selected connected lines into a single polyline" },
    StudioCommandEntry { id: "command:EXPLODE", target: "EXPLODE", label: "Explode", category: "Modify", aliases: &["X"], shortcut: "", description: "Explode selected polylines, blocks, or hatches into individual entities" },
    StudioCommandEntry { id: "command:MATCHPROP", target: "MATCHPROP", label: "Match Properties", category: "Modify", aliases: &["MA"], shortcut: "", description: "Match layer, color, linetype, and lineweight of selected entities" },
    StudioCommandEntry { id: "command:QSELECT", target: "QSELECT", label: "Quick Select", category: "Modify", aliases: &["QUICKSELECT"], shortcut: "", description: "Select all entities matching the selected entity's type or layer" },
    StudioCommandEntry { id: "command:ERASE", target: "ERASE", label: "Erase Selection", category: "Modify", aliases: &["E", "DEL", "DELETE"], shortcut: "Del", description: "Delete the currently selected entities" },

    // Measure & Inquiry
    StudioCommandEntry { id: "command:DIST", target: "DIST", label: "Measure Distance", category: "Measure", aliases: &["DI"], shortcut: "", description: "Measure distance, angle, and delta between two points" },
    StudioCommandEntry { id: "command:AREA", target: "AREA", label: "Measure Area", category: "Measure", aliases: &["AA"], shortcut: "", description: "Measure enclosed polygon area and perimeter" },
    StudioCommandEntry { id: "command:ID", target: "ID", label: "Identify Point (ID)", category: "Measure", aliases: &[], shortcut: "", description: "Display X, Y, Z coordinates of the current or specified point" },
    StudioCommandEntry { id: "command:LIST", target: "LIST", label: "List Object Properties", category: "Measure", aliases: &["LI", "LS"], shortcut: "", description: "Print full geometry, layer, color, length, and area report for selection" },
    StudioCommandEntry { id: "command:CAL", target: "CAL", label: "Geometry Calculator", category: "Measure", aliases: &["CALC"], shortcut: "", description: "Evaluate CAD mathematical expressions (sin, cos, sqrt, pi, ^, etc.)" },

    // Layers & Resources
    StudioCommandEntry { id: "action:layers", target: "LAYER", label: "Layer Manager", category: "Resources", aliases: &["LA", "LAYERS"], shortcut: "", description: "Open the Layer Manager palette" },
    StudioCommandEntry { id: "action:layer-isolate", target: "LAYISO", label: "Isolate Selected Layers", category: "Resources", aliases: &["ISOLATE"], shortcut: "", description: "Hide or lock all layers except those of the current selection" },
    StudioCommandEntry { id: "action:layer-unisolate", target: "LAYUNISO", label: "Unisolate Layers", category: "Resources", aliases: &["UNISOLATE"], shortcut: "", description: "Restore visibility of previously isolated layers" },
    StudioCommandEntry { id: "action:layoff", target: "LAYOFF", label: "Turn Off Layer", category: "Resources", aliases: &[], shortcut: "", description: "Turn off the layer of selected objects or a named layer" },
    StudioCommandEntry { id: "action:layon", target: "LAYON", label: "Turn On All Layers", category: "Resources", aliases: &[], shortcut: "", description: "Turn on every layer in the drawing" },
    StudioCommandEntry { id: "action:layfrz", target: "LAYFRZ", label: "Freeze Layer", category: "Resources", aliases: &[], shortcut: "", description: "Freeze the layer of selected objects or a named layer" },
    StudioCommandEntry { id: "action:laythw", target: "LAYTHW", label: "Thaw All Layers", category: "Resources", aliases: &[], shortcut: "", description: "Thaw every frozen layer in the drawing" },
    StudioCommandEntry { id: "action:laylck", target: "LAYLCK", label: "Lock Layer", category: "Resources", aliases: &[], shortcut: "", description: "Lock the layer of selected objects or a named layer" },
    StudioCommandEntry { id: "action:layulk", target: "LAYULK", label: "Unlock All Layers", category: "Resources", aliases: &[], shortcut: "", description: "Unlock the selected layer or all locked layers" },
    StudioCommandEntry { id: "action:laymcur", target: "LAYMCUR", label: "Make Object's Layer Current", category: "Resources", aliases: &[], shortcut: "", description: "Set current layer to the layer of the selected object" },
    StudioCommandEntry { id: "action:layer-states", target: "LAYERSTATE", label: "Layer States & LAS", category: "Resources", aliases: &["LAS"], shortcut: "", description: "Capture, restore, import, or export .las layer states" },
    StudioCommandEntry { id: "action:linetype", target: "LINETYPE", label: "Linetype Manager", category: "Resources", aliases: &["LT", "LTYPE"], shortcut: "", description: "Open Linetype Manager and configure dash scale" },
    StudioCommandEntry { id: "action:ltscale", target: "LTSCALE", label: "Linetype Scale", category: "Resources", aliases: &["LTS"], shortcut: "", description: "Set global linetype dash pattern scale factor" },
    StudioCommandEntry { id: "action:font", target: "LOADFONT", label: "Load SHX Font", category: "Resources", aliases: &["SHX"], shortcut: "", description: "Load a compiled .shx/.shp vector font" },
    StudioCommandEntry { id: "action:layout", target: "LAYOUT", label: "Manage Layouts", category: "Resources", aliases: &[], shortcut: "", description: "Create, switch, rename, or delete paper-space layouts" },
    StudioCommandEntry { id: "action:mspace", target: "MSPACE", label: "Model Space", category: "Resources", aliases: &["MS"], shortcut: "", description: "Switch active viewport to Model space" },
    StudioCommandEntry { id: "action:pspace", target: "PSPACE", label: "Paper Space", category: "Resources", aliases: &["PS"], shortcut: "", description: "Switch active viewport to Paper space layout" },

    // Blocks & Attributes
    StudioCommandEntry { id: "action:blocks", target: "BLOCKS", label: "Blocks Palette", category: "Blocks", aliases: &[], shortcut: "", description: "Open the Block Library and Editor palette" },
    StudioCommandEntry { id: "command:BLOCK", target: "BLOCK", label: "Create Block", category: "Blocks", aliases: &["B"], shortcut: "", description: "Create a named block definition from selection" },
    StudioCommandEntry { id: "command:INSERT", target: "INSERT", label: "Insert Block", category: "Blocks", aliases: &["I", "-INSERT"], shortcut: "", description: "Insert a block instance into the drawing" },
    StudioCommandEntry { id: "action:block-edit", target: "BEDIT", label: "Edit Block Definition", category: "Blocks", aliases: &["BE"], shortcut: "", description: "Open the active block in the Block Editor" },
    StudioCommandEntry { id: "action:block-save", target: "BSAVE", label: "Save Block Edits", category: "Blocks", aliases: &[], shortcut: "", description: "Save changes and exit the Block Editor" },
    StudioCommandEntry { id: "action:block-close", target: "BCLOSE", label: "Close Block Editor", category: "Blocks", aliases: &[], shortcut: "", description: "Close the Block Editor" },
    StudioCommandEntry { id: "action:block-rename", target: "BLOCKRENAME", label: "Rename Block", category: "Blocks", aliases: &[], shortcut: "", description: "Rename an existing block definition" },
    StudioCommandEntry { id: "action:block-redefine", target: "BLOCKREDEFINE", label: "Redefine Block", category: "Blocks", aliases: &[], shortcut: "", description: "Redefine a block from current selection" },
    StudioCommandEntry { id: "action:battman", target: "BATTMAN", label: "Block Attribute Manager", category: "Blocks", aliases: &[], shortcut: "", description: "Inspect and edit block attribute definitions" },
    StudioCommandEntry { id: "action:attdef", target: "ATTDEF", label: "Define Attribute", category: "Blocks", aliases: &["ATT"], shortcut: "", description: "Create a new attribute definition" },
    StudioCommandEntry { id: "action:eattedit", target: "EATTEDIT", label: "Edit Insert Attributes", category: "Blocks", aliases: &["ATTEDIT", "ATE"], shortcut: "", description: "Edit attribute values on selected block insert" },
    StudioCommandEntry { id: "action:attribute-sync", target: "ATTSYNC", label: "Synchronize Attributes", category: "Blocks", aliases: &[], shortcut: "", description: "Synchronize block insert attributes with definitions" },

    // Scripting & System Variables
    StudioCommandEntry { id: "action:script", target: "SCRIPT", label: "Run Script (.scr)", category: "Scripting", aliases: &["SCR"], shortcut: "", description: "Open Script Runner or execute a CAD .scr script file" },
    StudioCommandEntry { id: "action:rscript", target: "RSCRIPT", label: "Repeat Script", category: "Scripting", aliases: &[], shortcut: "", description: "Restart the current .scr script from line 1" },
    StudioCommandEntry { id: "action:resume", target: "RESUME", label: "Resume Paused Script", category: "Scripting", aliases: &[], shortcut: "", description: "Continue executing a paused .scr script session" },
    StudioCommandEntry { id: "action:delay", target: "DELAY", label: "Script Delay (ms)", category: "Scripting", aliases: &[], shortcut: "", description: "Pause script execution for a specified duration in milliseconds" },
    StudioCommandEntry { id: "action:setvar", target: "SETVAR", label: "Set System Variable", category: "Scripting", aliases: &["SET"], shortcut: "", description: "Inspect, list (? pattern), or modify CAD system variables" },
    StudioCommandEntry { id: "action:sysvdlg", target: "SYSVDLG", label: "System Variables Editor", category: "Scripting", aliases: &["SYSVARS"], shortcut: "", description: "Open interactive System Variables inspector and editor modal" },

    // Graph, References, Previews, Workflows & Inspect
    StudioCommandEntry { id: "action:properties", target: "PROPERTIES", label: "Properties Inspector", category: "Inspect", aliases: &["PR", "MO"], shortcut: "Ctrl+1", description: "Show the Properties Inspector palette" },
    StudioCommandEntry { id: "action:properties-close", target: "PROPERTIESCLOSE", label: "Hide Properties Palette", category: "Inspect", aliases: &[], shortcut: "", description: "Close the Properties Inspector palette" },
    StudioCommandEntry { id: "action:quickprops", target: "QUICKPROPERTIES", label: "Toggle Quick Properties", category: "Inspect", aliases: &["QP"], shortcut: "", description: "Toggle floating Quick Properties inspector near selection" },
    StudioCommandEntry { id: "action:explorer", target: "EXPLORER", label: "Object Explorer & Resources", category: "Inspect", aliases: &["OBJEXP"], shortcut: "", description: "Show the Drawing Object Explorer and Resources palette" },
    StudioCommandEntry { id: "action:graph", target: "GRAPH", label: "Topology Graph", category: "Graph", aliases: &["TOPOLOGY"], shortcut: "", description: "Open the Topology Graph analysis palette" },
    StudioCommandEntry { id: "action:references", target: "REFERENCES", label: "Reference Dependency Graph", category: "Graph", aliases: &["REFGRAPH"], shortcut: "", description: "Open the Object Reference Dependency Graph palette" },
    StudioCommandEntry { id: "action:graph-overlay", target: "GRAPHOVERLAY", label: "Toggle Topology Overlay", category: "Graph", aliases: &[], shortcut: "", description: "Show or hide the topology graph overlay on the canvas" },
    StudioCommandEntry { id: "action:health", target: "AUDIT", label: "Drawing Health & Audit", category: "Inspect", aliases: &["HEALTH"], shortcut: "", description: "Analyze drawing for duplicates, tiny gaps, and integrity issues" },
    StudioCommandEntry { id: "action:purge", target: "PURGE", label: "Purge Unused Objects", category: "Inspect", aliases: &["PU"], shortcut: "", description: "Remove unused layers/blocks/linetypes/styles" },
    StudioCommandEntry { id: "action:edit-previews", target: "EDITPREVIEWS", label: "Edit Previews", category: "Inspect", aliases: &["PREVIEWS"], shortcut: "", description: "Inspect, diff, apply, or discard pending edit previews" },
    StudioCommandEntry { id: "action:workflows", target: "WORKFLOWS", label: "Workflow Recorder & Replay", category: "Inspect", aliases: &["RECORDER"], shortcut: "", description: "Record, export (.scr / JSON), and replay deterministic CAD workflows" },
    StudioCommandEntry { id: "action:diagnostics", target: "DIAGNOSTICS", label: "Render Diagnostics", category: "Inspect", aliases: &["DIAG"], shortcut: "", description: "Inspect render diagnostics, font coverage, and telemetry" },

    // Disciplines & Symbols
    StudioCommandEntry { id: "action:symbols", target: "SYMBOLS", label: "Discipline Symbol Palette", category: "Modules", aliases: &["SYM"], shortcut: "", description: "Open the P&ID / Electrical / Piping symbol catalog" },
    StudioCommandEntry { id: "action:modules", target: "MODULES", label: "Discipline Modules", category: "Modules", aliases: &["PID", "ELECTRICAL", "PIPING"], shortcut: "", description: "Open Discipline Modules (Schedules, Validation, Connectivity)" },

    // Agents & MCP
    StudioCommandEntry { id: "action:agents", target: "AGENTS", label: "Shadow AI Agent & MCP", category: "Agents", aliases: &["AI", "MCP"], shortcut: "", description: "Open the Shadow AI Agent, MCP tools, and Approvals palette" },

    // Workspace & Chrome
    StudioCommandEntry { id: "action:workspaces", target: "WORKSPACE", label: "Workspaces & Snapshots", category: "Workspace", aliases: &["WSSAVE", "SNAPSHOT"], shortcut: "", description: "Manage drawing snapshot branches and UI workspace layouts" },
    StudioCommandEntry { id: "action:command-search", target: "CMDSEARCH", label: "Search Commands", category: "Workspace", aliases: &[], shortcut: "Ctrl+K", description: "Open fuzzy command palette search" },
    StudioCommandEntry { id: "action:palette", target: "PALETTES", label: "Show / Hide Palettes", category: "Workspace", aliases: &["HIDEPALETTES", "SHOWPALETTES"], shortcut: "Ctrl+Shift+H", description: "Toggle visibility of the docked palette sidebar" },
    StudioCommandEntry { id: "action:dock", target: "DOCK", label: "Toggle Palette Dock Side", category: "Workspace", aliases: &[], shortcut: "", description: "Switch docked palettes between left, right, or dual dock" },
    StudioCommandEntry { id: "action:dock-reset", target: "DOCKRESET", label: "Reset Dock Layout", category: "Workspace", aliases: &[], shortcut: "", description: "Restore default docked panels and viewport split" },
    StudioCommandEntry { id: "action:clean", target: "CLEANSCREEN", label: "Clean Screen", category: "Workspace", aliases: &["CLEANSCREENON", "CLEANSCREENOFF"], shortcut: "Ctrl+0", description: "Maximize canvas by hiding ribbon and palettes" },
    StudioCommandEntry { id: "action:ribbon-cycle", target: "RIBBON", label: "Cycle Ribbon Display", category: "Workspace", aliases: &["RIBBONCLOSE"], shortcut: "", description: "Cycle ribbon display mode" },
    StudioCommandEntry { id: "action:menubar", target: "MENUBAR", label: "Toggle Classic Menu Bar", category: "Workspace", aliases: &[], shortcut: "", description: "Show or hide the classic CAD menu bar" },
    StudioCommandEntry { id: "action:lockui", target: "LOCKUI", label: "Lock Interface Layout", category: "Workspace", aliases: &[], shortcut: "", description: "Lock or unlock palette and ribbon layout" },
    StudioCommandEntry { id: "action:viewcube", target: "VIEWCUBE", label: "Toggle ViewCube", category: "Workspace", aliases: &[], shortcut: "", description: "Show or hide the viewport orientation cube" },
    StudioCommandEntry { id: "action:navbar", target: "NAVBAR", label: "Toggle Navigation Bar", category: "Workspace", aliases: &[], shortcut: "", description: "Show or hide the viewport navigation bar" },
    StudioCommandEntry { id: "action:ucsicon", target: "UCSICON", label: "Toggle UCS Icon", category: "Workspace", aliases: &[], shortcut: "", description: "Show or hide the coordinate axes triad in the viewport" },
    StudioCommandEntry { id: "action:command-line", target: "COMMANDLINE", label: "Show / Hide Command Line", category: "Workspace", aliases: &["COMMANDLINEHIDE"], shortcut: "Ctrl+9", description: "Toggle the bottom command line bar" },
    StudioCommandEntry { id: "action:command-history", target: "TEXTSCR", label: "Show / Hide Command History", category: "Workspace", aliases: &["GRAPHSCR"], shortcut: "F2", description: "Toggle expanded command history text window" },
    StudioCommandEntry { id: "action:reset-ui", target: "RESETUI", label: "Reset Interface", category: "Workspace", aliases: &[], shortcut: "", description: "Restore default ribbon, palettes, dock layout, and drafting aids" },

    // Drafting Aids, Units & Help
    StudioCommandEntry { id: "action:units", target: "UNITS", label: "Drawing Units", category: "Settings", aliases: &["UN", "DDUNITS"], shortcut: "", description: "Configure linear unit format, precision, and insertion scale" },
    StudioCommandEntry { id: "action:dsettings", target: "DSETTINGS", label: "Drafting Settings", category: "Settings", aliases: &["DS", "OSNAP", "OPTIONS"], shortcut: "", description: "Configure grid, snap, ortho, polar, fillet, chamfer, and all 9 OSNAP modes" },
    StudioCommandEntry { id: "action:otrack", target: "OTRACK", label: "Object Snap Tracking", category: "Settings", aliases: &[], shortcut: "F11", description: "Toggle object snap alignment tracking guides" },
    StudioCommandEntry { id: "action:cycle", target: "CYCLE", label: "Selection Cycling", category: "Settings", aliases: &["SELECTIONCYCLING"], shortcut: "Shift+Space", description: "Toggle overlapping object selection cycling popup" },
    StudioCommandEntry { id: "action:help", target: "HELP", label: "Command Help", category: "Settings", aliases: &["?"], shortcut: "F1", description: "Show available commands and keyboard shortcuts" },
];
