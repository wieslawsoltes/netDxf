use crate::{ObjectId, ShadowDelta, ShadowSnapshot};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

/// Acceleration journal mapping `(document_id, before_revision, after_revision)` to a precomputed
/// [`ShadowDelta`] without retaining strong references to parent snapshots (`ShadowChangeJournal.cs`).
pub struct ShadowChangeJournal;

type JournalKey = (String, i64, i64);

fn store() -> &'static Mutex<HashMap<JournalKey, ShadowDelta>> {
    static JOURNAL: OnceLock<Mutex<HashMap<JournalKey, ShadowDelta>>> = OnceLock::new();
    JOURNAL.get_or_init(|| Mutex::new(HashMap::new()))
}

impl ShadowChangeJournal {
    pub fn record(
        before: &ShadowSnapshot,
        after: &ShadowSnapshot,
        added: impl IntoIterator<Item = ObjectId>,
        changed: impl IntoIterator<Item = ObjectId>,
        removed: impl IntoIterator<Item = ObjectId>,
    ) {
        if before.document_id != after.document_id || before.revision == after.revision {
            return;
        }
        let delta = ShadowDelta {
            from_revision: before.revision,
            to_revision: after.revision,
            added: added.into_iter().collect::<BTreeSet<_>>(),
            changed: changed.into_iter().collect::<BTreeSet<_>>(),
            removed: removed.into_iter().collect::<BTreeSet<_>>(),
        };
        if let Ok(mut guard) = store().lock() {
            if guard.len() >= 1024 {
                guard.clear();
            }
            guard.insert((after.document_id.clone(), before.revision, after.revision), delta);
        }
    }

    pub fn try_get(before: &ShadowSnapshot, after: &ShadowSnapshot) -> Option<ShadowDelta> {
        if before.document_id != after.document_id {
            return None;
        }
        let guard = store().lock().ok()?;
        guard
            .get(&(after.document_id.clone(), before.revision, after.revision))
            .cloned()
    }
}
