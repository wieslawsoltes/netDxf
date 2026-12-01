use crate::{DraftingCommand, DraftingPlan};
use netdxf_shadow::{
    ObjectId, ShadowGraphPatch, ShadowObject, ShadowObjectChange, ShadowObjectKind, ShadowSnapshot,
    ShadowValue,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftingLayer {
    pub id: ObjectId,
    pub name: String,
    pub description: String,
    pub is_visible: bool,
    pub is_frozen: bool,
    pub is_locked: bool,
    pub frozen_in_new_viewports: bool,
    pub plot: bool,
    pub color: Option<String>,
    pub color_index: i16,
    pub true_color: Option<u32>,
    pub linetype: String,
    pub lineweight: i16,
    pub transparency: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LayerEdit {
    pub id: Option<ObjectId>,
    pub name: String,
    pub description: Option<String>,
    pub is_visible: Option<bool>,
    pub is_frozen: Option<bool>,
    pub is_locked: Option<bool>,
    pub frozen_in_new_viewports: Option<bool>,
    pub plot: Option<bool>,
    pub color: Option<String>,
    pub color_index: Option<i16>,
    pub linetype: Option<String>,
    pub lineweight: Option<i16>,
    pub transparency: Option<u8>,
}

pub struct DraftingLayers;

impl DraftingLayers {
    pub fn list(snapshot: &ShadowSnapshot) -> Vec<DraftingLayer> {
        snapshot
            .objects
            .values()
            .filter(|o| o.short_type() == "Layer")
            .map(|o| {
                let r = snapshot.read(o.id.clone());
                DraftingLayer {
                    id: o.id.clone(),
                    name: r.field("Name").text().to_string(),
                    description: r.field("Description").text().to_string(),
                    is_visible: r.field("IsVisible").boolean(true),
                    is_frozen: r.field("IsFrozen").boolean(false),
                    is_locked: r.field("IsLocked").boolean(false),
                    frozen_in_new_viewports: r.field("FrozenInNewViewports").boolean(false),
                    plot: r.field("Plot").boolean(true),
                    color: None,
                    color_index: r.field("ColorIndex").number(7.0) as i16,
                    true_color: None,
                    linetype: r.field("Linetype").text().to_string(),
                    lineweight: r.field("Lineweight").number(-3.0) as i16,
                    transparency: r.field("Transparency").number(0.0) as u8,
                }
            })
            .collect()
    }

    pub fn read(snapshot: &ShadowSnapshot) -> Vec<DraftingLayer> {
        Self::list(snapshot)
    }

    /// Plans a layer creation or property update patch from `edit`.
    pub fn plan(snapshot: &ShadowSnapshot, edit: &LayerEdit) -> DraftingPlan {
        let existing_id = edit.id.clone().or_else(|| {
            snapshot
                .objects
                .values()
                .find(|o| {
                    o.short_type() == "Layer"
                        && snapshot
                            .read(o.id.clone())
                            .field("Name")
                            .text()
                            .eq_ignore_ascii_case(&edit.name)
                })
                .map(|o| o.id.clone())
        });

        let (id, before, mut obj) = if let Some(ref eid) = existing_id {
            if let Some(existing) = snapshot.objects.get(eid) {
                (eid.clone(), Some((**existing).clone()), (**existing).clone())
            } else {
                let mut o = ShadowObject::new(eid.clone(), "netDxf.Tables.Layer");
                o.kind = ShadowObjectKind::OBJECT;
                (eid.clone(), None, o)
            }
        } else {
            let new_id = ObjectId::new(format!("O:Layer:{}", edit.name));
            let mut o = ShadowObject::new(new_id.clone(), "netDxf.Tables.Layer");
            o.kind = ShadowObjectKind::OBJECT;
            (new_id, None, o)
        };

        if !edit.name.trim().is_empty() {
            obj.properties
                .insert("Name".into(), ShadowValue::from_string(edit.name.clone()));
        }
        if let Some(ref desc) = edit.description {
            obj.properties
                .insert("Description".into(), ShadowValue::from_string(desc.clone()));
        }
        if let Some(v) = edit.is_visible {
            obj.properties
                .insert("IsVisible".into(), ShadowValue::from_bool(v));
        }
        if let Some(v) = edit.is_frozen {
            obj.properties
                .insert("IsFrozen".into(), ShadowValue::from_bool(v));
        }
        if let Some(v) = edit.is_locked {
            obj.properties
                .insert("IsLocked".into(), ShadowValue::from_bool(v));
        }
        if let Some(v) = edit.frozen_in_new_viewports {
            obj.properties
                .insert("FrozenInNewViewports".into(), ShadowValue::from_bool(v));
        }
        if let Some(v) = edit.plot {
            obj.properties
                .insert("Plot".into(), ShadowValue::from_bool(v));
        }
        if let Some(idx) = edit.color_index {
            obj.properties
                .insert("ColorIndex".into(), ShadowValue::from_f64(idx as f64));
        }
        if let Some(ref lt) = edit.linetype {
            obj.properties
                .insert("Linetype".into(), ShadowValue::from_string(lt.clone()));
        }
        if let Some(lw) = edit.lineweight {
            obj.properties
                .insert("Lineweight".into(), ShadowValue::from_f64(lw as f64));
        }
        if let Some(tr) = edit.transparency {
            obj.properties
                .insert("Transparency".into(), ShadowValue::from_f64(tr as f64));
        }

        DraftingPlan {
            command: DraftingCommand {
                name: "EDIT LAYER".into(),
                layer: Some(edit.name.clone()),
                ..Default::default()
            },
            patch: ShadowGraphPatch::new(
                snapshot.document_id.clone(),
                snapshot.revision,
                vec![ShadowObjectChange {
                    id,
                    before,
                    after: Some(obj),
                }],
            ),
        }
    }

    /// Assigns `entities` to the target `layer` (resolving to its `ObjectId` reference when present).
    pub fn assign(snapshot: &ShadowSnapshot, entities: &[ObjectId], layer: &str) -> DraftingPlan {
        let layer_value = snapshot
            .objects
            .values()
            .find(|o| {
                o.short_type() == "Layer"
                    && snapshot
                        .read(o.id.clone())
                        .field("Name")
                        .text()
                        .eq_ignore_ascii_case(layer)
            })
            .map(|o| ShadowValue::reference(o.id.clone()))
            .unwrap_or_else(|| ShadowValue::from_string(layer.to_string()));

        let mut changes = Vec::new();
        for eid in entities {
            if let Some(existing) = snapshot.objects.get(eid) {
                let mut updated = (**existing).clone();
                updated.properties.insert("Layer".into(), layer_value.clone());
                changes.push(ShadowObjectChange {
                    id: eid.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }

        DraftingPlan {
            command: DraftingCommand {
                name: "ASSIGN LAYER".into(),
                entities: entities.to_vec(),
                layer: Some(layer.to_string()),
                ..Default::default()
            },
            patch: ShadowGraphPatch::new(snapshot.document_id.clone(), snapshot.revision, changes),
        }
    }
}
