use crate::studio_controller::{ActiveTool, OsnapModes, StudioController};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Value kind of a CAD system variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SysVarKind {
    Bool,
    Int,
    Float,
    Text,
}

/// Typed runtime value of a CAD system variable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SysVarValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

impl fmt::Display for SysVarValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{}", if *b { 1 } else { 0 }),
            Self::Int(v) => write!(f, "{v}"),
            Self::Float(v) => {
                if (v - v.round()).abs() < 1e-6 {
                    write!(f, "{:.1}", v)
                } else {
                    write!(f, "{:.4}", v)
                }
            }
            Self::Text(s) => write!(f, "{s}"),
        }
    }
}

/// Static catalog entry describing a standard CAD system variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SysVarEntry {
    pub name: &'static str,
    pub kind: SysVarKind,
    pub read_only: bool,
    pub category: &'static str,
    pub default_str: &'static str,
    pub description: &'static str,
}

/// Complete registry of CAD system variables (`SETVAR` / direct command-line entry).
pub struct SysVarRegistry;

impl SysVarRegistry {
    pub fn entries() -> &'static [SysVarEntry] {
        SYSVAR_CATALOG
    }

    pub fn lookup(name: &str) -> Option<&'static SysVarEntry> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        SYSVAR_CATALOG
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(trimmed))
    }

    pub fn search(query: &str, limit: usize) -> Vec<&'static SysVarEntry> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() || q == "*" {
            return SYSVAR_CATALOG.iter().take(limit).collect();
        }
        let has_wildcard = q.contains('*') || q.contains('?');
        let mut scored: Vec<(i32, usize, &'static SysVarEntry)> = Vec::new();
        for (idx, entry) in SYSVAR_CATALOG.iter().enumerate() {
            let name_l = entry.name.to_ascii_lowercase();
            let desc_l = entry.description.to_ascii_lowercase();
            let cat_l = entry.category.to_ascii_lowercase();
            let score = if has_wildcard {
                if wildcard_match(&q, &name_l) {
                    80
                } else {
                    0
                }
            } else if name_l == q {
                100
            } else if name_l.starts_with(&q) {
                75
            } else if name_l.contains(&q) {
                45
            } else if cat_l.contains(&q) || desc_l.contains(&q) {
                20
            } else {
                0
            };
            if score > 0 {
                scored.push((score, idx, entry));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, _, e)| e).collect()
    }
}

/// Case-insensitive glob matcher supporting `*` and `?`.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Converts running OSNAP flags to the standard CAD `OSMODE` integer bitmask.
/// Bit 14 (`16384`) marks OSNAP temporarily disabled while preserving active mode bits.
pub fn osnap_modes_to_osmode(osnap_on: bool, m: &OsnapModes) -> i64 {
    let mut bits = 0i64;
    if m.endpoint {
        bits |= 1;
    }
    if m.midpoint {
        bits |= 2;
    }
    if m.center {
        bits |= 4;
    }
    if m.quadrant {
        bits |= 16;
    }
    if m.intersection {
        bits |= 32;
    }
    if m.insertion {
        bits |= 64;
    }
    if m.perpendicular {
        bits |= 128;
    }
    if m.tangent {
        bits |= 256;
    }
    if m.nearest {
        bits |= 512;
    }
    if !osnap_on {
        bits |= 16384;
    }
    bits
}

/// Applies an `OSMODE` integer bitmask back onto `osnap_on` and `OsnapModes`.
pub fn apply_osmode(osmode: i64, osnap_on: &mut bool, m: &mut OsnapModes) {
    let clamped = osmode.clamp(0, 32767);
    *osnap_on = (clamped & 16384) == 0 && (clamped & 0x3FFF) != 0;
    m.endpoint = (clamped & 1) != 0;
    m.midpoint = (clamped & 2) != 0;
    m.center = (clamped & 4) != 0;
    m.quadrant = (clamped & 16) != 0;
    m.intersection = (clamped & 32) != 0;
    m.insertion = (clamped & 64) != 0;
    m.perpendicular = (clamped & 128) != 0;
    m.tangent = (clamped & 256) != 0;
    m.nearest = (clamped & 512) != 0;
}

fn parse_bool_str(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" | "y" => Some(true),
        "0" | "off" | "false" | "no" | "n" => Some(false),
        _ => None,
    }
}

fn parse_color_index(raw: &str) -> Option<i16> {
    let t = raw.trim().to_ascii_uppercase();
    match t.as_str() {
        "BYLAYER" => Some(256),
        "BYBLOCK" => Some(0),
        "RED" => Some(1),
        "YELLOW" => Some(2),
        "GREEN" => Some(3),
        "CYAN" => Some(4),
        "BLUE" => Some(5),
        "MAGENTA" => Some(6),
        "WHITE" => Some(7),
        _ => t.parse::<i16>().ok().filter(|v| (0..=256).contains(v)),
    }
}

fn format_color_index(idx: i16) -> String {
    match idx {
        256 => "BYLAYER".to_string(),
        0 => "BYBLOCK".to_string(),
        other => other.to_string(),
    }
}

impl StudioController {
    /// Reads the current value of a standard CAD system variable.
    pub fn get_sysvar(&self, name: &str) -> Option<SysVarValue> {
        let upper = name.trim().to_ascii_uppercase();
        let tab = self.active_doc();
        match upper.as_str() {
            // Drafting aids
            "GRIDMODE" => Some(SysVarValue::Bool(self.aids.grid)),
            "GRIDUNIT" => Some(SysVarValue::Float(self.aids.grid_spacing)),
            "SNAPMODE" => Some(SysVarValue::Bool(self.aids.snap)),
            "SNAPUNIT" => Some(SysVarValue::Float(self.aids.snap_spacing)),
            "ORTHOMODE" => Some(SysVarValue::Bool(self.aids.ortho)),
            "POLARMODE" => Some(SysVarValue::Bool(self.aids.polar)),
            "POLARANG" => Some(SysVarValue::Float(self.aids.polar_angle_deg)),
            "OSMODE" => Some(SysVarValue::Int(osnap_modes_to_osmode(
                self.aids.osnap,
                &self.aids.osnap_modes,
            ))),
            "AUTOSNAP" => {
                let mut bits = 0i64;
                if self.aids.osnap {
                    bits |= 1 | 2 | 4;
                }
                if self.aids.polar {
                    bits |= 8;
                }
                if self.aids.otrack {
                    bits |= 16;
                }
                if self.aids.dynamic_input {
                    bits |= 32;
                }
                Some(SysVarValue::Int(bits))
            }
            "DYNMODE" => Some(SysVarValue::Int(if self.aids.dynamic_input { 3 } else { -3 })),
            "LWDISPLAY" => Some(SysVarValue::Bool(self.aids.lineweight_display)),
            "TRANSPARENCYDISPLAY" => Some(SysVarValue::Bool(self.aids.transparency_display)),
            "SELECTIONCYCLING" => Some(SysVarValue::Int(if self.aids.selection_cycling {
                2
            } else {
                0
            })),
            "PICKBOX" => Some(SysVarValue::Int(self.pickbox_size as i64)),
            "APERTURE" => Some(SysVarValue::Int(self.aperture_size as i64)),
            "QPMODE" => Some(SysVarValue::Int(if self.quick_props_enabled { 1 } else { 0 })),
            "COORDS" => Some(SysVarValue::Int(self.coords_mode as i64)),
            "FILLMODE" => Some(SysVarValue::Bool(self.fill_mode)),

            // Drawing properties & layers
            "CLAYER" => Some(SysVarValue::Text(tab.current_layer.clone())),
            "CECOLOR" => Some(SysVarValue::Text(format_color_index(tab.current_color_index))),
            "CELTYPE" => Some(SysVarValue::Text(self.current_linetype.clone())),
            "LTSCALE" => Some(SysVarValue::Float(self.linetype_scale)),
            "CANNOSCALE" => Some(SysVarValue::Text(format_anno_scale(self.annotation_scale))),
            "LUNITS" => Some(SysVarValue::Int(units_format_to_lunits(&self.units_format))),
            "LUPREC" => Some(SysVarValue::Int(self.units_precision as i64)),
            "INSUNITS" => Some(SysVarValue::Int(self.ins_units as i64)),
            "PDMODE" => Some(SysVarValue::Int(self.pd_mode as i64)),
            "PDSIZE" => Some(SysVarValue::Float(self.pd_size)),
            "CTAB" => Some(SysVarValue::Text(tab.active_layout.clone())),
            "DWGNAME" => Some(SysVarValue::Text(tab.title.clone())),
            "DWGPREFIX" => Some(SysVarValue::Text(
                tab.file_path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            )),
            "DBMOD" => Some(SysVarValue::Int(if tab.dirty { 1 } else { 0 })),

            // Modify & Geometry
            "FILLETRAD" => Some(SysVarValue::Float(self.aids.fillet_radius)),
            "CHAMFERA" => Some(SysVarValue::Float(self.aids.chamfer_dist1)),
            "CHAMFERB" => Some(SysVarValue::Float(self.aids.chamfer_dist2)),
            "OFFSETDIST" => Some(SysVarValue::Float(self.offset_distance)),
            "POLYSIDES" => Some(SysVarValue::Int(self.aids.polygon_sides as i64)),
            "MIRRTEXT" => Some(SysVarValue::Bool(self.mirr_text)),

            // Annotation & Hatch
            "TEXTSIZE" => Some(SysVarValue::Float(self.aids.text_height)),
            "DIMSCALE" => Some(SysVarValue::Float(self.dim_scale)),
            "DIMTXT" => Some(SysVarValue::Float(self.dim_text_height)),
            "DIMASZ" => Some(SysVarValue::Float(self.dim_arrow_size)),
            "HPNAME" => Some(SysVarValue::Text(self.aids.hatch_pattern.clone())),
            "HPSCALE" => Some(SysVarValue::Float(self.aids.hatch_scale)),
            "HPANG" => Some(SysVarValue::Float(self.aids.hatch_angle_deg)),
            "ATTREQ" => Some(SysVarValue::Bool(self.aids.attreq)),

            // UI & Files
            "MENUBAR" => Some(SysVarValue::Bool(self.aids.show_menu_bar)),
            "LOCKUI" => Some(SysVarValue::Int(self.lock_ui_mask as i64)),
            "FILEDIA" => Some(SysVarValue::Bool(self.filedia)),
            "CMDACTIVE" => Some(SysVarValue::Int(if self.active_tool != ActiveTool::Select {
                1
            } else {
                0
            })),
            "LASTCMD" => Some(SysVarValue::Text(self.last_command.clone())),
            _ => None,
        }
    }

    /// Sets a standard CAD system variable with validation and side-effect sync.
    pub fn set_sysvar(&mut self, name: &str, raw_value: &str) -> Result<String, String> {
        let Some(entry) = SysVarRegistry::lookup(name) else {
            return Err(format!("Unknown system variable '{name}'."));
        };
        if entry.read_only {
            return Err(format!("System variable '{}' is read-only.", entry.name));
        }
        let raw = raw_value.trim();
        let parse_f64 = |s: &str| {
            crate::studio_command_catalog::StudioCommandCatalog::eval_numeric(s)
                .ok_or_else(|| format!("Invalid numeric value '{s}' for {}.", entry.name))
        };
        let parse_i64 = |s: &str| {
            s.parse::<i64>()
                .or_else(|_| {
                    crate::studio_command_catalog::StudioCommandCatalog::eval_numeric(s)
                        .map(|v| v.round() as i64)
                        .ok_or(())
                })
                .map_err(|_| format!("Invalid integer value '{s}' for {}.", entry.name))
        };

        match entry.name {
            "GRIDMODE" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.grid = b;
            }
            "GRIDUNIT" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("GRIDUNIT must be positive.".to_string());
                }
                self.aids.grid_spacing = v.clamp(0.01, 10000.0);
            }
            "SNAPMODE" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.snap = b;
            }
            "SNAPUNIT" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("SNAPUNIT must be positive.".to_string());
                }
                self.aids.snap_spacing = v.clamp(0.01, 10000.0);
            }
            "ORTHOMODE" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.ortho = b;
                if b {
                    self.aids.polar = false;
                }
            }
            "POLARMODE" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.polar = b;
                if b {
                    self.aids.ortho = false;
                }
            }
            "POLARANG" => {
                let v = parse_f64(raw)?;
                if !(1.0..=90.0).contains(&v) {
                    return Err("POLARANG must be between 1 and 90 degrees.".to_string());
                }
                self.aids.polar_angle_deg = v;
            }
            "OSMODE" => {
                let v = parse_i64(raw)?;
                if !(0..=32767).contains(&v) {
                    return Err("OSMODE must be between 0 and 32767.".to_string());
                }
                apply_osmode(v, &mut self.aids.osnap, &mut self.aids.osnap_modes);
            }
            "AUTOSNAP" => {
                let v = parse_i64(raw)?;
                self.aids.polar = (v & 8) != 0;
                self.aids.otrack = (v & 16) != 0;
                self.aids.dynamic_input = (v & 32) != 0;
            }
            "DYNMODE" => {
                let v = parse_i64(raw)?;
                self.aids.dynamic_input = v > 0;
            }
            "LWDISPLAY" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.lineweight_display = b;
            }
            "TRANSPARENCYDISPLAY" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.transparency_display = b;
            }
            "SELECTIONCYCLING" => {
                let v = parse_i64(raw)?;
                self.aids.selection_cycling = v > 0;
            }
            "PICKBOX" => {
                let v = parse_i64(raw)?;
                self.pickbox_size = v.clamp(1, 50) as u8;
            }
            "APERTURE" => {
                let v = parse_i64(raw)?;
                self.aperture_size = v.clamp(1, 50) as u8;
            }
            "QPMODE" => {
                let v = parse_i64(raw)?;
                self.quick_props_enabled = v > 0;
            }
            "COORDS" => {
                let v = parse_i64(raw)?;
                self.coords_mode = v.clamp(0, 3) as u8;
            }
            "FILLMODE" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.fill_mode = b;
            }
            "CLAYER" => {
                if raw.is_empty() {
                    return Err("CLAYER cannot be empty.".to_string());
                }
                let layers = self.active_doc().studio.layers();
                if let Some(existing) = layers.iter().find(|l| l.eq_ignore_ascii_case(raw)) {
                    self.active_doc_mut().current_layer = existing.clone();
                } else {
                    self.create_layer(raw, 7);
                    self.active_doc_mut().current_layer = raw.to_string();
                }
            }
            "CECOLOR" => {
                let idx = parse_color_index(raw).ok_or_else(|| {
                    "CECOLOR must be BYLAYER, BYBLOCK, color name, or 0..256.".to_string()
                })?;
                self.active_doc_mut().current_color_index = idx;
            }
            "CELTYPE" => {
                if raw.is_empty() {
                    return Err("CELTYPE cannot be empty.".to_string());
                }
                self.current_linetype = raw.to_string();
            }
            "LTSCALE" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("LTSCALE must be positive.".to_string());
                }
                self.linetype_scale = v.clamp(0.001, 10000.0);
                self.set_linetype_scale(self.linetype_scale);
            }
            "CANNOSCALE" => {
                let scale = parse_anno_scale(raw)
                    .ok_or_else(|| "CANNOSCALE expects e.g. 1:1, 1:50, 2:1, or numeric scale.".to_string())?;
                self.annotation_scale = scale;
                self.set_annotation_scale(scale);
            }
            "LUNITS" => {
                let v = parse_i64(raw)?;
                self.units_format = lunits_to_units_format(v).to_string();
            }
            "LUPREC" => {
                let v = parse_i64(raw)?;
                self.units_precision = v.clamp(0, 8) as u8;
            }
            "INSUNITS" => {
                let v = parse_i64(raw)?;
                self.ins_units = v.clamp(0, 20) as u16;
            }
            "PDMODE" => {
                let v = parse_i64(raw)?;
                self.pd_mode = v.clamp(0, 100) as i16;
            }
            "PDSIZE" => {
                let v = parse_f64(raw)?;
                self.pd_size = v;
            }
            "CTAB" => {
                if raw.is_empty() {
                    return Err("CTAB cannot be empty.".to_string());
                }
                let layouts = self.active_doc().studio.layouts();
                if let Some(found) = layouts.iter().find(|l| l.eq_ignore_ascii_case(raw)) {
                    let target = found.clone();
                    self.set_active_layout(target);
                } else {
                    return Err(format!("Layout '{raw}' does not exist."));
                }
            }
            "FILLETRAD" => {
                let v = parse_f64(raw)?;
                if v < 0.0 {
                    return Err("FILLETRAD cannot be negative.".to_string());
                }
                self.aids.fillet_radius = v;
            }
            "CHAMFERA" => {
                let v = parse_f64(raw)?;
                if v < 0.0 {
                    return Err("CHAMFERA cannot be negative.".to_string());
                }
                self.aids.chamfer_dist1 = v;
            }
            "CHAMFERB" => {
                let v = parse_f64(raw)?;
                if v < 0.0 {
                    return Err("CHAMFERB cannot be negative.".to_string());
                }
                self.aids.chamfer_dist2 = v;
            }
            "OFFSETDIST" => {
                let v = parse_f64(raw)?;
                self.offset_distance = v;
            }
            "POLYSIDES" => {
                let v = parse_i64(raw)?;
                if !(3..=64).contains(&v) {
                    return Err("POLYSIDES must be between 3 and 64.".to_string());
                }
                self.aids.polygon_sides = v as usize;
            }
            "MIRRTEXT" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.mirr_text = b;
            }
            "TEXTSIZE" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("TEXTSIZE must be positive.".to_string());
                }
                self.aids.text_height = v.clamp(0.05, 1000.0);
            }
            "DIMSCALE" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("DIMSCALE must be positive.".to_string());
                }
                self.dim_scale = v.clamp(0.01, 1000.0);
            }
            "DIMTXT" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("DIMTXT must be positive.".to_string());
                }
                self.dim_text_height = v.clamp(0.05, 1000.0);
            }
            "DIMASZ" => {
                let v = parse_f64(raw)?;
                if v < 0.0 {
                    return Err("DIMASZ cannot be negative.".to_string());
                }
                self.dim_arrow_size = v.clamp(0.0, 500.0);
            }
            "HPNAME" => {
                if raw.is_empty() {
                    return Err("HPNAME cannot be empty.".to_string());
                }
                self.aids.hatch_pattern = raw.to_ascii_uppercase();
            }
            "HPSCALE" => {
                let v = parse_f64(raw)?;
                if v <= 0.0 {
                    return Err("HPSCALE must be positive.".to_string());
                }
                self.aids.hatch_scale = v.clamp(0.01, 1000.0);
            }
            "HPANG" => {
                let v = parse_f64(raw)?;
                self.aids.hatch_angle_deg = v.rem_euclid(360.0);
            }
            "ATTREQ" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.attreq = b;
            }
            "MENUBAR" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.aids.show_menu_bar = b;
            }
            "LOCKUI" => {
                let v = parse_i64(raw)?;
                let mask = v.clamp(0, 15) as u8;
                self.lock_ui_mask = mask;
                self.aids.lock_ui = mask > 0;
            }
            "FILEDIA" => {
                let b = parse_bool_str(raw)
                    .ok_or_else(|| format!("Expected 0/1 or ON/OFF for {}.", entry.name))?;
                self.filedia = b;
            }
            _ => return Err(format!("Unsupported system variable '{}'.", entry.name)),
        }

        let formatted = self
            .get_sysvar(entry.name)
            .map(|v| v.to_string())
            .unwrap_or_else(|| raw.to_string());
        Ok(format!("{} = {formatted}", entry.name))
    }

    /// Lists system variables matching a wildcard pattern (`*` for all) with their live values.
    pub fn list_sysvars(&self, pattern: &str) -> Vec<(SysVarEntry, String)> {
        let pat = if pattern.trim().is_empty() {
            "*"
        } else {
            pattern.trim()
        };
        SysVarRegistry::entries()
            .iter()
            .filter(|e| wildcard_match(pat, e.name))
            .map(|&e| {
                let val = self
                    .get_sysvar(e.name)
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| e.default_str.to_string());
                (e, val)
            })
            .collect()
    }
}

/// Formats annotation scale cleanly (`1:1`, `1:50`, `2:1`, `1:2.5`, etc.).
pub fn format_anno_scale(scale: f64) -> String {
    if !scale.is_finite() || scale <= 1e-6 {
        return "1:1".to_string();
    }
    if (scale - 1.0).abs() < 1e-4 {
        "1:1".to_string()
    } else if scale > 1.0 {
        if (scale - scale.round()).abs() < 1e-3 {
            format!("1:{:.0}", scale.round())
        } else {
            format!("1:{scale:.2}")
        }
    } else {
        let inv = 1.0 / scale;
        if (inv - inv.round()).abs() < 1e-3 {
            format!("{:.0}:1", inv.round())
        } else {
            format!("{inv:.2}:1")
        }
    }
}

/// Parses annotation scale strings like `1:50`, `2:1`, or `0.5`.
pub fn parse_anno_scale(raw: &str) -> Option<f64> {
    let t = raw.trim();
    if let Some((a, b)) = t.split_once(':') {
        let num = a.trim().parse::<f64>().ok()?;
        let den = b.trim().parse::<f64>().ok()?;
        if num > 0.0 && den > 0.0 {
            return Some(den / num);
        }
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

pub fn units_format_to_lunits(fmt: &str) -> i64 {
    match fmt.to_ascii_lowercase().as_str() {
        "scientific" => 1,
        "decimal" => 2,
        "engineering" => 3,
        "architectural" => 4,
        "fractional" => 5,
        _ => 2,
    }
}

pub fn lunits_to_units_format(lunits: i64) -> &'static str {
    match lunits {
        1 => "Scientific",
        3 => "Engineering",
        4 => "Architectural",
        5 => "Fractional",
        _ => "Decimal",
    }
}

const SYSVAR_CATALOG: &[SysVarEntry] = &[
    // Drafting Aids
    SysVarEntry { name: "GRIDMODE", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "1", description: "Turns viewport grid display on (1) or off (0)" },
    SysVarEntry { name: "GRIDUNIT", kind: SysVarKind::Float, read_only: false, category: "Drafting", default_str: "10.0", description: "Grid spacing interval in drawing units" },
    SysVarEntry { name: "SNAPMODE", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "0", description: "Turns grid snap mode on (1) or off (0)" },
    SysVarEntry { name: "SNAPUNIT", kind: SysVarKind::Float, read_only: false, category: "Drafting", default_str: "5.0", description: "Grid snap spacing in drawing units" },
    SysVarEntry { name: "ORTHOMODE", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "0", description: "Constrains cursor movement to horizontal or vertical (0/1)" },
    SysVarEntry { name: "POLARMODE", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "0", description: "Turns polar angle tracking on (1) or off (0)" },
    SysVarEntry { name: "POLARANG", kind: SysVarKind::Float, read_only: false, category: "Drafting", default_str: "45.0", description: "Polar tracking increment angle in degrees (1..90)" },
    SysVarEntry { name: "OSMODE", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "247", description: "Running object snap bitmask (1=End, 2=Mid, 4=Cen, 16=Qua, 32=Int, 64=Ins, 128=Per, 256=Tan, 512=Nea, 16384=Off)" },
    SysVarEntry { name: "AUTOSNAP", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "55", description: "Controls marker, polar tracking (8), OTRACK (16), and dynamic tooltip (32)" },
    SysVarEntry { name: "DYNMODE", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "3", description: "Controls Dynamic Input HUD (>0 enabled, <=0 disabled)" },
    SysVarEntry { name: "LWDISPLAY", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "1", description: "Displays entity lineweights in the viewport (0/1)" },
    SysVarEntry { name: "TRANSPARENCYDISPLAY", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "1", description: "Displays entity and layer transparency in viewport (0/1)" },
    SysVarEntry { name: "SELECTIONCYCLING", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "2", description: "Controls overlapping object selection cycling popup (0=Off, 2=On)" },
    SysVarEntry { name: "PICKBOX", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "6", description: "Object selection target box half-size in pixels (1..50)" },
    SysVarEntry { name: "APERTURE", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "12", description: "Object snap target aperture size in pixels (1..50)" },
    SysVarEntry { name: "QPMODE", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "0", description: "Controls Quick Properties floating overlay (0=Off, 1=On)" },
    SysVarEntry { name: "COORDS", kind: SysVarKind::Int, read_only: false, category: "Drafting", default_str: "1", description: "Status bar coordinate readout mode (0=Static, 1=Absolute, 2=Polar, 3=Geographic)" },
    SysVarEntry { name: "FILLMODE", kind: SysVarKind::Bool, read_only: false, category: "Drafting", default_str: "1", description: "Controls whether solid hatches and wide polylines render filled (0/1)" },

    // Drawing Properties & Layers
    SysVarEntry { name: "CLAYER", kind: SysVarKind::Text, read_only: false, category: "Drawing", default_str: "0", description: "Current active layer for new entities" },
    SysVarEntry { name: "CECOLOR", kind: SysVarKind::Text, read_only: false, category: "Drawing", default_str: "BYLAYER", description: "Current entity color (BYLAYER, BYBLOCK, name, or ACI 1..255)" },
    SysVarEntry { name: "CELTYPE", kind: SysVarKind::Text, read_only: false, category: "Drawing", default_str: "ByLayer", description: "Current entity linetype name" },
    SysVarEntry { name: "LTSCALE", kind: SysVarKind::Float, read_only: false, category: "Drawing", default_str: "1.0", description: "Global linetype dash pattern scale factor" },
    SysVarEntry { name: "CANNOSCALE", kind: SysVarKind::Text, read_only: false, category: "Drawing", default_str: "1:1", description: "Current annotation scale for model/paper space" },
    SysVarEntry { name: "LUNITS", kind: SysVarKind::Int, read_only: false, category: "Drawing", default_str: "2", description: "Linear units display format (1=Sci, 2=Dec, 3=Eng, 4=Arch, 5=Frac)" },
    SysVarEntry { name: "LUPREC", kind: SysVarKind::Int, read_only: false, category: "Drawing", default_str: "4", description: "Decimal precision digits for linear coordinates and measurements (0..8)" },
    SysVarEntry { name: "INSUNITS", kind: SysVarKind::Int, read_only: false, category: "Drawing", default_str: "4", description: "Insertion scale units (0=Unitless, 1=Inches, 2=Feet, 4=mm, 5=cm, 6=m)" },
    SysVarEntry { name: "PDMODE", kind: SysVarKind::Int, read_only: false, category: "Drawing", default_str: "0", description: "Point entity display style code" },
    SysVarEntry { name: "PDSIZE", kind: SysVarKind::Float, read_only: false, category: "Drawing", default_str: "0.0", description: "Point entity display size" },
    SysVarEntry { name: "CTAB", kind: SysVarKind::Text, read_only: false, category: "Drawing", default_str: "Model", description: "Active layout tab name (Model or paper-space layout)" },
    SysVarEntry { name: "DWGNAME", kind: SysVarKind::Text, read_only: true, category: "Drawing", default_str: "Drawing1", description: "Active drawing document name (read-only)" },
    SysVarEntry { name: "DWGPREFIX", kind: SysVarKind::Text, read_only: true, category: "Drawing", default_str: "", description: "Directory path of the active drawing file (read-only)" },
    SysVarEntry { name: "DBMOD", kind: SysVarKind::Int, read_only: true, category: "Drawing", default_str: "0", description: "Drawing modification dirty flag (0=Clean, 1=Modified; read-only)" },

    // Modify & Geometry
    SysVarEntry { name: "FILLETRAD", kind: SysVarKind::Float, read_only: false, category: "Modify", default_str: "2.0", description: "Current fillet corner arc radius (0 = sharp corner)" },
    SysVarEntry { name: "CHAMFERA", kind: SysVarKind::Float, read_only: false, category: "Modify", default_str: "2.0", description: "First chamfer bevel distance" },
    SysVarEntry { name: "CHAMFERB", kind: SysVarKind::Float, read_only: false, category: "Modify", default_str: "2.0", description: "Second chamfer bevel distance" },
    SysVarEntry { name: "OFFSETDIST", kind: SysVarKind::Float, read_only: false, category: "Modify", default_str: "5.0", description: "Default offset distance (<0 for Through mode)" },
    SysVarEntry { name: "POLYSIDES", kind: SysVarKind::Int, read_only: false, category: "Modify", default_str: "6", description: "Default number of sides for POLYGON command (3..64)" },
    SysVarEntry { name: "MIRRTEXT", kind: SysVarKind::Bool, read_only: false, category: "Modify", default_str: "0", description: "Controls how MIRROR reflects text (0=Retain readability, 1=Mirror)" },

    // Annotation & Hatch
    SysVarEntry { name: "TEXTSIZE", kind: SysVarKind::Float, read_only: false, category: "Annotate", default_str: "4.0", description: "Default height for new TEXT and MTEXT entities" },
    SysVarEntry { name: "DIMSCALE", kind: SysVarKind::Float, read_only: false, category: "Annotate", default_str: "1.0", description: "Overall scale factor applied to dimension style sizes" },
    SysVarEntry { name: "DIMTXT", kind: SysVarKind::Float, read_only: false, category: "Annotate", default_str: "2.5", description: "Height of dimension text" },
    SysVarEntry { name: "DIMASZ", kind: SysVarKind::Float, read_only: false, category: "Annotate", default_str: "2.5", description: "Size of dimension arrowheads and ticks" },
    SysVarEntry { name: "HPNAME", kind: SysVarKind::Text, read_only: false, category: "Hatch", default_str: "ANSI31", description: "Default hatch pattern name" },
    SysVarEntry { name: "HPSCALE", kind: SysVarKind::Float, read_only: false, category: "Hatch", default_str: "1.0", description: "Default hatch pattern scale factor" },
    SysVarEntry { name: "HPANG", kind: SysVarKind::Float, read_only: false, category: "Hatch", default_str: "45.0", description: "Default hatch pattern angle in degrees" },
    SysVarEntry { name: "ATTREQ", kind: SysVarKind::Bool, read_only: false, category: "Blocks", default_str: "1", description: "Prompt for attribute values when inserting blocks (0/1)" },

    // Interface & Automation
    SysVarEntry { name: "MENUBAR", kind: SysVarKind::Bool, read_only: false, category: "Interface", default_str: "0", description: "Controls classic top menu bar visibility (0=Hidden, 1=Visible)" },
    SysVarEntry { name: "LOCKUI", kind: SysVarKind::Int, read_only: false, category: "Interface", default_str: "0", description: "Dock/toolbar lock bitmask (0=Unlocked, 1=Floating, 2=Docked, 4=Windows, 8=All)" },
    SysVarEntry { name: "FILEDIA", kind: SysVarKind::Bool, read_only: false, category: "Interface", default_str: "1", description: "Controls file navigation dialogs (1=Dialogs, 0=Command line)" },
    SysVarEntry { name: "CMDACTIVE", kind: SysVarKind::Int, read_only: true, category: "Interface", default_str: "0", description: "Indicates whether an interactive CAD command is currently active (read-only)" },
    SysVarEntry { name: "LASTCMD", kind: SysVarKind::Text, read_only: true, category: "Interface", default_str: "LINE", description: "Most recently executed top-level CAD command (read-only)" },
];
