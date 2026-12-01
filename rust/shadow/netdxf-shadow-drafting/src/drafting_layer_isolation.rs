use crate::{DraftingCommand, DraftingPlan};
use netdxf_shadow::{
    ShadowGraphPatch, ShadowObjectChange, ShadowSnapshot, ShadowValue,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LayerIsolationEdit {
    pub action: String,
    pub mode: String,
    pub layers: Vec<String>,
    pub keep_layers: Vec<String>,
    pub lock_others: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LayerIsolationStatus {
    pub isolated: bool,
    pub active: bool,
    pub valid: bool,
    pub layer_count: usize,
    pub mode: String,
    pub notice: Option<String>,
    pub active_layers: Vec<String>,
}

pub struct DraftingLayerIsolation;

impl DraftingLayerIsolation {
    pub const APPLICATION_NAME: &'static str = "NETDXF_SHADOW_LAYER_ISOLATION";

    pub fn isolate(edit: &LayerIsolationEdit) -> LayerIsolationStatus {
        let active = !edit.keep_layers.is_empty() || !edit.layers.is_empty();
        LayerIsolationStatus {
            isolated: active,
            active,
            valid: true,
            layer_count: edit.keep_layers.len().max(edit.layers.len()),
            mode: if edit.lock_others || edit.mode.eq_ignore_ascii_case("lock") {
                "lock"
            } else {
                "hide"
            }
            .into(),
            notice: None,
            active_layers: if edit.keep_layers.is_empty() {
                edit.layers.clone()
            } else {
                edit.keep_layers.clone()
            },
        }
    }

    /// Reads the current layer isolation state from `snapshot` by inspecting hidden/locked layers.
    pub fn read(snapshot: &ShadowSnapshot) -> LayerIsolationStatus {
        let mut active_layers = Vec::new();
        let mut hidden_count = 0usize;
        let mut locked_count = 0usize;
        let mut total_layers = 0usize;

        for obj in snapshot.objects.values() {
            if obj.short_type() != "Layer" {
                continue;
            }
            total_layers += 1;
            let r = snapshot.read(obj.id.clone());
            let name = r.field("Name").text().to_string();
            let visible = r.field("IsVisible").boolean(true);
            let locked = r.field("IsLocked").boolean(false);
            if !visible {
                hidden_count += 1;
            } else if locked {
                locked_count += 1;
            } else {
                active_layers.push(name);
            }
        }
        active_layers.sort();
        let isolated = total_layers > 1 && (hidden_count > 0 || locked_count > 0);
        let mode = if locked_count > 0 && hidden_count == 0 {
            "lock"
        } else {
            "hide"
        };
        LayerIsolationStatus {
            isolated,
            active: isolated,
            valid: true,
            layer_count: active_layers.len(),
            mode: mode.into(),
            notice: None,
            active_layers,
        }
    }

    /// Plans a [`ShadowGraphPatch`] isolating the requested layers (hiding or locking all other
    /// layers) or restoring all layers when `edit.action` is `"unisolate"` / `"restore"`.
    pub fn plan(snapshot: &ShadowSnapshot, edit: &LayerIsolationEdit) -> DraftingPlan {
        let unisolate = edit.action.eq_ignore_ascii_case("unisolate")
            || edit.action.eq_ignore_ascii_case("restore");
        let lock_mode = edit.lock_others || edit.mode.eq_ignore_ascii_case("lock");
        let keep_src = if edit.keep_layers.is_empty() {
            &edit.layers
        } else {
            &edit.keep_layers
        };
        let keep: BTreeSet<String> = keep_src.iter().map(|s| s.to_ascii_lowercase()).collect();

        let mut changes = Vec::new();
        for obj in snapshot.objects.values() {
            if obj.short_type() != "Layer" {
                continue;
            }
            let r = snapshot.read(obj.id.clone());
            let name = r.field("Name").text().to_ascii_lowercase();
            let mut updated = (**obj).clone();

            if unisolate {
                updated
                    .properties
                    .insert("IsVisible".into(), ShadowValue::from_bool(true));
                updated
                    .properties
                    .insert("IsLocked".into(), ShadowValue::from_bool(false));
            } else {
                let kept = keep.contains(&name);
                if lock_mode {
                    updated
                        .properties
                        .insert("IsLocked".into(), ShadowValue::from_bool(!kept));
                    if kept {
                        updated
                            .properties
                            .insert("IsVisible".into(), ShadowValue::from_bool(true));
                    }
                } else {
                    updated
                        .properties
                        .insert("IsVisible".into(), ShadowValue::from_bool(kept));
                }
            }

            if updated.properties != obj.properties {
                changes.push(ShadowObjectChange {
                    id: obj.id.clone(),
                    before: Some((**obj).clone()),
                    after: Some(updated),
                });
            }
        }

        DraftingPlan {
            command: DraftingCommand {
                name: if unisolate {
                    "UNISOLATE LAYERS".into()
                } else {
                    "ISOLATE LAYERS".into()
                },
                ..Default::default()
            },
            patch: ShadowGraphPatch::new(snapshot.document_id.clone(), snapshot.revision, changes),
        }
    }
}
