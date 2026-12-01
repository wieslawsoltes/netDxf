use netdxf::entities::{Attribute, Insert};
use std::collections::BTreeMap;

/// Planned binding between an `Insert`'s attributes and its block's attribute definitions
/// (`SourceAttributeIdentityPlan.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAttributeIdentityBinding {
    pub tag: String,
    pub existing_index: Option<usize>,
    pub value: String,
}

/// Computes deterministic tag-identity bindings for `Insert.attributes` updates without losing handles.
pub struct SourceAttributeIdentityPlan;

impl SourceAttributeIdentityPlan {
    pub fn plan(
        insert: &Insert,
        desired_values: &BTreeMap<String, String>,
    ) -> Vec<SourceAttributeIdentityBinding> {
        let mut bindings = Vec::new();
        for (tag, val) in desired_values {
            let existing_index = insert
                .attributes
                .iter()
                .position(|a| a.tag.eq_ignore_ascii_case(tag));
            bindings.push(SourceAttributeIdentityBinding {
                tag: tag.clone(),
                existing_index,
                value: val.clone(),
            });
        }
        bindings
    }

    pub fn apply(insert: &mut Insert, bindings: &[SourceAttributeIdentityBinding]) -> usize {
        let mut updated = 0usize;
        for b in bindings {
            if let Some(idx) = b.existing_index {
                if let Some(attr) = insert.attributes.get_mut(idx) {
                    if attr.value != b.value {
                        attr.value = b.value.clone();
                        updated += 1;
                    }
                }
            } else {
                let mut attr = Attribute::new(b.tag.clone(), b.value.clone());
                attr.position = insert.position;
                attr.layer = insert.common.layer.clone();
                insert.attributes.push(attr);
                updated += 1;
            }
        }
        updated
    }
}
