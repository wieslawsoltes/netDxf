use crate::studio_controller::{aci_to_argb, fit_viewport_to_bounds, StudioController};
use netdxf_shadow::{ObjectId, ShadowObject, ShadowObjectKind, ShadowValue, Vec3};
use netdxf_shadow_agents::{AgentPrompt, AgentSession};
use netdxf_shadow_agents_hosting::ExternalAgentProcess;
use netdxf_shadow_electrical::ElectricalSymbols;
use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_pid::PidSymbols;
use netdxf_shadow_piping::PipingSymbols;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyRow {
    pub object_id: String,
    pub object_type: String,
    pub category: String,
    pub property: String,
    pub value: String,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerRow {
    pub name: String,
    pub object_id: String,
    pub visible: bool,
    pub frozen: bool,
    pub locked: bool,
    pub plot: bool,
    pub color_index: i16,
    pub color_argb: u32,
    pub linetype: String,
    pub lineweight: String,
    pub transparency: i16,
    pub is_current: bool,
    pub entity_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockRow {
    pub name: String,
    pub object_id: String,
    pub entity_count: usize,
    pub insert_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolRow {
    pub id: String,
    pub name: String,
    pub discipline: String,
    pub category: String,
    pub port_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplorerRow {
    pub id: String,
    pub type_name: String,
    pub layer: String,
    pub summary: String,
    pub color_argb: u32,
    pub visible: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthIssueRow {
    pub original_index: usize,
    pub severity: String,
    pub code: String,
    pub message: String,
    pub object_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

fn categorize_property(prop: &str) -> &'static str {
    match prop {
        "Layer" | "LayerRef" | "Color" | "ColorArgb" | "Linetype" | "LinetypeScale"
        | "Lineweight" | "Transparency" | "IsVisible" | "Handle" | "OwnerHandle" => "General",
        "StartPoint" | "EndPoint" | "Center" | "Radius" | "StartAngle" | "EndAngle"
        | "Position" | "Scale" | "Rotation" | "Elevation" | "Normal" | "MajorAxis"
        | "MinorAxis" | "Vertexes" | "ControlPoints" | "FitPoints" | "Knots" | "Weights"
        | "Degree" | "IsClosed" | "IsClosedPeriodic" | "FirstVertex" | "SecondVertex"
        | "ThirdVertex" | "FourthVertex" | "EdgeFlags" | "Thickness" => "Geometry",
        "Value" | "Height" | "WidthFactor" | "ObliqueAngle" | "Alignment" | "Style"
        | "RectangleWidth" | "AttachmentPoint" | "LineSpacingFactor" | "LineSpacingStyle"
        | "DrawingDirection" | "IsBackward" | "IsUpsideDown" | "Tag" | "Prompt" => "Text",
        "PatternName" | "PatternAngle" | "PatternScale" | "PatternOrigin" | "IsSolid"
        | "IsDouble" | "BoundaryPaths" | "Gradient" => "Pattern",
        "Block" | "BlockName" | "Attributes" | "ColumnCount" | "RowCount"
        | "ColumnSpacing" | "RowSpacing" | "DimensionType" | "Measurement" | "UserText"
        | "DefinitionPoint" | "FirstReferencePoint" | "SecondReferencePoint" => "Block / Dim",
        _ => "Misc",
    }
}

fn format_lineweight_label(raw: i16) -> String {
    match raw {
        -1 => "ByLayer".into(),
        -2 => "ByBlock".into(),
        -3 => "Default".into(),
        v if v >= 0 => format!("{:.2} mm", (v as f64) / 100.0),
        _ => "Default".into(),
    }
}

impl StudioController {
    // -------------------------------------------------------------------------
    // 1. Properties Palette (Multi-Selection Intersection, Batch Edit & Quick Properties)
    // -------------------------------------------------------------------------

    pub fn selected_property_rows(&self) -> Vec<PropertyRow> {
        self.selected_property_rows_filtered(None)
    }

    /// Returns categorized properties intersected across all selected entities matching
    /// `type_filter` (or all selected entities when `None` / `"All"`). Differing values
    /// across multiple selected entities display as `"*VARIES*"`.
    pub fn selected_property_rows_filtered(&self, type_filter: Option<&str>) -> Vec<PropertyRow> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let filter_norm = type_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));

        let matching: Vec<&ShadowObject> = tab
            .studio
            .selection
            .iter()
            .filter_map(|id| snap.objects.get(id).map(|o| o.as_ref()))
            .filter(|o| filter_norm.map_or(true, |ft| o.short_type().eq_ignore_ascii_case(ft)))
            .collect();
        let Some(first) = matching.first() else {
            return Vec::new();
        };

        let multi = matching.len() > 1;
        let obj_label = if multi {
            filter_norm
                .map(|s| format!("{s} ({})", matching.len()))
                .unwrap_or_else(|| format!("All ({})", matching.len()))
        } else {
            first.short_type().to_string()
        };

        let mut rows = Vec::new();
        // 1. Standard General CAD properties (always presented cleanly at the top)
        {
            let first_r = snap.read(first.id.clone());
            let mut add_gen = |prop: &str, value: String, writable: bool| {
                rows.push(PropertyRow {
                    object_id: first.id.as_str().to_string(),
                    object_type: obj_label.clone(),
                    category: "General".to_string(),
                    property: prop.to_string(),
                    value,
                    writable,
                });
            };

            let color_text_for = |obj: &ShadowObject| -> String {
                let r = snap.read(obj.id.clone());
                if r.field("Color").exists() {
                    let cf = r.field("Color");
                    if cf.field("IsByLayer").boolean(false) {
                        return "ByLayer".to_string();
                    }
                    if cf.field("IsByBlock").boolean(false) {
                        return "ByBlock".to_string();
                    }
                    if cf.field("UseTrueColor").boolean(false) {
                        let rr = cf.field("R").number(228.0) as u8;
                        let gg = cf.field("G").number(232.0) as u8;
                        let bb = cf.field("B").number(239.0) as u8;
                        return format!("#{:02X}{:02X}{:02X}", rr, gg, bb);
                    }
                    let idx = cf.field("Index").number(256.0) as i16;
                    return match idx {
                        256 => "ByLayer".to_string(),
                        0 => "ByBlock".to_string(),
                        1 => "Red (1)".to_string(),
                        2 => "Yellow (2)".to_string(),
                        3 => "Green (3)".to_string(),
                        4 => "Cyan (4)".to_string(),
                        5 => "Blue (5)".to_string(),
                        6 => "Magenta (6)".to_string(),
                        7 => "White (7)".to_string(),
                        n => format!("ACI {n}"),
                    };
                }
                if r.field("ColorArgb").exists() {
                    let argb = r.field("ColorArgb").number(0xFFE4_E8EFu32 as f64) as u32;
                    return format!("#{:06X}", argb & 0x00FF_FFFF);
                }
                "ByLayer".to_string()
            };
            let first_color = color_text_for(first);
            let color_val = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| color_text_for(o) != first_color)
            {
                "*VARIES*".to_string()
            } else {
                first_color
            };
            add_gen("Color", color_val, true);

            let layer_for = |obj: &ShadowObject| -> String {
                let s = snap.read(obj.id.clone()).field("Layer").text().to_string();
                if s.is_empty() {
                    "0".to_string()
                } else {
                    s
                }
            };
            let first_layer = layer_for(first);
            let layer_val = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| !layer_for(o).eq_ignore_ascii_case(&first_layer))
            {
                "*VARIES*".to_string()
            } else {
                first_layer
            };
            add_gen("Layer", layer_val, true);
            let lt_for = |obj: &ShadowObject| -> String {
                let lt = snap.read(obj.id.clone()).field("Linetype").text().to_string();
                if lt.trim().is_empty() {
                    "ByLayer".to_string()
                } else {
                    lt
                }
            };
            let first_lt = lt_for(first);
            let lt_val = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| !lt_for(o).eq_ignore_ascii_case(&first_lt))
            {
                "*VARIES*".to_string()
            } else {
                first_lt
            };
            add_gen("Linetype", lt_val, true);

            let lw_for = |obj: &ShadowObject| -> String {
                let raw = snap.read(obj.id.clone()).field("Lineweight").number(-1.0).round() as i16;
                format_lineweight_label(raw)
            };
            let first_lw = lw_for(first);
            let lw_val = if multi && matching.iter().skip(1).any(|o| lw_for(o) != first_lw) {
                "*VARIES*".to_string()
            } else {
                first_lw
            };
            add_gen("Lineweight", lw_val, true);

            let lt_scale_for = |obj: &ShadowObject| -> String {
                let v = snap
                    .read(obj.id.clone())
                    .field("LinetypeScale")
                    .number(1.0);
                format!("{v:.3}")
            };
            let first_lts = lt_scale_for(first);
            let lts_val = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| lt_scale_for(o) != first_lts)
            {
                "*VARIES*".to_string()
            } else {
                first_lts
            };
            add_gen("LinetypeScale", lts_val, true);

            let transp_for = |obj: &ShadowObject| -> String {
                let r = snap.read(obj.id.clone());
                if r.field("Transparency").exists() {
                    let v = r.field("Transparency").number(0.0).round() as i32;
                    if v <= 0 {
                        "ByLayer".to_string()
                    } else {
                        format!("{v}%")
                    }
                } else {
                    "ByLayer".to_string()
                }
            };
            let first_tr = transp_for(first);
            let tr_val = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| transp_for(o) != first_tr)
            {
                "*VARIES*".to_string()
            } else {
                first_tr
            };
            add_gen("Transparency", tr_val, true);

            if !multi {
                let raw_handle = first_r.field("Handle").text().to_string();
                let handle_disp = if raw_handle.trim().is_empty() {
                    first.id.as_str().to_string()
                } else {
                    raw_handle
                };
                add_gen("Handle", handle_disp, false);
            }
        }

        // 2. Synthesized split-coordinate & computed CAD Geometry rows for single selections
        let mut covered_props: BTreeSet<&'static str> = BTreeSet::from([
            "Layer",
            "LayerRef",
            "Color",
            "ColorArgb",
            "Linetype",
            "LinetypeScale",
            "Lineweight",
            "Transparency",
            "Handle",
            "Normal",
            "Owner",
        ]);
        let all_same_type = matching
            .iter()
            .all(|o| o.short_type() == first.short_type());
        if multi && all_same_type {
            let mut push_common = |prop: &str, f: &dyn Fn(&ShadowObject) -> String, writable: bool| {
                let v0 = f(first);
                let val = if matching.iter().skip(1).any(|o| f(o) != v0) {
                    "*VARIES*".to_string()
                } else {
                    v0
                };
                rows.push(PropertyRow {
                    object_id: first.id.as_str().to_string(),
                    object_type: obj_label.clone(),
                    category: "Geometry".to_string(),
                    property: prop.to_string(),
                    value: val,
                    writable,
                });
            };
            match first.short_type() {
                "Line" => {
                    covered_props.insert("StartPoint");
                    covered_props.insert("EndPoint");
                    push_common("Start X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("StartPoint").vector(Vec3::ZERO).x), true);
                    push_common("Start Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("StartPoint").vector(Vec3::ZERO).y), true);
                    push_common("End X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("EndPoint").vector(Vec3::ZERO).x), true);
                    push_common("End Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("EndPoint").vector(Vec3::ZERO).y), true);
                }
                "Circle" => {
                    covered_props.insert("Center");
                    covered_props.insert("Radius");
                    push_common("Center X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Center").vector(Vec3::ZERO).x), true);
                    push_common("Center Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Center").vector(Vec3::ZERO).y), true);
                    push_common("Radius", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Radius").number(0.0)), true);
                    push_common("Diameter", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Radius").number(0.0) * 2.0), true);
                }
                "Arc" => {
                    covered_props.insert("Center");
                    covered_props.insert("Radius");
                    covered_props.insert("StartAngle");
                    covered_props.insert("EndAngle");
                    push_common("Center X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Center").vector(Vec3::ZERO).x), true);
                    push_common("Center Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Center").vector(Vec3::ZERO).y), true);
                    push_common("Radius", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Radius").number(0.0)), true);
                    push_common("StartAngle", &|o| format!("{:.2}", snap.read(o.id.clone()).field("StartAngle").number(0.0)), true);
                    push_common("EndAngle", &|o| format!("{:.2}", snap.read(o.id.clone()).field("EndAngle").number(0.0)), true);
                }
                "Text" | "MText" => {
                    covered_props.insert("Position");
                    covered_props.insert("Height");
                    covered_props.insert("Rotation");
                    push_common("Position X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Position").vector(Vec3::ZERO).x), true);
                    push_common("Position Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Position").vector(Vec3::ZERO).y), true);
                    push_common("Height", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Height").number(2.5)), true);
                    push_common("Rotation", &|o| format!("{:.2}", snap.read(o.id.clone()).field("Rotation").number(0.0)), true);
                }
                "Insert" => {
                    covered_props.insert("Position");
                    covered_props.insert("Scale");
                    covered_props.insert("Rotation");
                    push_common("Position X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Position").vector(Vec3::ZERO).x), true);
                    push_common("Position Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Position").vector(Vec3::ZERO).y), true);
                    push_common("Scale X", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Scale").vector(Vec3::new(1.0, 1.0, 1.0)).x), true);
                    push_common("Scale Y", &|o| format!("{:.4}", snap.read(o.id.clone()).field("Scale").vector(Vec3::new(1.0, 1.0, 1.0)).y), true);
                    push_common("Rotation", &|o| format!("{:.2}", snap.read(o.id.clone()).field("Rotation").number(0.0)), true);
                }
                _ => {}
            }
        }
        if !multi {
            let r = snap.read(first.id.clone());
            let mut push_geom = |prop: &str, val: String, writable: bool| {
                rows.push(PropertyRow {
                    object_id: first.id.as_str().to_string(),
                    object_type: obj_label.clone(),
                    category: "Geometry".to_string(),
                    property: prop.to_string(),
                    value: val,
                    writable,
                });
            };
            match first.short_type() {
                "Line" => {
                    covered_props.insert("StartPoint");
                    covered_props.insert("EndPoint");
                    let a = r.field("StartPoint").vector(Vec3::ZERO);
                    let b = r.field("EndPoint").vector(Vec3::ZERO);
                    let d = b - a;
                    let len = d.length();
                    let ang = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                    push_geom("Start X", format!("{:.4}", a.x), true);
                    push_geom("Start Y", format!("{:.4}", a.y), true);
                    push_geom("End X", format!("{:.4}", b.x), true);
                    push_geom("End Y", format!("{:.4}", b.y), true);
                    push_geom("Delta X", format!("{:.4}", d.x), false);
                    push_geom("Delta Y", format!("{:.4}", d.y), false);
                    push_geom("Length", format!("{:.4}", len), false);
                    push_geom("Angle", format!("{:.2}°", ang), false);
                }
                "Circle" => {
                    covered_props.insert("Center");
                    covered_props.insert("Radius");
                    let c = r.field("Center").vector(Vec3::ZERO);
                    let rad = r.field("Radius").number(0.0);
                    let pi = std::f64::consts::PI;
                    push_geom("Center X", format!("{:.4}", c.x), true);
                    push_geom("Center Y", format!("{:.4}", c.y), true);
                    push_geom("Radius", format!("{:.4}", rad), true);
                    push_geom("Diameter", format!("{:.4}", rad * 2.0), true);
                    push_geom("Circumference", format!("{:.4}", 2.0 * pi * rad), false);
                    push_geom("Area", format!("{:.4}", pi * rad * rad), false);
                }
                "Arc" => {
                    covered_props.insert("Center");
                    covered_props.insert("Radius");
                    covered_props.insert("StartAngle");
                    covered_props.insert("EndAngle");
                    let c = r.field("Center").vector(Vec3::ZERO);
                    let rad = r.field("Radius").number(0.0);
                    let sa = r.field("StartAngle").number(0.0);
                    let ea = r.field("EndAngle").number(90.0);
                    let mut sweep = (ea - sa).rem_euclid(360.0);
                    if sweep <= 1e-6 {
                        sweep = 360.0;
                    }
                    let arc_len = rad * sweep.to_radians();
                    push_geom("Center X", format!("{:.4}", c.x), true);
                    push_geom("Center Y", format!("{:.4}", c.y), true);
                    push_geom("Radius", format!("{:.4}", rad), true);
                    push_geom("StartAngle", format!("{:.2}", sa), true);
                    push_geom("EndAngle", format!("{:.2}", ea), true);
                    push_geom("Total Angle", format!("{:.2}°", sweep), false);
                    push_geom("Arc Length", format!("{:.4}", arc_len), false);
                }
                "Polyline2D" | "LwPolyline" => {
                    covered_props.insert("Vertexes");
                    covered_props.insert("Vertices");
                    let mut pts: Vec<Vec3> = Vec::new();
                    if let Some(ShadowValue::Sequence(seq)) = first
                        .properties
                        .get("Vertexes")
                        .or_else(|| first.properties.get("Vertices"))
                    {
                        for item in &seq.items {
                            if let Some((x, y)) = extract_shadow_xy(item) {
                                pts.push(Vec3::xy(x, y));
                            }
                        }
                    }
                    let closed = r.field("IsClosed").boolean(false);
                    let mut total_len = 0.0;
                    for pair in pts.windows(2) {
                        total_len += (pair[1] - pair[0]).length();
                    }
                    if closed && pts.len() >= 3 {
                        total_len += (pts[0] - pts[pts.len() - 1]).length();
                    }
                    let mut area2 = 0.0;
                    if pts.len() >= 3 {
                        for i in 0..pts.len() {
                            let j = (i + 1) % pts.len();
                            area2 += pts[i].x * pts[j].y - pts[j].x * pts[i].y;
                        }
                    }
                    push_geom("Vertices", pts.len().to_string(), false);
                    push_geom("Length", format!("{:.4}", total_len), false);
                    if closed && pts.len() >= 3 {
                        push_geom("Area", format!("{:.4}", area2.abs() * 0.5), false);
                    }
                }
                "Text" | "MText" | "Attribute" | "Insert" => {
                    if first.properties.contains_key("Position") {
                        covered_props.insert("Position");
                        let p = r.field("Position").vector(Vec3::ZERO);
                        push_geom("Position X", format!("{:.4}", p.x), true);
                        push_geom("Position Y", format!("{:.4}", p.y), true);
                    }
                    if first.properties.contains_key("Scale") {
                        covered_props.insert("Scale");
                        let sc = r.field("Scale").vector(Vec3::new(1.0, 1.0, 1.0));
                        push_geom("Scale X", format!("{:.4}", sc.x), true);
                        push_geom("Scale Y", format!("{:.4}", sc.y), true);
                    }
                }
                _ => {}
            }
        }

        // 3. Remaining entity-specific properties (intersected across multi-selection)
        for (prop, first_val) in &first.properties {
            if covered_props.contains(prop.as_str()) {
                continue;
            }
            if multi && !matching.iter().all(|o| o.properties.contains_key(prop)) {
                continue;
            }
            let first_text = format_shadow_value(first_val);
            let value = if multi
                && matching
                    .iter()
                    .skip(1)
                    .any(|o| o.properties.get(prop).map(format_shadow_value).as_deref() != Some(first_text.as_str()))
            {
                "*VARIES*".to_string()
            } else {
                first_text
            };
            let writable = matches!(
                prop.as_str(),
                "Layer"
                    | "Value"
                    | "Radius"
                    | "Height"
                    | "Rotation"
                    | "IsVisible"
                    | "ColorArgb"
                    | "Linetype"
                    | "LinetypeScale"
                    | "Lineweight"
                    | "Transparency"
                    | "Elevation"
                    | "WidthFactor"
                    | "ObliqueAngle"
                    | "PatternName"
                    | "PatternScale"
                    | "PatternAngle"
                    | "IsClosed"
                    | "StartAngle"
                    | "EndAngle"
            ) || first.writable_properties.contains(prop);
            rows.push(PropertyRow {
                object_id: first.id.as_str().to_string(),
                object_type: obj_label.clone(),
                category: categorize_property(prop).to_string(),
                property: prop.clone(),
                value,
                writable,
            });
        }
        rows.sort_by(|a, b| {
            let rank = |c: &str| match c {
                "General" => 0,
                "Geometry" => 1,
                "Text" => 2,
                "Pattern" => 3,
                "Block / Dim" => 4,
                _ => 5,
            };
            rank(&a.category).cmp(&rank(&b.category))
        });
        rows
    }

    /// Compact essential properties for the floating Quick Properties card.
    pub fn quick_property_rows(&self) -> Vec<PropertyRow> {
        let all = self.selected_property_rows_filtered(None);
        let priority = [
            "Layer",
            "Linetype",
            "Lineweight",
            "Radius",
            "Height",
            "Rotation",
            "Value",
            "PatternName",
            "IsClosed",
        ];
        let mut out = Vec::new();
        for key in priority {
            if let Some(row) = all.iter().find(|r| r.property == key) {
                out.push(row.clone());
                if out.len() >= 6 {
                    break;
                }
            }
        }
        out
    }

    /// Returns the primary display color (`0xFFRRGGBB`) for the current selection or active layer.
    pub fn selected_primary_color_argb(&self) -> u32 {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        if let Some(id) = tab.studio.selection.first() {
            if let Some(item) = tab
                .cached_scene
                .as_ref()
                .and_then(|sc| sc.items.iter().find(|it| it.entity == *id))
            {
                return item.paint.argb;
            }
            let r = snap.read(id.clone());
            if r.field("ColorArgb").exists() {
                return r.field("ColorArgb").number(0xFFE4_E8EFu32 as f64) as u32;
            }
        }
        self.layer_rows("")
            .into_iter()
            .find(|l| l.is_current)
            .map(|l| l.color_argb)
            .unwrap_or(0xFFE4_E8EF)
    }

    /// Returns the common linetype across selection (or `"*VARIES*"` / `"ByLayer"`).
    pub fn selected_common_linetype(&self) -> String {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let mut common: Option<String> = None;
        for id in &tab.studio.selection {
            let raw = snap.read(id.clone()).field("Linetype").text().to_string();
            let lt = if raw.is_empty() { "ByLayer".to_string() } else { raw };
            match &common {
                None => common = Some(lt),
                Some(prev) if !prev.eq_ignore_ascii_case(&lt) => return "*VARIES*".to_string(),
                _ => {}
            }
        }
        common.unwrap_or_else(|| "ByLayer".to_string())
    }

    /// Returns the common lineweight label across selection (or `"*VARIES*"` / `"ByLayer"`).
    pub fn selected_common_lineweight(&self) -> String {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let mut common: Option<String> = None;
        for id in &tab.studio.selection {
            let r = snap.read(id.clone());
            let lw = if r.field("Lineweight").exists() {
                format_lineweight_label(r.field("Lineweight").number(-1.0) as i16)
            } else {
                "ByLayer".to_string()
            };
            match &common {
                None => common = Some(lw),
                Some(prev) if prev != &lw => return "*VARIES*".to_string(),
                _ => {}
            }
        }
        common.unwrap_or_else(|| "ByLayer".to_string())
    }

    /// Applies a linetype name to all selected entities (returns count updated).
    pub fn apply_selected_linetype(&mut self, linetype: &str) -> usize {
        self.apply_selected_linetype_filtered(linetype, None)
    }

    /// Applies a linetype name to selected entities optionally filtered by short type name.
    pub fn apply_selected_linetype_filtered(
        &mut self,
        linetype: &str,
        type_filter: Option<&str>,
    ) -> usize {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            return 0;
        }
        let tf = type_filter.filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("all"));
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for id in &sel {
            if let Some(obj) = snap.objects.get(id) {
                if tf.is_some_and(|req| !obj.short_type().eq_ignore_ascii_case(req)) {
                    continue;
                }
                let mut updated = (**obj).clone();
                updated
                    .properties
                    .insert("Linetype".into(), ShadowValue::from_string(linetype));
                upserts.push(updated);
            }
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Set Linetype '{linetype}' on {n} object(s)."));
            n
        } else {
            0
        }
    }

    /// Applies a DXF lineweight enum value (`-1`=ByLayer, `-3`=Default, `18`=0.18mm, etc.) to all selected entities.
    pub fn apply_selected_lineweight(&mut self, raw_lw: i16) -> usize {
        self.apply_selected_lineweight_filtered(raw_lw, None)
    }

    /// Applies a DXF lineweight enum value to selected entities optionally filtered by short type name.
    pub fn apply_selected_lineweight_filtered(
        &mut self,
        raw_lw: i16,
        type_filter: Option<&str>,
    ) -> usize {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            return 0;
        }
        let tf = type_filter.filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("all"));
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for id in &sel {
            if let Some(obj) = snap.objects.get(id) {
                if tf.is_some_and(|req| !obj.short_type().eq_ignore_ascii_case(req)) {
                    continue;
                }
                let mut updated = (**obj).clone();
                updated
                    .properties
                    .insert("Lineweight".into(), ShadowValue::from_f64(raw_lw as f64));
                upserts.push(updated);
            }
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!(
                "Set Lineweight '{}' on {n} object(s).",
                format_lineweight_label(raw_lw)
            ));
            n
        } else {
            0
        }
    }

    /// Returns `(type_name, count)` summary across the current selection (for Properties type filter).
    pub fn selected_type_counts(&self) -> Vec<(String, usize)> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for id in &tab.studio.selection {
            if let Some(obj) = snap.objects.get(id) {
                *counts.entry(obj.short_type().to_string()).or_insert(0) += 1;
            }
        }
        counts.into_iter().collect()
    }

    /// Applies an explicit RGB TrueColor (`0xFFRRGGBB`) to all currently selected entities.
    pub fn apply_selected_color_rgb(&mut self, r: u8, g: u8, b: u8) -> usize {
        self.apply_selected_color_rgb_filtered(r, g, b, None)
    }

    /// Applies an explicit RGB TrueColor (`0xFFRRGGBB`) to selected entities optionally filtered by type.
    pub fn apply_selected_color_rgb_filtered(
        &mut self,
        r: u8,
        g: u8,
        b: u8,
        type_filter: Option<&str>,
    ) -> usize {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            return 0;
        }
        let tf = type_filter.filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("all"));
        let argb = 0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for id in &sel {
            if let Some(obj) = snap.objects.get(id) {
                if tf.is_some_and(|req| !obj.short_type().eq_ignore_ascii_case(req)) {
                    continue;
                }
                let mut updated = (**obj).clone();
                updated
                    .properties
                    .insert("ColorArgb".into(), ShadowValue::from_f64(argb as f64));
                let mut cfields = BTreeMap::new();
                cfields.insert("Index".into(), ShadowValue::from_f64(7.0));
                cfields.insert("R".into(), ShadowValue::from_f64(r as f64));
                cfields.insert("G".into(), ShadowValue::from_f64(g as f64));
                cfields.insert("B".into(), ShadowValue::from_f64(b as f64));
                cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(true));
                cfields.insert("IsByLayer".into(), ShadowValue::from_bool(false));
                cfields.insert("IsByBlock".into(), ShadowValue::from_bool(false));
                updated.properties.insert(
                    "Color".into(),
                    ShadowValue::Structure(netdxf_shadow::Structure {
                        type_name: "netDxf.AciColor".into(),
                        fields: cfields,
                    }),
                );
                upserts.push(updated);
            }
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!(
                "Set TrueColor #{:02X}{:02X}{:02X} on {n} object(s).",
                r, g, b
            ));
            n
        } else {
            0
        }
    }

    /// Rollover tooltip summary for a hovered entity: `(type_name, layer, argb, geometry_detail)`.
    pub fn rollover_entity_summary(&self, id: &ObjectId) -> Option<(String, String, u32, String)> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let obj = snap.objects.get(id)?;
        let r = snap.read(id.clone());
        let ty = obj.short_type().to_string();
        let layer_raw = r.field("Layer").text().to_string();
        let layer = if layer_raw.is_empty() {
            "0".to_string()
        } else {
            layer_raw
        };
        let argb = tab
            .cached_scene
            .as_ref()
            .and_then(|sc| sc.items.iter().find(|it| it.entity == *id))
            .map(|it| it.paint.argb)
            .unwrap_or_else(|| r.field("ColorArgb").number(0xFFE4_E8EFu32 as f64) as u32);
        let detail = match ty.as_str() {
            "Line" => {
                let a = r.field("StartPoint").vector(Vec3::ZERO);
                let b = r.field("EndPoint").vector(Vec3::ZERO);
                let len = (b - a).length();
                format!("Length: {:.2}", len)
            }
            "Circle" => {
                let rad = r.field("Radius").number(0.0);
                format!("Radius: {:.2}  Dia: {:.2}", rad, rad * 2.0)
            }
            "Arc" => {
                let rad = r.field("Radius").number(0.0);
                let s = r.field("StartAngle").number(0.0);
                let e = r.field("EndAngle").number(0.0);
                format!("R: {:.2}  {:.1}°..{:.1}°", rad, s, e)
            }
            "Text" | "MText" | "Attribute" => {
                let val: String = r.field("Value").text().chars().take(28).collect();
                let h = r.field("Height").number(2.5);
                format!("H: {:.2}  \"{}\"", h, val)
            }
            "Insert" => {
                let bname = r.field("Block").field("Name").text().to_string();
                format!("Block: {}", if bname.is_empty() { "?" } else { &bname })
            }
            "Hatch" => {
                let pat = r.field("PatternName").text().to_string();
                format!("Pattern: {}", if pat.is_empty() { "SOLID" } else { &pat })
            }
            "Polyline2D" | "LwPolyline" | "Polyline" => {
                let vc = r.field("Vertexes").items().len();
                let cl = if r.field("IsClosed").boolean(false) { "Closed" } else { "Open" };
                format!("{vc} vertices ({cl})")
            }
            _ => format!("ID: {}", id.as_str()),
        };
        Some((ty, layer, argb, detail))
    }

    pub fn apply_selected_property(&mut self, property: &str, raw_value: &str) -> bool {
        self.apply_selected_property_filtered(property, raw_value, None)
    }

    /// Batch-applies a property change atomically to all selected entities matching `type_filter`.
    pub fn apply_selected_property_filtered(
        &mut self,
        property: &str,
        raw_value: &str,
        type_filter: Option<&str>,
    ) -> bool {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            self.log_error("No entity selected.");
            return false;
        }
        let filter_norm = type_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
        let trimmed = raw_value.trim();

        // Support lightweight arithmetic expressions (e.g. `25*2`, `10+5`, `pi*4`) in numeric property edits
        let parsed_num: Option<f64> = trimmed
            .parse::<f64>()
            .ok()
            .or_else(|| crate::studio_command_catalog::StudioCommandCatalog::eval_numeric(trimmed));

        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for id in &sel {
            if let Some(obj) = snap.objects.get(id) {
                if !filter_norm.map_or(true, |ft| obj.short_type().eq_ignore_ascii_case(ft)) {
                    continue;
                }
                let mut updated = (**obj).clone();
                let r = snap.read(id.clone());
                match property {
                    "Start X" | "Start Y" | "End X" | "End Y" | "Center X" | "Center Y"
                    | "Position X" | "Position Y" | "Scale X" | "Scale Y" => {
                        let Some(num) = parsed_num else {
                            continue;
                        };
                        let (vec_prop, is_x, def_v) = match property {
                            "Start X" => ("StartPoint", true, Vec3::ZERO),
                            "Start Y" => ("StartPoint", false, Vec3::ZERO),
                            "End X" => ("EndPoint", true, Vec3::ZERO),
                            "End Y" => ("EndPoint", false, Vec3::ZERO),
                            "Center X" => ("Center", true, Vec3::ZERO),
                            "Center Y" => ("Center", false, Vec3::ZERO),
                            "Position X" => ("Position", true, Vec3::ZERO),
                            "Position Y" => ("Position", false, Vec3::ZERO),
                            "Scale X" => ("Scale", true, Vec3::new(1.0, 1.0, 1.0)),
                            _ => ("Scale", false, Vec3::new(1.0, 1.0, 1.0)),
                        };
                        let mut v = r.field(vec_prop).vector(def_v);
                        if is_x {
                            v.x = num;
                        } else {
                            v.y = num;
                        }
                        updated
                            .properties
                            .insert(vec_prop.to_string(), ShadowValue::from_vec3(v, false));
                    }
                    "Diameter" => {
                        let Some(d) = parsed_num else {
                            continue;
                        };
                        if d > 0.0 {
                            updated
                                .properties
                                .insert("Radius".into(), ShadowValue::from_f64(d * 0.5));
                        }
                    }
                    "Lineweight" => {
                        let lw_raw = if let Some(n) = parsed_num {
                            n.round() as i16
                        } else {
                            Self::all_lineweight_options()
                                .iter()
                                .find(|(lbl, _)| lbl.eq_ignore_ascii_case(trimmed))
                                .map(|(_, v)| *v)
                                .unwrap_or(-1)
                        };
                        updated
                            .properties
                            .insert("Lineweight".into(), ShadowValue::from_f64(lw_raw as f64));
                    }
                    "Transparency" => {
                        let clean = trimmed.trim_end_matches('%').trim();
                        let val = if clean.eq_ignore_ascii_case("bylayer") {
                            0.0
                        } else {
                            clean.parse::<f64>().unwrap_or(0.0).clamp(0.0, 90.0)
                        };
                        updated
                            .properties
                            .insert("Transparency".into(), ShadowValue::from_f64(val));
                    }
                    "Color" => {
                        if trimmed.eq_ignore_ascii_case("bylayer") {
                            updated.properties.remove("ColorArgb");
                            let mut cfields = BTreeMap::new();
                            cfields.insert("Index".into(), ShadowValue::from_f64(256.0));
                            cfields.insert("IsByLayer".into(), ShadowValue::from_bool(true));
                            cfields.insert("IsByBlock".into(), ShadowValue::from_bool(false));
                            cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(false));
                            updated.properties.insert(
                                "Color".into(),
                                ShadowValue::Structure(netdxf_shadow::Structure {
                                    type_name: "netDxf.AciColor".into(),
                                    fields: cfields,
                                }),
                            );
                        } else if trimmed.eq_ignore_ascii_case("byblock") {
                            updated.properties.remove("ColorArgb");
                            let mut cfields = BTreeMap::new();
                            cfields.insert("Index".into(), ShadowValue::from_f64(0.0));
                            cfields.insert("IsByLayer".into(), ShadowValue::from_bool(false));
                            cfields.insert("IsByBlock".into(), ShadowValue::from_bool(true));
                            cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(false));
                            updated.properties.insert(
                                "Color".into(),
                                ShadowValue::Structure(netdxf_shadow::Structure {
                                    type_name: "netDxf.AciColor".into(),
                                    fields: cfields,
                                }),
                            );
                        } else if let Some(hex) = trimmed.strip_prefix('#') {
                            if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                                let rr = ((rgb >> 16) & 0xFF) as u8;
                                let gg = ((rgb >> 8) & 0xFF) as u8;
                                let bb = (rgb & 0xFF) as u8;
                                let argb = 0xFF00_0000u32 | (rgb & 0x00FF_FFFF);
                                updated
                                    .properties
                                    .insert("ColorArgb".into(), ShadowValue::from_f64(argb as f64));
                                let mut cfields = BTreeMap::new();
                                cfields.insert("Index".into(), ShadowValue::from_f64(7.0));
                                cfields.insert("R".into(), ShadowValue::from_f64(rr as f64));
                                cfields.insert("G".into(), ShadowValue::from_f64(gg as f64));
                                cfields.insert("B".into(), ShadowValue::from_f64(bb as f64));
                                cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(true));
                                cfields.insert("IsByLayer".into(), ShadowValue::from_bool(false));
                                cfields.insert("IsByBlock".into(), ShadowValue::from_bool(false));
                                updated.properties.insert(
                                    "Color".into(),
                                    ShadowValue::Structure(netdxf_shadow::Structure {
                                        type_name: "netDxf.AciColor".into(),
                                        fields: cfields,
                                    }),
                                );
                            }
                        } else if let Some(aci) = parsed_num {
                            let idx = (aci.round() as i16).clamp(0, 256);
                            let argb = aci_to_argb(idx);
                            updated
                                .properties
                                .insert("ColorArgb".into(), ShadowValue::from_f64(argb as f64));
                            let mut cfields = BTreeMap::new();
                            cfields.insert("Index".into(), ShadowValue::from_f64(idx as f64));
                            cfields.insert("IsByLayer".into(), ShadowValue::from_bool(idx == 256));
                            cfields.insert("IsByBlock".into(), ShadowValue::from_bool(idx == 0));
                            cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(false));
                            updated.properties.insert(
                                "Color".into(),
                                ShadowValue::Structure(netdxf_shadow::Structure {
                                    type_name: "netDxf.AciColor".into(),
                                    fields: cfields,
                                }),
                            );
                        }
                    }
                    _ => {
                        let shadow_val = if let Some(n) = parsed_num {
                            ShadowValue::from_f64(n)
                        } else if trimmed.eq_ignore_ascii_case("true")
                            || trimmed.eq_ignore_ascii_case("yes")
                        {
                            ShadowValue::from_bool(true)
                        } else if trimmed.eq_ignore_ascii_case("false")
                            || trimmed.eq_ignore_ascii_case("no")
                        {
                            ShadowValue::from_bool(false)
                        } else {
                            ShadowValue::from_string(raw_value)
                        };
                        updated
                            .properties
                            .insert(property.to_string(), shadow_val);
                    }
                }
                upserts.push(updated);
            }
        }
        let n = upserts.len();
        if n > 0 && self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Set {property} = '{raw_value}' on {n} object(s)."));
            true
        } else {
            false
        }
    }

    /// Concise engineering description displayed in the Properties Inspector footer.
    pub fn property_description(name: &str) -> &'static str {
        match name {
            "Drawing" => "Active drawing summary, view projection, and drafting aids. Select objects to inspect geometry.",
            "Document" => "File name or title of the currently active CAD document tab.",
            "Layout" => "Active Model or Paper Space layout tab rendered in the viewport.",
            "Revision" => "Immutable Shadow document snapshot revision counter incremented on each edit.",
            "Entities" | "Total Objects" => "Total drawable CAD entities and indexed Shadow objects in this document.",
            "Layers" | "Blocks" => "Number of layer table entries and reusable block definitions in the drawing.",
            "Projection" => "Active viewport camera projection mode (Top 2D, SE Isometric, or Perspective).",
            "Visual Style" => "Active viewport rendering engine (FerroUI Vector, ProGPU Raster, Skia Raster, or SVG Preview).",
            "Zoom" => "Current viewport magnification factor relative to world drawing units.",
            "Display Grid (F7)" => "Toggles the viewport background engineering grid and origin axes.",
            "Snap Mode (F9)" => "Constrains pointer input to discrete grid snap spacing increments.",
            "Ortho Mode (F8)" => "Restricts cursor drafting movements strictly to horizontal or vertical axes.",
            "Polar Tracking (F10)" => "Displays angular alignment guides along configured polar angle increments.",
            "Object Snap (F3)" => "Snaps drafting points precisely to endpoints, midpoints, centers, and intersections.",
            "Lineweight (LWT)" => "Displays true entity and layer lineweight thicknesses inside the viewport.",
            "Quick Properties" => "Shows a compact floating inspector card near the top-left when objects are selected.",
            "Color" => "Specifies object display color (ByLayer, ByBlock, ACI index, or RGB TrueColor).",
            "Layer" => "Assigns object(s) to a drawing layer, inheriting ByLayer color, linetype, and lineweight.",
            "Linetype" => "Controls the dash-dot stroke pattern (ByLayer, Continuous, DASHED, CENTER, HIDDEN, etc.).",
            "LinetypeScale" => "Per-object scale multiplier applied on top of global LTSCALE.",
            "Lineweight" => "Specifies plotted & display stroke thickness (ByLayer, Default, or 0.00–2.11 mm).",
            "Transparency" => "Controls object opacity transparency percentage (ByLayer or 0–90%).",
            "Handle" => "Unique immutable DXF hexadecimal entity identifier inside this document.",
            "Start X" | "Start Y" => "Coordinates of the line segment start endpoint in World Coordinate System (WCS).",
            "End X" | "End Y" => "Coordinates of the line segment end endpoint in World Coordinate System (WCS).",
            "Delta X" | "Delta Y" => "Signed horizontal/vertical span between start and end points (read-only).",
            "Length" => "Computed total geometric length of the selected curve or polyline (read-only).",
            "Angle" => "Computed orientation angle measured counter-clockwise from +X axis (read-only).",
            "Center X" | "Center Y" => "WCS center point coordinates for circles, arcs, and ellipses.",
            "Radius" => "Distance from center to perimeter; supports arithmetic expressions (e.g. 25*2).",
            "Diameter" => "Full width through center (2 × Radius); editing automatically updates Radius.",
            "Circumference" | "Arc Length" => "Computed perimeter or swept arc length (read-only).",
            "Area" => "Computed enclosed 2D geometric area (read-only).",
            "StartAngle" | "EndAngle" | "Total Angle" => "Start, end, and swept angular bounds of an arc in degrees.",
            "Vertices" => "Number of control vertices along the polyline (read-only).",
            "IsClosed" => "Connects the last vertex back to the first vertex to form a closed loop.",
            "Value" => "Text string contents rendered for single-line TEXT, MTEXT, or block attributes.",
            "Height" => "Nominal character height in drawing units.",
            "Rotation" => "Rotation angle in degrees counter-clockwise around the insertion/base point.",
            "Position X" | "Position Y" => "Insertion or anchor position coordinates in WCS.",
            "Scale X" | "Scale Y" => "Non-uniform X/Y scale factors applied to the block reference.",
            "PatternName" => "Hatch fill pattern identifier (SOLID, ANSI31, ANSI37, CROSS, DOTS, NET, BRICK).",
            "PatternScale" => "Scale factor controlling spacing of hatch pattern lines.",
            "PatternAngle" => "Rotation angle of the hatch pattern in degrees.",
            _ => "Inspect or edit this CAD object property; numeric fields support math expressions.",
        }
    }

    // -------------------------------------------------------------------------
    // 2. Layers Palette & Layer States
    // -------------------------------------------------------------------------

    pub fn layer_rows(&self, filter: &str) -> Vec<LayerRow> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let needle = filter.trim().to_ascii_lowercase();

        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for eid in &snap.entity_ids {
            let layer = snap.read(eid.clone()).field("Layer").text().to_string();
            let key = if layer.is_empty() { "0".to_string() } else { layer };
            *counts.entry(key).or_insert(0) += 1;
        }

        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut rows = Vec::new();
        for obj in snap.objects.values() {
            if obj.short_type() == "Layer" {
                let r = snap.read(obj.id.clone());
                let name = r.field("Name").text().to_string();
                if name.is_empty() || !seen.insert(name.clone()) {
                    continue;
                }
                if !needle.is_empty() && !name.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                let color_struct = r.field("Color");
                let color_index = if color_struct.exists() {
                    color_struct.field("Index").number(7.0) as i16
                } else {
                    r.field("ColorIndex").number(7.0) as i16
                };
                let color_argb = if r.field("ColorArgb").exists() {
                    r.field("ColorArgb").number(aci_to_argb(color_index) as f64) as u32
                } else {
                    aci_to_argb(color_index)
                };
                let lt_raw = r.field("Linetype").text().to_string();
                let linetype = if lt_raw.is_empty() {
                    "Continuous".to_string()
                } else {
                    lt_raw
                };
                let lw_raw = r.field("Lineweight").number(-3.0) as i16;
                let transparency = r.field("Transparency").number(0.0) as i16;
                let plot = r.field("Plot").boolean(true);
                rows.push(LayerRow {
                    object_id: obj.id.as_str().to_string(),
                    visible: r.field("IsVisible").boolean(true),
                    frozen: r.field("IsFrozen").boolean(false),
                    locked: r.field("IsLocked").boolean(false),
                    plot,
                    color_index,
                    color_argb,
                    linetype,
                    lineweight: format_lineweight_label(lw_raw),
                    transparency,
                    is_current: tab.current_layer.eq_ignore_ascii_case(&name),
                    entity_count: counts.get(&name).copied().unwrap_or(0),
                    name,
                });
            }
        }
        // Also surface any layer referenced by entities that doesn't yet have a Layer table object
        for (layer_name, cnt) in counts {
            if seen.insert(layer_name.clone())
                && (needle.is_empty() || layer_name.to_ascii_lowercase().contains(&needle))
            {
                rows.push(LayerRow {
                    object_id: format!("O:Layer:{layer_name}"),
                    visible: true,
                    frozen: false,
                    locked: false,
                    plot: true,
                    color_index: 7,
                    color_argb: aci_to_argb(7),
                    linetype: "Continuous".into(),
                    lineweight: "Default".into(),
                    transparency: 0,
                    is_current: tab.current_layer.eq_ignore_ascii_case(&layer_name),
                    entity_count: cnt,
                    name: layer_name,
                });
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    pub fn set_layer_color_rgb(&mut self, layer_name: &str, r: u8, g: u8, b: u8) -> bool {
        let argb = 0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        let snap = self.active_doc().studio.current_snapshot();
        let found = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        });
        let mut updated = if let Some(obj) = found {
            (**obj).clone()
        } else {
            let mut obj = ShadowObject::new(
                ObjectId::new(format!("O:Layer:{layer_name}")),
                "netDxf.Tables.Layer",
            );
            obj.kind = ShadowObjectKind::TABLE;
            obj.properties
                .insert("Name".into(), ShadowValue::from_string(layer_name));
            obj.properties
                .insert("IsVisible".into(), ShadowValue::from_bool(true));
            obj
        };
        updated
            .properties
            .insert("ColorArgb".into(), ShadowValue::from_f64(argb as f64));
        let mut cfields = BTreeMap::new();
        cfields.insert("Index".into(), ShadowValue::from_f64(7.0));
        cfields.insert("R".into(), ShadowValue::from_f64(r as f64));
        cfields.insert("G".into(), ShadowValue::from_f64(g as f64));
        cfields.insert("B".into(), ShadowValue::from_f64(b as f64));
        cfields.insert("UseTrueColor".into(), ShadowValue::from_bool(true));
        cfields.insert("IsByLayer".into(), ShadowValue::from_bool(false));
        cfields.insert("IsByBlock".into(), ShadowValue::from_bool(false));
        updated.properties.insert(
            "Color".into(),
            ShadowValue::Structure(netdxf_shadow::Structure {
                type_name: "netDxf.AciColor".into(),
                fields: cfields,
            }),
        );
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!(
                "Layer '{layer_name}' color set to #{:02X}{:02X}{:02X}.",
                r, g, b
            ));
        }
        ok
    }

    pub fn set_layer_linetype(&mut self, layer_name: &str, linetype: &str) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(obj) = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        }) else {
            return false;
        };
        let mut updated = (**obj).clone();
        updated
            .properties
            .insert("Linetype".into(), ShadowValue::from_string(linetype));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!("Layer '{layer_name}' linetype = {linetype}."));
        }
        ok
    }

    pub fn set_layer_lineweight(&mut self, layer_name: &str, raw_lw: i16) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(obj) = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        }) else {
            return false;
        };
        let mut updated = (**obj).clone();
        updated
            .properties
            .insert("Lineweight".into(), ShadowValue::from_f64(raw_lw as f64));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!(
                "Layer '{layer_name}' lineweight = {}.",
                format_lineweight_label(raw_lw)
            ));
        }
        ok
    }

    pub fn set_layer_plot(&mut self, layer_name: &str, plot: bool) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(obj) = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        }) else {
            return false;
        };
        let mut updated = (**obj).clone();
        updated
            .properties
            .insert("Plot".into(), ShadowValue::from_bool(plot));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!("Layer '{layer_name}' Plot = {plot}."));
        }
        ok
    }

    pub fn set_layer_transparency(&mut self, layer_name: &str, pct: i16) -> bool {
        let clamped = pct.clamp(0, 90);
        let snap = self.active_doc().studio.current_snapshot();
        let Some(obj) = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        }) else {
            return false;
        };
        let mut updated = (**obj).clone();
        updated
            .properties
            .insert("Transparency".into(), ShadowValue::from_f64(clamped as f64));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            self.log_info(format!("Layer '{layer_name}' Transparency = {clamped}%."));
        }
        ok
    }

    pub fn all_linetype_names(&self) -> Vec<String> {
        let snap = self.active_doc().studio.current_snapshot();
        let mut set: BTreeSet<String> = BTreeSet::new();
        for builtin in ["ByLayer", "Continuous", "DASHED", "CENTER", "HIDDEN", "PHANTOM", "DOT"] {
            set.insert(builtin.to_string());
        }
        for obj in snap.objects.values() {
            if obj.short_type() == "Linetype" {
                let n = snap.read(obj.id.clone()).field("Name").text().to_string();
                if !n.is_empty() {
                    set.insert(n);
                }
            }
        }
        set.into_iter().collect()
    }

    pub fn all_lineweight_options() -> &'static [(&'static str, i16)] {
        &[
            ("ByLayer", -1),
            ("ByBlock", -2),
            ("Default", -3),
            ("0.00 mm", 0),
            ("0.05 mm", 5),
            ("0.09 mm", 9),
            ("0.13 mm", 13),
            ("0.15 mm", 15),
            ("0.18 mm", 18),
            ("0.20 mm", 20),
            ("0.25 mm", 25),
            ("0.30 mm", 30),
            ("0.35 mm", 35),
            ("0.40 mm", 40),
            ("0.50 mm", 50),
            ("0.53 mm", 53),
            ("0.60 mm", 60),
            ("0.70 mm", 70),
            ("0.80 mm", 80),
            ("0.90 mm", 90),
            ("1.00 mm", 100),
            ("1.20 mm", 120),
            ("1.40 mm", 140),
            ("2.11 mm", 211),
        ]
    }

    pub fn delete_layer(&mut self, layer_name: &str) -> bool {
        if layer_name.eq_ignore_ascii_case("0")
            || self.active_doc().current_layer.eq_ignore_ascii_case(layer_name)
        {
            self.log_error("Cannot delete layer '0' or the current layer.");
            return false;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let in_use = snap.entity_ids.iter().any(|eid| {
            snap.read(eid.clone())
                .field("Layer")
                .text()
                .eq_ignore_ascii_case(layer_name)
        });
        if in_use {
            self.log_error(format!("Layer '{layer_name}' is in use and cannot be deleted."));
            return false;
        }
        let id = ObjectId::new(format!("O:Layer:{layer_name}"));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(Vec::new(), vec![id]);
        if ok {
            self.log_info(format!("Deleted layer '{layer_name}'."));
        }
        ok
    }

    /// Renames a non-zero layer and updates all entity `Layer` references + `current_layer`.
    pub fn rename_layer(&mut self, old_name: &str, new_name: &str) -> bool {
        let new_trimmed = new_name.trim();
        if old_name.eq_ignore_ascii_case("0") {
            self.log_error("Cannot rename layer '0'.");
            return false;
        }
        if new_trimmed.is_empty() || new_trimmed.eq_ignore_ascii_case(old_name) {
            return false;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let exists = snap.objects.values().any(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(new_trimmed)
        });
        if exists {
            self.log_error(format!("Layer '{new_trimmed}' already exists."));
            return false;
        }
        let mut upserts = Vec::new();
        let mut removals = Vec::new();
        if let Some(orig) = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(old_name)
        }) {
            removals.push(orig.id.clone());
            let mut renamed = (**orig).clone();
            renamed.id = ObjectId::new(format!("O:Layer:{new_trimmed}"));
            renamed
                .properties
                .insert("Name".into(), ShadowValue::from_string(new_trimmed));
            upserts.push(renamed);
        }
        for eid in &snap.entity_ids {
            if snap
                .read(eid.clone())
                .field("Layer")
                .text()
                .eq_ignore_ascii_case(old_name)
            {
                if let Some(orig) = snap.objects.get(eid) {
                    let mut u = (**orig).clone();
                    u.properties
                        .insert("Layer".into(), ShadowValue::from_string(new_trimmed));
                    upserts.push(u);
                }
            }
        }
        if upserts.is_empty() {
            return false;
        }
        let ok = self.active_doc_mut().commit_patch_ops(upserts, removals);
        if ok {
            if self.active_doc().current_layer.eq_ignore_ascii_case(old_name) {
                self.active_doc_mut().current_layer = new_trimmed.to_string();
            }
            self.log_info(format!("Renamed layer '{old_name}' -> '{new_trimmed}'."));
        }
        ok
    }

    /// Real Quick Select (`QSELECT`) filtering entities by Type + Property + Operator + Value.
    pub fn quick_select(
        &mut self,
        entity_type: &str,
        property: &str,
        operator: &str,
        value: &str,
        include_in_new: bool,
    ) -> usize {
        let snap = self.active_doc().studio.current_snapshot();
        let type_all = entity_type.trim().is_empty() || entity_type.eq_ignore_ascii_case("All");
        let val_trim = value.trim();
        let val_num = val_trim.parse::<f64>().ok();
        let mut matched_ids = Vec::new();
        for eid in &snap.entity_ids {
            let Some(obj) = snap.objects.get(eid) else {
                continue;
            };
            if !type_all && !obj.short_type().eq_ignore_ascii_case(entity_type) {
                continue;
            }
            let r = snap.read(eid.clone());
            let cond = if operator.eq_ignore_ascii_case("Select All") || val_trim.is_empty() {
                true
            } else {
                let (str_val, num_val) = match property {
                    "Layer" => {
                        let l = r.field("Layer").text().to_string();
                        (if l.is_empty() { "0".to_string() } else { l }, None)
                    }
                    "Linetype" => {
                        let lt = r.field("Linetype").text().to_string();
                        (if lt.is_empty() { "ByLayer".to_string() } else { lt }, None)
                    }
                    "Radius" => {
                        let n = r.field("Radius").number(f64::NAN);
                        (format!("{n:.4}"), if n.is_finite() { Some(n) } else { None })
                    }
                    "Length" => {
                        if obj.short_type() == "Line" {
                            let d = (r.field("EndPoint").vector(Vec3::ZERO)
                                - r.field("StartPoint").vector(Vec3::ZERO))
                            .length();
                            (format!("{d:.4}"), Some(d))
                        } else {
                            (String::new(), None)
                        }
                    }
                    "Height" => {
                        let n = r.field("Height").number(f64::NAN);
                        (format!("{n:.4}"), if n.is_finite() { Some(n) } else { None })
                    }
                    "Value" | "Text" => (r.field("Value").text().to_string(), None),
                    _ => (r.field(property).text().to_string(), None),
                };
                match operator {
                    "=" | "Equals" => match (num_val, val_num) {
                        (Some(a), Some(b)) => (a - b).abs() < 1e-4,
                        _ => str_val.eq_ignore_ascii_case(val_trim),
                    },
                    "!=" | "Not Equal" => match (num_val, val_num) {
                        (Some(a), Some(b)) => (a - b).abs() >= 1e-4,
                        _ => !str_val.eq_ignore_ascii_case(val_trim),
                    },
                    ">" | "Greater Than" => match (num_val, val_num) {
                        (Some(a), Some(b)) => a > b,
                        _ => false,
                    },
                    "<" | "Less Than" => match (num_val, val_num) {
                        (Some(a), Some(b)) => a < b,
                        _ => false,
                    },
                    _ => str_val
                        .to_ascii_lowercase()
                        .contains(&val_trim.to_ascii_lowercase()),
                }
            };
            if (include_in_new && cond) || (!include_in_new && !cond) {
                matched_ids.push(eid.clone());
            }
        }
        let count = matched_ids.len();
        self.active_doc_mut().studio.selection = matched_ids;
        self.log_info(format!(
            "QSELECT selected {count} object(s) ({entity_type} · {property} {operator} '{val_trim}')."
        ));
        count
    }

    /// Matches Layer, Color, Linetype, LinetypeScale, and Lineweight from the first selected
    /// entity onto all other selected entities (or assigns current layer if only 1 is selected).
    pub fn apply_match_properties(&mut self) -> bool {
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            self.log_info("MATCHPROP: Select source and target objects first.");
            return false;
        }
        if sel.len() == 1 {
            return self.assign_current_layer_to_selection() > 0;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let Some(src) = snap.objects.get(&sel[0]) else {
            return false;
        };
        let mut upserts = Vec::new();
        for id in sel.iter().skip(1) {
            if let Some(orig) = snap.objects.get(id) {
                let mut u = (**orig).clone();
                for k in ["Layer", "Color", "ColorArgb", "Linetype", "LinetypeScale", "Lineweight", "Transparency"] {
                    if let Some(v) = src.properties.get(k) {
                        u.properties.insert(k.to_string(), v.clone());
                    } else if k == "ColorArgb" {
                        u.properties.remove(k);
                    }
                }
                upserts.push(u);
            }
        }
        let count = upserts.len();
        let ok = !upserts.is_empty() && self.active_doc_mut().commit_patch_ops(upserts, Vec::new());
        if ok {
            self.log_info(format!(
                "MATCHPROP copied Layer/Color/Linetype/Lineweight to {count} object(s)."
            ));
        }
        ok
    }

    /// Returns indexed Health diagnostics preserving the original index for accurate `Locate`.
    pub fn health_issue_rows(&self, severity_filter: &str) -> Vec<HealthIssueRow> {
        let f = severity_filter.trim().to_ascii_lowercase();
        self.last_health_diagnostics
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| {
                let lower = line.to_ascii_lowercase();
                let sev = if lower.contains("error") {
                    "Error"
                } else if lower.contains("warn") {
                    "Warning"
                } else {
                    "Info"
                };
                if !f.is_empty() && f != "all" && !sev.to_ascii_lowercase().starts_with(&f) {
                    return None;
                }
                let (code, msg) = line
                    .split_once(':')
                    .map(|(c, m)| (c.trim().to_string(), m.trim().to_string()))
                    .unwrap_or_else(|| (format!("H{:03}", idx + 1), line.clone()));
                Some(HealthIssueRow {
                    original_index: idx,
                    severity: sev.to_string(),
                    code,
                    message: msg,
                    object_id: format!("issue-{}", idx + 1),
                })
            })
            .collect()
    }

    pub fn create_layer(&mut self, name: &str, color_index: i16) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let id = ObjectId::new(format!("O:Layer:{trimmed}"));
        let mut obj = ShadowObject::new(id, "netDxf.Tables.Layer");
        obj.kind = ShadowObjectKind::OBJECT;
        obj.properties
            .insert("Name".into(), ShadowValue::from_string(trimmed));
        obj.properties
            .insert("IsVisible".into(), ShadowValue::from_bool(true));
        obj.properties
            .insert("IsFrozen".into(), ShadowValue::from_bool(false));
        obj.properties
            .insert("IsLocked".into(), ShadowValue::from_bool(false));
        obj.properties
            .insert("ColorIndex".into(), ShadowValue::from_f64(color_index as f64));
        obj.properties.insert(
            "ColorArgb".into(),
            ShadowValue::from_f64(aci_to_argb(color_index) as f64),
        );
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![obj], Vec::new());
        if ok {
            self.log_info(format!("Created layer '{trimmed}'."));
        }
        ok
    }

    pub fn set_current_layer(&mut self, name: &str) {
        self.active_doc_mut().current_layer = name.to_string();
        self.log_info(format!("Current layer set to '{name}'."));
    }

    pub fn toggle_layer_flag(&mut self, layer_name: &str, prop: &str) -> bool {
        let snap = self.active_doc().studio.current_snapshot();
        let found = snap.objects.values().find(|o| {
            o.short_type() == "Layer"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(layer_name)
        });
        let (mut updated, current_val) = if let Some(obj) = found {
            let cur = snap.read(obj.id.clone()).field(prop).boolean(prop == "IsVisible");
            ((**obj).clone(), cur)
        } else {
            let mut obj = ShadowObject::new(
                ObjectId::new(format!("O:Layer:{layer_name}")),
                "netDxf.Tables.Layer",
            );
            obj.properties
                .insert("Name".into(), ShadowValue::from_string(layer_name));
            obj.properties
                .insert("IsVisible".into(), ShadowValue::from_bool(true));
            obj.properties
                .insert("IsFrozen".into(), ShadowValue::from_bool(false));
            obj.properties
                .insert("IsLocked".into(), ShadowValue::from_bool(false));
            (obj, prop == "IsVisible")
        };
        let next = !current_val;
        updated
            .properties
            .insert(prop.to_string(), ShadowValue::from_bool(next));
        let mut upserts = vec![updated];
        // Also propagate IsVisible / IsFrozen onto entities on this layer so RenderScene immediately reflects it
        if prop == "IsVisible" || prop == "IsFrozen" {
            let ent_visible = if prop == "IsVisible" { next } else { !next };
            for eid in &snap.entity_ids {
                if let Some(ent) = snap.objects.get(eid) {
                    let elayer = snap.read(eid.clone()).field("Layer").text().to_string();
                    if elayer.eq_ignore_ascii_case(layer_name) {
                        let mut e_upd = (**ent).clone();
                        e_upd
                            .properties
                            .insert("IsVisible".into(), ShadowValue::from_bool(ent_visible));
                        upserts.push(e_upd);
                    }
                }
            }
        }
        let ok = self.active_doc_mut().commit_patch_ops(upserts, Vec::new());
        if ok {
            self.log_info(format!("Layer '{layer_name}' {prop} = {next}."));
        }
        ok
    }

    pub fn isolate_selected_layers(&mut self) {
        let snap = self.active_doc().studio.current_snapshot();
        let sel = self.active_doc().studio.selection.clone();
        if sel.is_empty() {
            self.log_error("Select entities to isolate their layers.");
            return;
        }
        let mut keep: BTreeSet<String> = BTreeSet::new();
        for id in &sel {
            let l = snap.read(id.clone()).field("Layer").text().to_string();
            keep.insert(if l.is_empty() { "0".to_string() } else { l });
        }
        let all_layers = self.layer_rows("");
        let mut backup = BTreeMap::new();
        for l in &all_layers {
            backup.insert(l.name.clone(), l.visible);
            if !keep.contains(&l.name) && l.visible {
                self.toggle_layer_flag(&l.name, "IsVisible");
            }
        }
        self.active_doc_mut().isolated_layers_backup = Some(backup);
        self.log_info(format!("Isolated {} layer(s).", keep.len()));
    }

    pub fn unisolate_layers(&mut self) {
        let Some(backup) = self.active_doc_mut().isolated_layers_backup.take() else {
            self.log_info("No isolated layers to restore.");
            return;
        };
        let current = self.layer_rows("");
        for l in current {
            if let Some(&was_vis) = backup.get(&l.name) {
                if l.visible != was_vis {
                    self.toggle_layer_flag(&l.name, "IsVisible");
                }
            }
        }
        self.log_info("Restored isolated layers.");
    }

    pub fn capture_layer_state(&mut self, name: &str) {
        let rows = self.layer_rows("");
        let mut state_map = BTreeMap::new();
        for r in rows {
            state_map.insert(r.name, (r.visible, r.frozen, r.locked));
        }
        self.active_doc_mut()
            .captured_layer_states
            .insert(name.to_string(), state_map);
        self.log_info(format!("Captured layer state '{name}'."));
    }

    pub fn restore_layer_state(&mut self, name: &str) -> bool {
        let Some(saved) = self
            .active_doc()
            .captured_layer_states
            .get(name)
            .cloned()
        else {
            return false;
        };
        let cur = self.layer_rows("");
        for r in cur {
            if let Some(&(vis, frz, lck)) = saved.get(&r.name) {
                if r.visible != vis {
                    self.toggle_layer_flag(&r.name, "IsVisible");
                }
                if r.frozen != frz {
                    self.toggle_layer_flag(&r.name, "IsFrozen");
                }
                if r.locked != lck {
                    self.toggle_layer_flag(&r.name, "IsLocked");
                }
            }
        }
        self.log_info(format!("Restored layer state '{name}'."));
        true
    }

    // -------------------------------------------------------------------------
    // 3. Blocks & Attributes Palette
    // -------------------------------------------------------------------------

    pub fn block_rows(&self) -> Vec<BlockRow> {
        let snap = self.active_doc().studio.current_snapshot();
        let mut insert_counts: BTreeMap<String, usize> = BTreeMap::new();
        for eid in &snap.entity_ids {
            if let Some(obj) = snap.objects.get(eid) {
                if obj.short_type() == "Insert" {
                    if let Some(ShadowValue::Reference(r)) = obj.properties.get("Block") {
                        let bname = r
                            .id
                            .as_str()
                            .strip_prefix("O:Block:")
                            .unwrap_or(r.id.as_str())
                            .to_string();
                        *insert_counts.entry(bname).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut rows = Vec::new();
        for obj in snap.objects.values() {
            if obj.short_type() == "Block" {
                let name = snap.read(obj.id.clone()).field("Name").text().to_string();
                if name.starts_with('*') || name.is_empty() {
                    continue;
                }
                let ent_cnt = match obj.properties.get("Entities") {
                    Some(ShadowValue::Sequence(seq)) => seq.items.len(),
                    _ => 0,
                };
                rows.push(BlockRow {
                    object_id: obj.id.as_str().to_string(),
                    entity_count: ent_cnt,
                    insert_count: insert_counts.get(&name).copied().unwrap_or(0),
                    name,
                });
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    /// Extracts 2D preview line segments for a named Block definition so the Blocks palette
    /// can render a crisp live vector preview.
    pub fn block_preview_segments(&self, block_name: &str) -> Vec<((f64, f64), (f64, f64))> {
        let snap = self.active_doc().studio.current_snapshot();
        let block_obj = snap.objects.values().find(|o| {
            o.short_type() == "Block"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(block_name)
        });
        let Some(block_obj) = block_obj else {
            return Vec::new();
        };
        let mut segs: Vec<((f64, f64), (f64, f64))> = Vec::new();
        let Some(ShadowValue::Sequence(seq)) = block_obj.properties.get("Entities") else {
            return segs;
        };
        for item in &seq.items {
            let ShadowValue::Reference(rref) = item else {
                continue;
            };
            let Some(ent) = snap.objects.get(&rref.id) else {
                continue;
            };
            let er = snap.read(ent.id.clone());
            match ent.short_type() {
                "Line" => {
                    let a = er.field("StartPoint").vector(Vec3::ZERO);
                    let b = er.field("EndPoint").vector(Vec3::ZERO);
                    segs.push(((a.x, a.y), (b.x, b.y)));
                }
                "Circle" => {
                    let c = er.field("Center").vector(Vec3::ZERO);
                    let rad = er.field("Radius").number(1.0).max(0.01);
                    let steps = 28usize;
                    for i in 0..steps {
                        let t0 = (i as f64) * std::f64::consts::TAU / (steps as f64);
                        let t1 = ((i + 1) as f64) * std::f64::consts::TAU / (steps as f64);
                        segs.push((
                            (c.x + rad * t0.cos(), c.y + rad * t0.sin()),
                            (c.x + rad * t1.cos(), c.y + rad * t1.sin()),
                        ));
                    }
                }
                "Arc" => {
                    let c = er.field("Center").vector(Vec3::ZERO);
                    let rad = er.field("Radius").number(1.0).max(0.01);
                    let sa = er.field("StartAngle").number(0.0);
                    let ea = er.field("EndAngle").number(90.0);
                    let mut sweep = (ea - sa).rem_euclid(360.0);
                    if sweep <= 1e-6 {
                        sweep = 360.0;
                    }
                    let steps = 16usize;
                    for i in 0..steps {
                        let a0 = (sa + sweep * (i as f64) / (steps as f64)).to_radians();
                        let a1 = (sa + sweep * ((i + 1) as f64) / (steps as f64)).to_radians();
                        segs.push((
                            (c.x + rad * a0.cos(), c.y + rad * a0.sin()),
                            (c.x + rad * a1.cos(), c.y + rad * a1.sin()),
                        ));
                    }
                }
                "Polyline2D" | "LwPolyline" => {
                    let mut pts: Vec<(f64, f64)> = Vec::new();
                    if let Some(ShadowValue::Sequence(vseq)) = ent
                        .properties
                        .get("Vertexes")
                        .or_else(|| ent.properties.get("Vertices"))
                    {
                        for vi in &vseq.items {
                            if let Some(pt) = extract_shadow_xy(vi) {
                                pts.push(pt);
                            }
                        }
                    }
                    for w in pts.windows(2) {
                        segs.push((w[0], w[1]));
                    }
                    if er.field("IsClosed").boolean(false) && pts.len() >= 3 {
                        segs.push((pts[pts.len() - 1], pts[0]));
                    }
                }
                _ => {
                    if ent.properties.contains_key("Position") {
                        let p = er.field("Position").vector(Vec3::ZERO);
                        let d = 1.5;
                        segs.push(((p.x - d, p.y), (p.x + d, p.y)));
                        segs.push(((p.x, p.y - d), (p.x, p.y + d)));
                    }
                }
            }
            if segs.len() > 240 {
                break;
            }
        }
        segs
    }

    /// Generates a real engineering Markdown audit report for the active drawing (used by Agent Files).
    pub fn generate_drawing_audit_markdown(&self) -> String {
        let doc = self.active_doc();
        let snap = doc.studio.current_snapshot();
        let layers = self.layer_rows("");
        let blocks = self.block_rows();
        let issues = self.health_issue_rows("All");
        let mut out = format!(
            "# CAD Drawing Audit Report — {}\n\n- **Layout:** {}\n- **Revision:** r{}\n- **Entities:** {}\n- **Total Objects:** {}\n- **Layers:** {}\n- **Block Definitions:** {}\n\n## Layers\n| Layer | Entities | On | Frozen | Locked | Plot | Linetype | Lwt |\n| --- | ---: | :---: | :---: | :---: | :---: | --- | --- |\n",
            doc.title,
            doc.active_layout,
            snap.revision,
            snap.entity_ids.len(),
            snap.objects.len(),
            layers.len(),
            blocks.len()
        );
        for l in layers.iter().take(40) {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
                l.name,
                l.entity_count,
                if l.visible { "Yes" } else { "No" },
                if l.frozen { "Yes" } else { "No" },
                if l.locked { "Yes" } else { "No" },
                if l.plot { "Yes" } else { "No" },
                l.linetype,
                l.lineweight
            ));
        }
        out.push_str("\n## Block Definitions\n");
        if blocks.is_empty() {
            out.push_str("- _(No user block definitions)_\n");
        } else {
            for b in blocks.iter().take(30) {
                out.push_str(&format!(
                    "- `{}` — {} entities, {} inserts\n",
                    b.name, b.entity_count, b.insert_count
                ));
            }
        }
        out.push_str("\n## Health Findings\n");
        if issues.is_empty() {
            out.push_str("- No active health diagnostics (run `AUDIT` to scan).\n");
        } else {
            for h in issues.iter().take(30) {
                out.push_str(&format!(
                    "- **[{}]** `{}` — {} (`{}`)\n",
                    h.severity, h.code, h.message, h.object_id
                ));
            }
        }
        out
    }

    pub fn create_block_from_selection(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let entities = self.active_doc().studio.selection.clone();
        let ok = self
            .active_doc_mut()
            .studio
            .cad_create_block(trimmed, Vec3::ZERO, entities);
        if ok {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!("Created block '{trimmed}'."));
        }
        ok
    }

    pub fn insert_block_at(&mut self, block_name: &str, pos: Vec3, scale: f64, rotation_deg: f64) -> ObjectId {
        let mut props = BTreeMap::new();
        props.insert(
            "Layer".into(),
            ShadowValue::from_string(self.active_doc().current_layer.clone()),
        );
        props.insert("IsVisible".into(), ShadowValue::from_bool(true));
        props.insert(
            "ColorArgb".into(),
            ShadowValue::from_f64(aci_to_argb(self.active_doc().current_color_index) as f64),
        );
        props.insert("Normal".into(), ShadowValue::from_vec3(Vec3::UNIT_Z, false));
        props.insert(
            "Block".into(),
            ShadowValue::reference(ObjectId::new(format!("O:Block:{block_name}"))),
        );
        props.insert("Position".into(), ShadowValue::from_vec3(pos, false));
        props.insert(
            "Scale".into(),
            ShadowValue::from_vec3(Vec3::new(scale, scale, scale), false),
        );
        props.insert("Rotation".into(), ShadowValue::from_f64(rotation_deg));

        let id = ObjectId::new(format!(
            "E:Insert:{}",
            self.active_doc().studio.current_snapshot().objects.len() + 1
        ));
        let mut obj = ShadowObject::new(id.clone(), "netDxf.Entities.Insert");
        obj.kind = ShadowObjectKind::ENTITY;
        obj.properties = props;
        self.active_doc_mut().commit_patch_ops(vec![obj], Vec::new());
        self.log_info(format!(
            "Inserted block '{block_name}' at ({:.2},{:.2}).",
            pos.x, pos.y
        ));
        id
    }

    // -------------------------------------------------------------------------
    // 4. Symbols Palette (P&ID, Electrical, Piping)
    // -------------------------------------------------------------------------

    pub fn symbol_catalog_rows(&self, discipline_filter: &str) -> Vec<SymbolRow> {
        let needle = discipline_filter.trim().to_ascii_lowercase().replace('&', "");
        let show_all = needle.is_empty() || needle == "all";
        let mut out = Vec::new();
        let sources: [(&str, Vec<netdxf_shadow_symbols::SymbolDefinition>); 3] = [
            ("P&ID", PidSymbols::catalog()),
            ("Electrical", ElectricalSymbols::catalog()),
            ("Piping", PipingSymbols::catalog()),
        ];
        for (disc, syms) in sources {
            let disc_norm = disc.to_ascii_lowercase().replace('&', "");
            for s in syms {
                if !show_all
                    && !disc_norm.contains(&needle)
                    && !s.name.to_ascii_lowercase().contains(&needle)
                    && !s.id.to_ascii_lowercase().contains(&needle)
                    && !s.category.to_ascii_lowercase().contains(&needle)
                {
                    continue;
                }
                out.push(SymbolRow {
                    id: s.id,
                    name: s.name,
                    discipline: disc.to_string(),
                    category: s.category,
                    port_count: s.ports.len(),
                });
            }
        }
        out
    }

    /// Extracts 2D vector preview line segments for a catalog symbol so Tool Palettes
    /// can render crisp geometric vector thumbnails on every symbol card.
    pub fn symbol_preview_segments(&self, symbol_id: &str) -> Vec<((f64, f64), (f64, f64))> {
        let all = PidSymbols::catalog()
            .into_iter()
            .chain(ElectricalSymbols::catalog())
            .chain(PipingSymbols::catalog());
        let Some(sym) = all.into_iter().find(|s| s.id.eq_ignore_ascii_case(symbol_id)) else {
            return Vec::new();
        };
        let mut segs = Vec::new();
        for stroke in &sym.strokes {
            match stroke.kind {
                netdxf_shadow_symbols::SymbolStrokeKind::Line => {
                    if stroke.points.len() >= 2 {
                        for win in stroke.points.windows(2) {
                            segs.push(((win[0].x, win[0].y), (win[1].x, win[1].y)));
                        }
                    } else if (stroke.end - stroke.start).length() > 1e-6 {
                        segs.push(((stroke.start.x, stroke.start.y), (stroke.end.x, stroke.end.y)));
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Polyline => {
                    for win in stroke.points.windows(2) {
                        segs.push(((win[0].x, win[0].y), (win[1].x, win[1].y)));
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Circle
                | netdxf_shadow_symbols::SymbolStrokeKind::Arc => {
                    let c = stroke.points.first().copied().unwrap_or(stroke.start);
                    let r = stroke.radius.max(0.5);
                    let steps = 20usize;
                    for i in 0..steps {
                        let a0 = (i as f64 / steps as f64) * std::f64::consts::TAU;
                        let a1 = ((i + 1) as f64 / steps as f64) * std::f64::consts::TAU;
                        segs.push((
                            (c.x + r * a0.cos(), c.y + r * a0.sin()),
                            (c.x + r * a1.cos(), c.y + r * a1.sin()),
                        ));
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Text => {}
            }
        }
        for port in &sym.ports {
            let p = port.position;
            let s = 0.45;
            segs.push(((p.x - s, p.y), (p.x + s, p.y)));
            segs.push(((p.x, p.y - s), (p.x, p.y + s)));
        }
        segs
    }

    /// Inserts a discipline symbol's real vector strokes & label into the active drawing at `pos`,
    /// applying active `insert_scale` and `insert_rotation_deg`.
    pub fn insert_symbol_at(&mut self, symbol_id: &str, pos: Vec3) -> usize {
        let all = PidSymbols::catalog()
            .into_iter()
            .chain(ElectricalSymbols::catalog())
            .chain(PipingSymbols::catalog());
        let Some(sym) = all.into_iter().find(|s| s.id.eq_ignore_ascii_case(symbol_id)) else {
            self.log_error(format!("Unknown symbol '{symbol_id}'."));
            return 0;
        };

        let sc = self.aids.insert_scale.clamp(0.05, 100.0);
        let rad = self.aids.insert_rotation_deg.to_radians();
        let (sin_r, cos_r) = rad.sin_cos();
        let xform = |p: Vec3| -> Vec3 {
            let sx = p.x * sc;
            let sy = p.y * sc;
            Vec3::new(pos.x + sx * cos_r - sy * sin_r, pos.y + sx * sin_r + sy * cos_r, pos.z + p.z * sc)
        };

        let mut created = 0usize;
        for stroke in &sym.strokes {
            match stroke.kind {
                netdxf_shadow_symbols::SymbolStrokeKind::Line => {
                    if stroke.points.len() >= 2 {
                        for win in stroke.points.windows(2) {
                            self.commit_line(xform(win[0]), xform(win[1]));
                            created += 1;
                        }
                    } else if (stroke.end - stroke.start).length() > 1e-6 {
                        self.commit_line(xform(stroke.start), xform(stroke.end));
                        created += 1;
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Polyline => {
                    if stroke.points.len() >= 2 {
                        let pts: Vec<Vec3> = stroke.points.iter().map(|&p| xform(p)).collect();
                        self.commit_polyline(&pts, false);
                        created += 1;
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Circle
                | netdxf_shadow_symbols::SymbolStrokeKind::Arc => {
                    let ctr = stroke.points.first().copied().unwrap_or(stroke.start);
                    self.commit_circle(xform(ctr), (stroke.radius * sc).max(0.5));
                    created += 1;
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Text => {
                    if let Some(ref txt) = stroke.text {
                        self.commit_text(xform(stroke.start), txt, (2.5 * sc).max(0.5), false);
                        created += 1;
                    }
                }
            }
        }
        self.commit_text(pos + Vec3::new(0.0, -6.0, 0.0), &sym.name, 2.5, false);
        created += 1;
        self.log_info(format!(
            "Placed symbol '{}' ({created} primitives) at ({:.2},{:.2}).",
            sym.name, pos.x, pos.y
        ));
        created
    }

    // -------------------------------------------------------------------------
    // 5. Object Explorer Palette
    // -------------------------------------------------------------------------

    pub fn explorer_rows(&self, filter: &str, limit: usize) -> Vec<ExplorerRow> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let needle = filter.trim().to_ascii_lowercase();
        let sel: BTreeSet<&ObjectId> = tab.studio.selection.iter().collect();
        let mut rows = Vec::new();
        for eid in &snap.entity_ids {
            let Some(obj) = snap.objects.get(eid) else {
                continue;
            };
            let ty = obj.short_type().to_string();
            let r = snap.read(eid.clone());
            let layer_raw = r.field("Layer").text().to_string();
            let layer = if layer_raw.is_empty() {
                "0".to_string()
            } else {
                layer_raw
            };
            let summary = match ty.as_str() {
                "Text" | "MText" => r.field("Value").text().chars().take(48).collect(),
                "Circle" => format!("r={:.2}", r.field("Radius").number(0.0)),
                "Arc" => format!("r={:.2}", r.field("Radius").number(0.0)),
                "Insert" => {
                    let bn = r.field("Block").field("Name").text().to_string();
                    if bn.is_empty() {
                        format!("layer:{layer}")
                    } else {
                        bn
                    }
                }
                "Hatch" => {
                    let pn = r.field("PatternName").text().to_string();
                    if pn.is_empty() { "SOLID".into() } else { pn }
                }
                "Line" => {
                    let a = r.field("StartPoint").vector(Vec3::ZERO);
                    let b = r.field("EndPoint").vector(Vec3::ZERO);
                    format!("L={:.2}", (b - a).length())
                }
                _ => format!("layer:{layer}"),
            };
            if !needle.is_empty()
                && !ty.to_ascii_lowercase().contains(&needle)
                && !layer.to_ascii_lowercase().contains(&needle)
                && !eid.as_str().to_ascii_lowercase().contains(&needle)
                && !summary.to_ascii_lowercase().contains(&needle)
            {
                continue;
            }
            let color_argb = r.field("ColorArgb").number(0xFFE4_E8EFu32 as f64) as u32;
            let visible = r.field("IsVisible").boolean(true);
            rows.push(ExplorerRow {
                id: eid.as_str().to_string(),
                type_name: ty,
                layer,
                summary,
                color_argb,
                visible,
                selected: sel.contains(eid),
            });
            if rows.len() >= limit {
                break;
            }
        }
        rows
    }

    pub fn select_and_zoom_object(&mut self, id_str: &str) {
        let id = ObjectId::new(id_str);
        self.active_doc_mut().studio.selection = vec![id.clone()];
        let scene = self.active_doc_mut().render_scene();
        if let Some(item) = scene.items.iter().find(|it| it.entity == id) {
            if !item.bounds.is_empty() {
                fit_viewport_to_bounds(&mut self.active_doc_mut().viewport, item.bounds, 0.35);
            }
        }
        self.log_info(format!("Selected object '{id_str}'."));
    }

    // -------------------------------------------------------------------------
    // 6. Topology & Reference Graph Palette
    // -------------------------------------------------------------------------

    pub fn refresh_graph_summary(&mut self) -> Value {
        let ctx = ShadowMcpContext::new(self.active_doc().studio.current_snapshot());
        let stats = ShadowMcpTools::invoke(&ctx, "shadow.drawing.stats", &json!({}))
            .unwrap_or_else(|_| json!({}));
        let orphans = ShadowMcpTools::invoke(&ctx, "shadow.graph.orphans", &json!({}))
            .unwrap_or_else(|_| json!({}));
        let root_id = self.active_doc().studio.current_snapshot().root.to_string();
        let target_id = self
            .active_doc()
            .studio
            .selection
            .first()
            .map(ToString::to_string)
            .unwrap_or(root_id);
        let neighborhood = ShadowMcpTools::invoke(
            &ctx,
            "shadow.graph.neighborhood",
            &json!({ "objectId": target_id, "depth": 2 }),
        )
        .unwrap_or_else(|_| json!({}));
        let out = json!({
            "stats": stats,
            "orphans": orphans,
            "neighborhood": neighborhood,
        });
        self.last_graph_output = out.clone();
        out
    }

    // -------------------------------------------------------------------------
    // 7. Health & Purge Palette
    // -------------------------------------------------------------------------

    pub fn purge_unused(&mut self) -> usize {
        let snap = self.active_doc().studio.current_snapshot();
        let mut used_layers: BTreeSet<String> = BTreeSet::new();
        used_layers.insert("0".to_string());
        for eid in &snap.entity_ids {
            let l = snap.read(eid.clone()).field("Layer").text().to_string();
            if !l.is_empty() {
                used_layers.insert(l);
            }
        }
        let mut removals = Vec::new();
        for obj in snap.objects.values() {
            if obj.short_type() == "Layer" {
                let name = snap.read(obj.id.clone()).field("Name").text().to_string();
                if !name.is_empty() && !used_layers.contains(&name) {
                    removals.push(obj.id.clone());
                }
            }
        }
        let count = removals.len();
        if count > 0 {
            self.active_doc_mut().commit_patch_ops(Vec::new(), removals);
        }
        count
    }

    // -------------------------------------------------------------------------
    // 8. Discipline Modules Palette (P&ID, Electrical, Piping)
    // -------------------------------------------------------------------------

    pub fn module_rows(&self) -> Vec<ModuleRow> {
        [
            (
                "pid",
                "P&ID",
                "Process & instrumentation symbols, equipment schedules, and flow connectivity",
            ),
            (
                "electrical",
                "Electrical",
                "Electrical schematics, circuit schedules, and continuity validation",
            ),
            (
                "piping",
                "Piping",
                "Piping fittings, line lists, valve schedules, and isolation studies",
            ),
        ]
        .iter()
        .map(|(id, name, desc)| ModuleRow {
            id: (*id).to_string(),
            name: (*name).to_string(),
            description: (*desc).to_string(),
            enabled: self.enabled_modules.contains(*id),
        })
        .collect()
    }

    pub fn toggle_module(&mut self, module_id: &str) {
        if self.enabled_modules.contains(module_id) {
            self.enabled_modules.remove(module_id);
        } else {
            self.enabled_modules.insert(module_id.to_string());
        }
    }

    pub fn run_module_analysis(&mut self, module_id: &str) -> Value {
        let snap = self.active_doc().studio.current_snapshot();
        let mut by_class: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_layer: BTreeMap<String, usize> = BTreeMap::new();
        let mut inserts: Vec<String> = Vec::new();
        let mut issues: Vec<String> = Vec::new();
        let mut ref_links = 0usize;

        for eid in &snap.entity_ids {
            let Some(obj) = snap.objects.get(eid) else {
                continue;
            };
            let ty = obj.short_type().to_string();
            *by_class.entry(ty.clone()).or_insert(0) += 1;
            let r = snap.read(eid.clone());
            let layer = r.field("Layer").text().to_string();
            let layer_k = if layer.is_empty() { "0".to_string() } else { layer };
            *by_layer.entry(layer_k.clone()).or_insert(0) += 1;

            if ty == "Insert" {
                let bname = r.field("Block").field("Name").text().to_string();
                inserts.push(format!("{} @ {}", if bname.is_empty() { "Block" } else { &bname }, layer_k));
            }
            if ty == "Line" {
                let a = r.field("StartPoint").vector(Vec3::ZERO);
                let b = r.field("EndPoint").vector(Vec3::ZERO);
                if (b - a).length() < 1e-4 {
                    issues.push(format!("Warning: Zero-length Line {} on layer {}", eid.as_str(), layer_k));
                }
            }
            for v in obj.properties.values() {
                if matches!(v, ShadowValue::Reference(_)) {
                    ref_links += 1;
                }
            }
        }
        let schedule_rows: Vec<Value> = by_class
            .iter()
            .map(|(k, v)| json!({ "class": k, "count": v }))
            .collect();
        let layer_groups: Vec<Value> = by_layer
            .iter()
            .map(|(k, v)| json!({ "layer": k, "count": v }))
            .collect();

        let out = json!({
            "module": module_id,
            "enabled": self.enabled_modules.contains(module_id),
            "totalEntities": snap.entity_ids.len(),
            "blockInserts": inserts.len(),
            "referenceLinks": ref_links,
            "schedule": {
                "rows": schedule_rows,
                "layerGroups": layer_groups,
                "sampleInserts": inserts.into_iter().take(25).collect::<Vec<_>>(),
            },
            "validation": {
                "issueCount": issues.len(),
                "status": if issues.is_empty() { "Clean" } else { "Warnings found" },
                "issues": issues.into_iter().take(25).collect::<Vec<_>>(),
            },
            "connectivity": {
                "module": module_id,
                "entitiesScanned": snap.entity_ids.len(),
                "links": ref_links,
                "layers": by_layer.len(),
            },
        });
        self.last_module_output = out.clone();
        self.log_info(format!(
            "Ran '{module_id}' module analysis ({} entities, {} classes, {} links).",
            snap.entity_ids.len(),
            by_class.len(),
            ref_links
        ));
        out
    }

    // -------------------------------------------------------------------------
    // 9. Immutable Drawing Snapshot Branches & Workspaces Palette
    // -------------------------------------------------------------------------

    pub fn snapshot_branch_names(&self) -> Vec<(String, i64, usize)> {
        self.active_doc()
            .studio
            .branches
            .iter()
            .map(|(name, snap)| (name.clone(), snap.revision, snap.entity_ids.len()))
            .collect()
    }

    pub fn retain_snapshot_branch(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let snap = self.active_doc().studio.current_snapshot();
        self.active_doc_mut()
            .studio
            .branches
            .insert(trimmed.to_string(), snap);
        self.log_info(format!("Retained immutable snapshot '{trimmed}'."));
    }

    pub fn restore_snapshot_branch(&mut self, name: &str) -> bool {
        let Some(snap) = self.active_doc().studio.branches.get(name).cloned() else {
            return false;
        };
        let ok = self.active_doc_mut().studio.apply_merge(&snap);
        if ok {
            self.active_doc_mut().invalidate_scene();
            self.active_doc_mut().dirty = true;
            self.log_info(format!("Merged/restored snapshot '{name}'."));
        }
        ok
    }

    pub fn delete_snapshot_branch(&mut self, name: &str) -> bool {
        self.active_doc_mut().studio.branches.remove(name).is_some()
    }

    // -------------------------------------------------------------------------
    // 10. Shadow AI Agent & MCP Studio Palette
    // -------------------------------------------------------------------------

    pub fn standard_mcp_tools(&self) -> &'static [&'static str] {
        ShadowMcpTools::standard_tool_names()
    }

    pub fn run_mcp_tool(&mut self, tool: &str, args_json: &str) -> Result<Value, String> {
        let args: Value = if args_json.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(args_json)
                .map_err(|e| format!("Invalid tool arguments JSON: {e}"))?
        };
        let ctx = ShadowMcpContext::new(self.active_doc().studio.current_snapshot());
        let res = ShadowMcpTools::invoke(&ctx, tool, &args)?;
        self.last_mcp_result =
            serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string());
        self.log_info(format!("MCP tool '{tool}' succeeded."));
        Ok(res)
    }

    /// Runs a live turn on [`AgentSession::run_with_mcp`], automatically routing user CAD
    /// questions to relevant `ShadowMcpTools` (or executing explicit `/tool <name> <json>` calls).
    pub fn send_agent_prompt(&mut self, prompt: &str) -> String {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        let ctx = ShadowMcpContext::new(self.active_doc().studio.current_snapshot());
        let mut plan: Vec<(String, Value)> = Vec::new();
        if let Some(rest) = trimmed.strip_prefix("/tool ") {
            let mut parts = rest.splitn(2, char::is_whitespace);
            let tool = parts.next().unwrap_or("shadow.document.summary").to_string();
            let args = parts
                .next()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| json!({}));
            plan.push((tool, args));
        } else {
            let low = trimmed.to_ascii_lowercase();
            plan.push(("shadow.document.summary".to_string(), json!({})));
            if low.contains("layer") {
                plan.push(("shadow.drawing.layers".to_string(), json!({})));
            }
            if low.contains("block") {
                plan.push(("shadow.drawing.blocks".to_string(), json!({})));
            }
            if low.contains("layout") {
                plan.push(("shadow.drawing.layouts".to_string(), json!({})));
            }
            if low.contains("orphan") || low.contains("graph") || low.contains("audit") {
                plan.push(("shadow.graph.orphans".to_string(), json!({})));
            }
            if low.contains("stat") || low.contains("count") || low.contains("summary") || plan.len() == 1 {
                plan.push(("shadow.drawing.stats".to_string(), json!({})));
            }
        }
        let borrowed: Vec<(&str, Value)> = plan.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let state = self.agent_session.run_with_mcp(
            AgentPrompt {
                text: trimmed.to_string(),
                ..Default::default()
            },
            &ctx,
            &borrowed,
        );
        let summary = state
            .completion_summary
            .unwrap_or_else(|| "Agent turn completed.".to_string());
        self.log_info(format!("Agent: {summary}"));
        summary
    }

    pub fn approve_agent_request(&mut self, approval_id: &str, allow: bool) -> bool {
        let ok = self.agent_session.approve(approval_id, allow);
        if ok {
            self.log_info(format!(
                "Agent approval '{approval_id}' -> {}.",
                if allow { "APPROVED" } else { "DENIED" }
            ));
        }
        ok
    }

    pub fn connect_external_agent_host(&mut self, executable: &str) -> Result<(), String> {
        let mut proc = ExternalAgentProcess::spawn(executable, &["--sample", "pid"], None)?;
        let init = proc.call_json_rpc("initialize", json!({}))?;
        let proto = init["result"]["protocolVersion"]
            .as_str()
            .unwrap_or("2024-11-05")
            .to_string();
        self.external_agent = Some(proc);
        self.external_agent_status = format!("Connected to '{executable}' (MCP {proto})");
        self.log_info(self.external_agent_status.clone());
        Ok(())
    }

    pub fn reset_agent_conversation(&mut self) {
        let opts = self.agent_session.options.clone();
        self.agent_session = AgentSession::new(opts);
        self.attached_agent_references.clear();
        self.log_info("Started new Shadow Agent conversation thread.");
    }

    pub fn list_agent_files(&self) -> Vec<(String, usize)> {
        self.agent_virtual_files
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect()
    }

    pub fn write_agent_file(&mut self, path: &str, content: String) {
        let clean = path.trim();
        if !clean.is_empty() {
            self.agent_virtual_files.insert(clean.to_string(), content);
            self.log_info(format!("Saved Agent workspace file '{clean}'."));
        }
    }

    pub fn agent_efficiency_rows(&self) -> Vec<(String, String, String)> {
        let turns = self.agent_session.transcript().len();
        let tools_called = self
            .agent_session
            .transcript()
            .iter()
            .filter(|t| t.role.eq_ignore_ascii_case("tool"))
            .count();
        let snap = self.active_doc().studio.current_snapshot();
        vec![
            ("Session".into(), "Transcript Events".into(), turns.to_string()),
            ("Session".into(), "MCP Tool Calls".into(), tools_called.to_string()),
            ("Session".into(), "Attached @Refs".into(), self.attached_agent_references.len().to_string()),
            ("Session".into(), "Workspace Files".into(), self.agent_virtual_files.len().to_string()),
            ("Drawing".into(), "Entities Indexed".into(), snap.entity_ids.len().to_string()),
            ("Drawing".into(), "Shadow Objects".into(), snap.objects.len().to_string()),
            ("Host".into(), "Execution Mode".into(), self.external_agent_status.clone()),
        ]
    }

    pub fn disconnect_external_agent_host(&mut self) {
        if let Some(mut proc) = self.external_agent.take() {
            let _ = proc.shutdown();
        }
        self.external_agent_status = "Disconnected (local in-process MCP active)".to_string();
    }
}

fn extract_shadow_xy(val: &ShadowValue) -> Option<(f64, f64)> {
    let ShadowValue::Structure(st) = val else {
        return None;
    };
    if let Some(pos) = st.fields.get("Position") {
        return extract_shadow_xy(pos);
    }
    let (Some(ShadowValue::Atom(x)), Some(ShadowValue::Atom(y))) =
        (st.fields.get("X"), st.fields.get("Y"))
    else {
        return None;
    };
    Some((x.text.parse::<f64>().ok()?, y.text.parse::<f64>().ok()?))
}

fn format_shadow_value(val: &ShadowValue) -> String {
    match val {
        ShadowValue::Atom(a) => a.text.clone(),
        ShadowValue::Reference(r) => format!("-> {}", r.id.as_str()),
        ShadowValue::Sequence(s) => format!("[{} items]", s.items.len()),
        ShadowValue::Structure(st) => {
            if let (Some(ShadowValue::Atom(x)), Some(ShadowValue::Atom(y))) =
                (st.fields.get("X"), st.fields.get("Y"))
            {
                if let Some(ShadowValue::Atom(z)) = st.fields.get("Z") {
                    return format!("({}, {}, {})", x.text, y.text, z.text);
                }
                return format!("({}, {})", x.text, y.text);
            }
            format!("{} ({} fields)", st.type_name, st.fields.len())
        }
        ShadowValue::Null(_) => "null".to_string(),
        ShadowValue::Fault(f) => format!("fault: {}", f.message),
    }
}
