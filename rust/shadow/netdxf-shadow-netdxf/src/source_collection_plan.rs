use netdxf_shadow::ObjectId;

/// Planned collection diff operation for write-back synchronization (`SourceCollectionPlan.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceCollectionAction {
    Add(ObjectId),
    Remove(ObjectId),
    Reorder(Vec<ObjectId>),
}

/// Plans ordered collection add/remove/reorder mutations between two [`ShadowSnapshot`] states.
pub struct SourceCollectionPlan;

impl SourceCollectionPlan {
    pub fn diff(before: &[ObjectId], after: &[ObjectId]) -> Vec<SourceCollectionAction> {
        let mut actions = Vec::new();
        for id in before {
            if !after.contains(id) {
                actions.push(SourceCollectionAction::Remove(id.clone()));
            }
        }
        for id in after {
            if !before.contains(id) {
                actions.push(SourceCollectionAction::Add(id.clone()));
            }
        }
        if before != after {
            actions.push(SourceCollectionAction::Reorder(after.to_vec()));
        }
        actions
    }
}
