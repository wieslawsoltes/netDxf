use crate::{DraftingBlocks, DraftingCommand, DraftingPlan};
use netdxf_shadow::{
    ObjectId, ShadowGraphPatch, ShadowObject, ShadowObjectChange, ShadowObjectKind, ShadowSnapshot,
    ShadowValue, Vec3,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DraftingAttributeDefinition {
    pub id: ObjectId,
    pub tag: String,
    pub prompt: String,
    pub default_value: String,
    pub position: Vec3,
    pub appearance: Option<String>,
    pub preset: bool,
    pub verify: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AttributeDefinitionEdit {
    pub id: ObjectId,
    pub definition: Option<ObjectId>,
    pub tag: Option<String>,
    pub prompt: Option<String>,
    pub default_value: Option<String>,
    pub appearance: Option<String>,
    pub preset: Option<bool>,
    pub verify: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AttributeDefinitionCreation {
    pub tag: String,
    pub prompt: String,
    pub value: String,
    pub default_value: String,
    pub position: Vec3,
    pub layer: String,
    pub text_style: String,
    pub height: f64,
    pub invisible: bool,
    pub constant: bool,
    pub verify: bool,
    pub preset: bool,
    pub multiline: bool,
    pub position_locked: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AttributeDefinitionChanges {
    pub additions: Vec<AttributeDefinitionCreation>,
    pub add: Vec<AttributeDefinitionCreation>,
    pub edits: Vec<AttributeDefinitionEdit>,
    pub removals: Vec<ObjectId>,
    pub remove: Vec<ObjectId>,
    pub order: Vec<ObjectId>,
}

pub struct DraftingAttributeDefinitions;

impl DraftingAttributeDefinitions {
    pub fn list(snapshot: &ShadowSnapshot) -> Vec<DraftingAttributeDefinition> {
        snapshot
            .objects
            .values()
            .filter(|o| o.short_type() == "AttributeDefinition")
            .map(|o| {
                let r = snapshot.read(o.id.clone());
                DraftingAttributeDefinition {
                    id: o.id.clone(),
                    tag: r.field("Tag").text().to_string(),
                    prompt: r.field("Prompt").text().to_string(),
                    default_value: r.field("Value").text().to_string(),
                    position: r.field("Position").vector(Vec3::ZERO),
                    appearance: None,
                    preset: r.field("Preset").boolean(false),
                    verify: r.field("Verify").boolean(false),
                }
            })
            .collect()
    }

    pub fn read(snapshot: &ShadowSnapshot) -> Vec<DraftingAttributeDefinition> {
        Self::list(snapshot)
    }

    pub fn owner(snapshot: &ShadowSnapshot, block_name: &str) -> ObjectId {
        DraftingBlocks::definition(snapshot, block_name)
            .unwrap_or_else(|| ObjectId::new(format!("O:Block:{block_name}")))
    }

    /// Plans additions, edits, and removals of `AttributeDefinition` objects in `snapshot`.
    pub fn plan(snapshot: &ShadowSnapshot, changes: &AttributeDefinitionChanges) -> DraftingPlan {
        let mut obj_changes = Vec::new();
        let base_seq = snapshot.objects.len() + 1;

        for (idx, creation) in changes
            .additions
            .iter()
            .chain(changes.add.iter())
            .enumerate()
        {
            let id = ObjectId::new(format!("O:AttDef:{}:{idx}", base_seq + idx));
            let mut obj = ShadowObject::new(id.clone(), "netDxf.Entities.AttributeDefinition");
            obj.kind = ShadowObjectKind::ENTITY;
            obj.properties
                .insert("Tag".into(), ShadowValue::from_string(creation.tag.clone()));
            obj.properties.insert(
                "Prompt".into(),
                ShadowValue::from_string(creation.prompt.clone()),
            );
            let val = if !creation.default_value.is_empty() {
                creation.default_value.clone()
            } else {
                creation.value.clone()
            };
            obj.properties
                .insert("Value".into(), ShadowValue::from_string(val));
            obj.properties.insert(
                "Position".into(),
                ShadowValue::from_vec3(creation.position, true),
            );
            obj.properties.insert(
                "Height".into(),
                ShadowValue::from_f64(if creation.height > 0.0 {
                    creation.height
                } else {
                    1.0
                }),
            );
            if !creation.layer.is_empty() {
                obj.properties.insert(
                    "Layer".into(),
                    ShadowValue::from_string(creation.layer.clone()),
                );
            }
            obj.properties
                .insert("Preset".into(), ShadowValue::from_bool(creation.preset));
            obj.properties
                .insert("Verify".into(), ShadowValue::from_bool(creation.verify));
            obj_changes.push(ShadowObjectChange {
                id,
                before: None,
                after: Some(obj),
            });
        }

        for edit in &changes.edits {
            let target_id = edit.definition.as_ref().unwrap_or(&edit.id);
            if let Some(existing) = snapshot.objects.get(target_id) {
                let mut updated = (**existing).clone();
                if let Some(ref tag) = edit.tag {
                    updated
                        .properties
                        .insert("Tag".into(), ShadowValue::from_string(tag.clone()));
                }
                if let Some(ref prompt) = edit.prompt {
                    updated
                        .properties
                        .insert("Prompt".into(), ShadowValue::from_string(prompt.clone()));
                }
                if let Some(ref val) = edit.default_value {
                    updated
                        .properties
                        .insert("Value".into(), ShadowValue::from_string(val.clone()));
                }
                if let Some(preset) = edit.preset {
                    updated
                        .properties
                        .insert("Preset".into(), ShadowValue::from_bool(preset));
                }
                if let Some(verify) = edit.verify {
                    updated
                        .properties
                        .insert("Verify".into(), ShadowValue::from_bool(verify));
                }
                obj_changes.push(ShadowObjectChange {
                    id: target_id.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }

        for rem_id in changes.removals.iter().chain(changes.remove.iter()) {
            if let Some(existing) = snapshot.objects.get(rem_id) {
                obj_changes.push(ShadowObjectChange {
                    id: rem_id.clone(),
                    before: Some((**existing).clone()),
                    after: None,
                });
            }
        }

        DraftingPlan {
            command: DraftingCommand {
                name: "EDIT ATTRIBUTE DEFINITIONS".into(),
                ..Default::default()
            },
            patch: ShadowGraphPatch::new(
                snapshot.document_id.clone(),
                snapshot.revision,
                obj_changes,
            ),
        }
    }
}
