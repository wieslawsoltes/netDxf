use std::collections::{HashMap, HashSet, VecDeque};

use crate::error::{DxfError, Result};
use crate::io::dxf_raw_document::DxfRawDocument;
use crate::io::dxf_raw_handle_index::DxfRawHandleIndex;
use crate::io::dxf_raw_handle_model::{DxfRawHandleIndexOptions, DxfRawHandleRole};
use crate::io::dxf_raw_object_model::{DxfRawObjectStore, DxfRawStoredObject};
use crate::io::dxf_tag::DxfTag;

/// Span of an `{ACAD_XDICTIONARY ... }` control group inside a raw DXF record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DxfRawExtensionDictionarySpan {
    pub start_tag_index: usize,
    pub end_tag_index: usize,
    pub target_handle: String,
}

/// Ownership graph inspection and tag-level extension dictionary operations over raw DXF objects.
///
/// Mirrors `netDxf.IO.DxfRawObjectGraph`.
#[derive(Clone, Debug)]
pub struct DxfRawObjectGraph<'a> {
    store: &'a DxfRawObjectStore,
    children_by_owner: HashMap<u64, Vec<u64>>,
}

impl<'a> DxfRawObjectGraph<'a> {
    /// Builds an ownership graph view over a [`DxfRawObjectStore`].
    pub fn new(store: &'a DxfRawObjectStore) -> Self {
        let mut children_by_owner: HashMap<u64, Vec<u64>> = HashMap::new();
        for obj in store.objects.values() {
            let owner = obj.owner_handle();
            if owner != 0 {
                children_by_owner
                    .entry(owner)
                    .or_default()
                    .push(obj.handle());
            }
        }
        Self {
            store,
            children_by_owner,
        }
    }

    /// Returns the immediate owned child handles of `owner_handle`.
    pub fn children(&self, owner_handle: u64) -> &[u64] {
        self.children_by_owner
            .get(&owner_handle)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns the owner handle of `handle`, if present and non-zero.
    pub fn parent(&self, handle: u64) -> Option<u64> {
        let owner = self.store.get(handle)?.owner_handle();
        (owner != 0).then_some(owner)
    }

    /// Walks upward through owner links from `handle`, stopping at root or cycle.
    pub fn ancestors(&self, handle: u64) -> Vec<u64> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(handle);
        let mut current = self.parent(handle);
        while let Some(owner) = current {
            if !seen.insert(owner) {
                break;
            }
            result.push(owner);
            current = self.parent(owner);
        }
        result
    }

    /// Returns `handle` and all transitively owned descendants in BFS order.
    ///
    /// Returns an error if an ownership cycle is encountered.
    pub fn owned_tree(&self, handle: u64) -> Result<Vec<&'a DxfRawStoredObject>> {
        let root = self.store.get(handle).ok_or_else(|| {
            DxfError::InvalidValue(format!("Unknown stored object handle {handle:X}."))
        })?;
        let mut queue = VecDeque::new();
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        queue.push_back(root);
        while let Some(current) = queue.pop_front() {
            if !seen.insert(current.handle()) {
                return Err(DxfError::InvalidValue(format!(
                    "Ownership cycle detected at handle {:X}.",
                    current.handle()
                )));
            }
            result.push(current);
            for &child_h in self.children(current.handle()) {
                if let Some(child) = self.store.get(child_h) {
                    queue.push_back(child);
                }
            }
        }
        Ok(result)
    }

    /// Resolves a slash/segment dictionary path starting from the root dictionary.
    pub fn resolve_path(&self, segments: &[&str]) -> Option<&'a DxfRawStoredObject> {
        let mut current_handle = self.store.root_dictionary_handle?;
        for segment in segments {
            let dict = match self.store.get(current_handle)? {
                DxfRawStoredObject::Dictionary(d) => d,
                _ => return None,
            };
            let entry = dict.find(segment)?;
            current_handle = entry.target_handle;
        }
        self.store.get(current_handle)
    }

    /// Detects all handles participating in ownership cycles inside the store.
    pub fn detect_ownership_cycles(&self) -> Vec<u64> {
        let mut finished = HashSet::new();
        let mut in_cycle = Vec::new();
        let mut reported = HashSet::new();

        for obj in self.store.objects.values() {
            let start = obj.handle();
            if finished.contains(&start) {
                continue;
            }
            let mut path = Vec::new();
            let mut index_in_path = HashMap::new();
            let mut cur = Some(start);
            while let Some(h) = cur {
                if finished.contains(&h) {
                    break;
                }
                if let Some(&pos) = index_in_path.get(&h) {
                    for &member in &path[pos..] {
                        if reported.insert(member) {
                            in_cycle.push(member);
                        }
                    }
                    break;
                }
                index_in_path.insert(h, path.len());
                path.push(h);
                cur = self.parent(h).filter(|p| self.store.get(*p).is_some());
            }
            for h in path {
                finished.insert(h);
            }
        }
        in_cycle
    }

    /// Returns stored objects (excluding the root dictionary) whose owner handle is 0 or not present in the store.
    pub fn find_orphans(&self) -> Vec<u64> {
        let root = self.store.root_dictionary_handle;
        self.store
            .objects
            .values()
            .filter(|obj| Some(obj.handle()) != root)
            .filter(|obj| {
                let owner = obj.owner_handle();
                owner == 0 || self.store.get(owner).is_none()
            })
            .map(|obj| obj.handle())
            .collect()
    }

    /// Checks whether deleting the owned tree rooted at `handle` would invalidate any external
    /// reference in `doc` (matching C# `DxfRawObjectTransaction.DeleteTree`).
    pub fn check_safe_to_delete_subtree(
        &self,
        handle: u64,
        doc: &DxfRawDocument,
    ) -> Result<Vec<u64>> {
        if self.store.root_dictionary_handle == Some(handle) {
            return Err(DxfError::InvalidValue(
                "The root dictionary cannot be deleted.".to_string(),
            ));
        }
        let tree = self.owned_tree(handle)?;
        let deleted: HashSet<u64> = tree.iter().map(|o| o.handle()).collect();
        let index = DxfRawHandleIndex::create(doc, DxfRawHandleIndexOptions::default())?;
        let mut record_ids: HashMap<usize, u64> = HashMap::new();
        for occ in index.occurrences() {
            if occ.role == DxfRawHandleRole::Identity && occ.record_index != usize::MAX {
                record_ids.insert(occ.record_index, occ.handle);
            }
        }
        for occ in index.occurrences() {
            if !deleted.contains(&occ.handle)
                || matches!(
                    occ.role,
                    DxfRawHandleRole::Identity
                        | DxfRawHandleRole::HeaderSeed
                        | DxfRawHandleRole::Arbitrary
                )
            {
                continue;
            }
            if let Some(&src) = record_ids.get(&occ.record_index) {
                if deleted.contains(&src) {
                    continue;
                }
            }
            return Err(DxfError::InvalidValue(format!(
                "Deleting subtree {:X} would invalidate external reference to {:X}.",
                handle, occ.handle
            )));
        }
        Ok(tree.into_iter().map(|o| o.handle()).collect())
    }

    /// Finds the index where a raw record's common header ends (first `100`, `101`, or `1001` outside `{...}` controls).
    pub fn common_end(tags: &[DxfTag]) -> Result<usize> {
        let mut depth = 0usize;
        for (i, t) in tags.iter().enumerate().skip(1) {
            if t.code == 102 {
                let text = t.value.as_str();
                if text.starts_with('{') {
                    depth += 1;
                } else if text == "}" && depth > 0 {
                    depth -= 1;
                } else {
                    return Err(DxfError::InvalidValue(
                        "Malformed common control group.".to_string(),
                    ));
                }
            } else if depth == 0 && matches!(t.code, 100 | 101 | 1001) {
                return Ok(i);
            }
        }
        if depth != 0 {
            return Err(DxfError::InvalidValue(
                "Unterminated common control group.".to_string(),
            ));
        }
        Ok(tags.len())
    }

    /// Locates the `{ACAD_XDICTIONARY` group-102 block and its group-360 dictionary handle inside `tags`.
    pub fn find_extension_dictionary(
        tags: &[DxfTag],
    ) -> Result<Option<DxfRawExtensionDictionarySpan>> {
        let end = Self::common_end(tags)?;
        let mut depth = 0usize;
        let mut start: Option<usize> = None;
        let mut target: Option<String> = None;
        let mut result: Option<DxfRawExtensionDictionarySpan> = None;

        for (i, t) in tags.iter().enumerate().take(end).skip(1) {
            if t.code == 102 {
                let text = t.value.as_str();
                if text.starts_with('{') {
                    if depth == 0 && text == "{ACAD_XDICTIONARY" {
                        start = Some(i);
                        target = None;
                    } else if start.is_some() {
                        return Err(DxfError::InvalidValue(
                            "Nested extension dictionary controls are not supported.".to_string(),
                        ));
                    }
                    depth += 1;
                } else {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        if let Some(s) = start.take() {
                            let handle = target.take().ok_or_else(|| {
                                DxfError::InvalidValue(
                                    "An extension dictionary requires one group-360 reference."
                                        .to_string(),
                                )
                            })?;
                            if result.is_some() {
                                return Err(DxfError::InvalidValue(
                                    "Multiple extension dictionaries on one record are invalid."
                                        .to_string(),
                                ));
                            }
                            result = Some(DxfRawExtensionDictionarySpan {
                                start_tag_index: s,
                                end_tag_index: i + 1,
                                target_handle: handle,
                            });
                        }
                    }
                }
            } else if start.is_some() && t.code != 999 {
                if t.code != 360 || target.is_some() {
                    return Err(DxfError::InvalidValue(
                        "Unsupported extension dictionary slot.".to_string(),
                    ));
                }
                let raw = t.value.as_str().trim();
                let parsed = u64::from_str_radix(raw, 16).map_err(|_| {
                    DxfError::InvalidValue(format!("Invalid extension dictionary handle '{raw}'."))
                })?;
                if parsed == 0 {
                    return Err(DxfError::InvalidValue(
                        "Extension dictionary handle cannot be null.".to_string(),
                    ));
                }
                target = Some(format!("{parsed:X}"));
            }
        }
        Ok(result)
    }

    /// Inserts an `{ACAD_XDICTIONARY / 360 <dict_handle> / }` block at the end of the common header if absent.
    pub fn ensure_extension_dictionary_tags(
        tags: &[DxfTag],
        dict_handle: &str,
    ) -> Result<Vec<DxfTag>> {
        if let Some(existing) = Self::find_extension_dictionary(tags)? {
            if !existing.target_handle.eq_ignore_ascii_case(dict_handle) {
                return Err(DxfError::InvalidValue(format!(
                    "Record already has extension dictionary {}, cannot attach {dict_handle}.",
                    existing.target_handle
                )));
            }
            return Ok(tags.to_vec());
        }
        let insert_at = Self::common_end(tags)?;
        let mut out = Vec::with_capacity(tags.len() + 3);
        out.extend_from_slice(&tags[..insert_at]);
        out.push(DxfTag::string(102, "{ACAD_XDICTIONARY"));
        out.push(DxfTag::string(360, dict_handle.to_ascii_uppercase()));
        out.push(DxfTag::string(102, "}"));
        out.extend_from_slice(&tags[insert_at..]);
        Ok(out)
    }

    /// Removes the `{ACAD_XDICTIONARY ... }` block from `tags`, returning the updated tags and detached handle.
    pub fn remove_extension_dictionary_tags(tags: &[DxfTag]) -> Result<Option<(Vec<DxfTag>, String)>> {
        let Some(span) = Self::find_extension_dictionary(tags)? else {
            return Ok(None);
        };
        let mut out = Vec::with_capacity(tags.len() - (span.end_tag_index - span.start_tag_index));
        out.extend_from_slice(&tags[..span.start_tag_index]);
        out.extend_from_slice(&tags[span.end_tag_index..]);
        Ok(Some((out, span.target_handle)))
    }
}
