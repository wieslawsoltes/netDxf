use crate::studio_controller::{aci_to_argb, fit_viewport_to_bounds, StudioController};
use netdxf_shadow::{ObjectId, ShadowObject, ShadowObjectKind, ShadowValue, Vec3};
use netdxf_shadow_agents::AgentPrompt;
use netdxf_shadow_agents_hosting::ExternalAgentProcess;
use netdxf_shadow_electrical::ElectricalSymbols;
use netdxf_shadow_mcp::{ShadowMcpContext, ShadowMcpTools};
use netdxf_shadow_pid::PidSymbols;
use netdxf_shadow_piping::PipingSymbols;
use netdxf_shadow_studio_core::{
    CadModuleAnalysisRequest, CadModuleConnectivityRequest, CadModuleScheduleRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyRow {
    pub object_id: String,
    pub object_type: String,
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
    pub color_index: i16,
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
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

impl StudioController {
    // -------------------------------------------------------------------------
    // 1. Properties Palette
    // -------------------------------------------------------------------------

    pub fn selected_property_rows(&self) -> Vec<PropertyRow> {
        let tab = self.active_doc();
        let snap = tab.studio.current_snapshot();
        let Some(id) = tab.studio.selection.first() else {
            return Vec::new();
        };
        let Some(obj) = snap.objects.get(id) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (prop, val) in &obj.properties {
            let text = format_shadow_value(val);
            let writable = matches!(
                prop.as_str(),
                "Layer" | "Value" | "Radius" | "Height" | "Rotation" | "IsVisible" | "ColorArgb"
            ) || obj.writable_properties.contains(prop);
            rows.push(PropertyRow {
                object_id: id.as_str().to_string(),
                object_type: obj.short_type().to_string(),
                property: prop.clone(),
                value: text,
                writable,
            });
        }
        rows
    }

    pub fn apply_selected_property(&mut self, property: &str, raw_value: &str) -> bool {
        let Some(id) = self.active_doc().studio.selection.first().cloned() else {
            self.log_error("No entity selected.");
            return false;
        };
        let parsed: Value = if let Ok(n) = raw_value.trim().parse::<f64>() {
            json!(n)
        } else if raw_value.eq_ignore_ascii_case("true") {
            json!(true)
        } else if raw_value.eq_ignore_ascii_case("false") {
            json!(false)
        } else {
            json!(raw_value)
        };
        self.set_entity_property_value(&id, property, parsed)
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
                rows.push(LayerRow {
                    object_id: obj.id.as_str().to_string(),
                    visible: r.field("IsVisible").boolean(true),
                    frozen: r.field("IsFrozen").boolean(false),
                    locked: r.field("IsLocked").boolean(false),
                    color_index: r.field("ColorIndex").number(7.0) as i16,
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
                    color_index: 7,
                    is_current: tab.current_layer.eq_ignore_ascii_case(&layer_name),
                    entity_count: cnt,
                    name: layer_name,
                });
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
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
        let needle = discipline_filter.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        let sources: [(&str, Vec<netdxf_shadow_symbols::SymbolDefinition>); 3] = [
            ("P&ID", PidSymbols::catalog()),
            ("Electrical", ElectricalSymbols::catalog()),
            ("Piping", PipingSymbols::catalog()),
        ];
        for (disc, syms) in sources {
            for s in syms {
                if !needle.is_empty()
                    && !disc.to_ascii_lowercase().contains(&needle)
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

    /// Inserts a discipline symbol's real vector strokes & label into the active drawing at `pos`.
    pub fn insert_symbol_at(&mut self, symbol_id: &str, pos: Vec3) -> usize {
        let all = PidSymbols::catalog()
            .into_iter()
            .chain(ElectricalSymbols::catalog())
            .chain(PipingSymbols::catalog());
        let Some(sym) = all.into_iter().find(|s| s.id.eq_ignore_ascii_case(symbol_id)) else {
            self.log_error(format!("Unknown symbol '{symbol_id}'."));
            return 0;
        };

        let mut created = 0usize;
        for stroke in &sym.strokes {
            match stroke.kind {
                netdxf_shadow_symbols::SymbolStrokeKind::Line => {
                    if stroke.points.len() >= 2 {
                        for win in stroke.points.windows(2) {
                            self.commit_line(pos + win[0], pos + win[1]);
                            created += 1;
                        }
                    } else if (stroke.end - stroke.start).length() > 1e-6 {
                        self.commit_line(pos + stroke.start, pos + stroke.end);
                        created += 1;
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Polyline => {
                    if stroke.points.len() >= 2 {
                        let pts: Vec<Vec3> = stroke.points.iter().map(|&p| pos + p).collect();
                        self.commit_polyline(&pts, false);
                        created += 1;
                    }
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Circle
                | netdxf_shadow_symbols::SymbolStrokeKind::Arc => {
                    let ctr = stroke.points.first().copied().unwrap_or(stroke.start);
                    self.commit_circle(pos + ctr, stroke.radius.max(1.0));
                    created += 1;
                }
                netdxf_shadow_symbols::SymbolStrokeKind::Text => {
                    if let Some(ref txt) = stroke.text {
                        self.commit_text(pos + stroke.start, txt, 2.5, false);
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
            let layer = snap.read(eid.clone()).field("Layer").text().to_string();
            let summary = match ty.as_str() {
                "Text" | "MText" => snap.read(eid.clone()).field("Value").text().to_string(),
                "Circle" => format!("r={:.2}", snap.read(eid.clone()).field("Radius").number(0.0)),
                "Insert" => snap.read(eid.clone()).field("Block").text().to_string(),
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
            rows.push(ExplorerRow {
                id: eid.as_str().to_string(),
                type_name: ty,
                layer,
                summary,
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
        let studio = &self.active_doc().studio;
        let analysis = studio.cad_analyze_module(&CadModuleAnalysisRequest {
            module_id: module_id.to_string(),
            module: module_id.to_string(),
            ..Default::default()
        });
        let schedule = studio.cad_schedule_module(&CadModuleScheduleRequest {
            module_id: module_id.to_string(),
            module: module_id.to_string(),
            ..Default::default()
        });
        let connectivity = studio.cad_connectivity_module(&CadModuleConnectivityRequest {
            module_id: module_id.to_string(),
            module: module_id.to_string(),
            ..Default::default()
        });
        let out = json!({
            "module": module_id,
            "analysis": analysis,
            "schedule": schedule,
            "connectivity": connectivity,
        });
        self.last_module_output = out.clone();
        self.log_info(format!("Ran '{module_id}' module analysis & schedule."));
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

    pub fn disconnect_external_agent_host(&mut self) {
        if let Some(mut proc) = self.external_agent.take() {
            let _ = proc.shutdown();
        }
        self.external_agent_status = "Disconnected (local in-process MCP active)".to_string();
    }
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
