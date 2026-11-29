use crate::ShadowMcpContext;
use netdxf_shadow::ShadowObjectKind;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Drawing-level MCP inspection tools (`ShadowMcpTools.Drawing.cs`).
pub struct ShadowMcpToolsDrawing;

impl ShadowMcpToolsDrawing {
    pub fn list_layers(ctx: &ShadowMcpContext) -> Value {
        let mut layers = Vec::new();
        for obj in ctx.snapshot.objects.values() {
            if obj.type_name.eq_ignore_ascii_case("Layer") {
                let r = ctx.snapshot.read(obj.id.clone());
                layers.push(json!({
                    "id": obj.id.as_str(),
                    "name": r.field("Name").text(),
                    "isVisible": r.field("IsVisible").boolean(true),
                    "isFrozen": r.field("IsFrozen").boolean(false),
                    "isLocked": r.field("IsLocked").boolean(false),
                }));
            }
        }
        json!({ "count": layers.len(), "layers": layers })
    }

    pub fn list_blocks(ctx: &ShadowMcpContext) -> Value {
        let mut blocks = Vec::new();
        for obj in ctx.snapshot.objects.values() {
            if obj.kind == ShadowObjectKind::BLOCK || obj.type_name.eq_ignore_ascii_case("Block") {
                let r = ctx.snapshot.read(obj.id.clone());
                blocks.push(json!({
                    "id": obj.id.as_str(),
                    "name": r.field("Name").text(),
                }));
            }
        }
        json!({ "count": blocks.len(), "blocks": blocks })
    }

    pub fn list_layouts(ctx: &ShadowMcpContext) -> Value {
        let mut layouts = Vec::new();
        for obj in ctx.snapshot.objects.values() {
            if obj.kind == ShadowObjectKind::LAYOUT || obj.type_name.eq_ignore_ascii_case("Layout")
            {
                let r = ctx.snapshot.read(obj.id.clone());
                layouts.push(json!({
                    "id": obj.id.as_str(),
                    "name": r.field("Name").text(),
                }));
            }
        }
        json!({ "count": layouts.len(), "layouts": layouts })
    }

    pub fn entity_stats(ctx: &ShadowMcpContext) -> Value {
        let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_layer: BTreeMap<String, usize> = BTreeMap::new();
        for obj in ctx.snapshot.objects.values() {
            if obj.kind == ShadowObjectKind::ENTITY {
                *by_type.entry(obj.type_name.clone()).or_insert(0) += 1;
                let layer = ctx.snapshot.read(obj.id.clone()).field("Layer").text().to_string();
                let key = if layer.is_empty() { "0".to_string() } else { layer };
                *by_layer.entry(key).or_insert(0) += 1;
            }
        }
        json!({
            "documentId": ctx.snapshot.document_id,
            "revision": ctx.snapshot.revision,
            "totalEntities": ctx.snapshot.entity_ids.len(),
            "byType": by_type,
            "byLayer": by_layer,
        })
    }
}
