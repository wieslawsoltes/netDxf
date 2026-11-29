use crate::ShadowMcpContext;
use netdxf_shadow::ObjectId;
use serde_json::{json, Value};

/// Editing preview and patch-validation MCP tools (`ShadowMcpTools.Editing.cs`).
pub struct ShadowMcpToolsEditing;

impl ShadowMcpToolsEditing {
    /// Previews a single property edit against the current snapshot without mutating it.
    pub fn preview_property_edit(
        ctx: &ShadowMcpContext,
        object_id: &ObjectId,
        property: &str,
        new_value: &Value,
    ) -> Result<Value, String> {
        let obj = ctx
            .snapshot
            .objects
            .get(object_id)
            .ok_or_else(|| format!("Unknown object '{}'.", object_id.as_str()))?;
        let writable = obj.writable_properties.is_empty()
            || obj.writable_properties.contains(property);
        let before = ctx
            .snapshot
            .read(object_id.clone())
            .field(property)
            .text()
            .to_string();
        Ok(json!({
            "objectId": object_id.as_str(),
            "type": obj.type_name,
            "property": property,
            "writable": writable,
            "before": before,
            "after": new_value,
            "revision": ctx.snapshot.revision,
        }))
    }

    /// Validates an optimistic edit list against `expectedRevision` and live object existence.
    pub fn validate_patch(ctx: &ShadowMcpContext, args: &Value) -> Value {
        let expected_rev = args.get("expectedRevision").and_then(Value::as_i64);
        let mut errors: Vec<String> = Vec::new();
        if let Some(exp) = expected_rev {
            if exp != ctx.snapshot.revision {
                errors.push(format!(
                    "Revision mismatch: expected {exp}, actual {}.",
                    ctx.snapshot.revision
                ));
            }
        }
        if let Some(edits) = args.get("edits").and_then(Value::as_array) {
            for (idx, edit) in edits.iter().enumerate() {
                let Some(oid) = edit.get("objectId").and_then(Value::as_str) else {
                    errors.push(format!("Edit[{idx}] missing 'objectId'."));
                    continue;
                };
                if !ctx.snapshot.objects.contains_key(&ObjectId::new(oid)) {
                    errors.push(format!("Edit[{idx}] targets missing object '{oid}'."));
                }
            }
        }
        json!({
            "valid": errors.is_empty(),
            "currentRevision": ctx.snapshot.revision,
            "errors": errors,
        })
    }

    /// Compares all properties between two objects in the snapshot.
    pub fn diff_objects(
        ctx: &ShadowMcpContext,
        left_id: &ObjectId,
        right_id: &ObjectId,
    ) -> Result<Value, String> {
        let left = ctx
            .snapshot
            .objects
            .get(left_id)
            .ok_or_else(|| format!("Unknown object '{}'.", left_id.as_str()))?;
        let right = ctx
            .snapshot
            .objects
            .get(right_id)
            .ok_or_else(|| format!("Unknown object '{}'.", right_id.as_str()))?;
        let mut keys: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        keys.extend(left.properties.keys().map(String::as_str));
        keys.extend(right.properties.keys().map(String::as_str));
        let mut diffs = Vec::new();
        for k in keys {
            let lv = ctx.snapshot.read(left_id.clone()).field(k).text().to_string();
            let rv = ctx.snapshot.read(right_id.clone()).field(k).text().to_string();
            if lv != rv {
                diffs.push(json!({ "property": k, "left": lv, "right": rv }));
            }
        }
        Ok(json!({
            "left": left_id.as_str(),
            "right": right_id.as_str(),
            "differenceCount": diffs.len(),
            "differences": diffs,
        }))
    }
}
