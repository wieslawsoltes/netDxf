use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::error::{DxfError, Result};
use crate::io::dxf_group_code::{DxfGroupCode, DxfHandleKind, DxfTagValueType};
use crate::io::dxf_raw_document::DxfRawDocument;
use crate::io::dxf_raw_handle_model::{
    DxfRawDependencyClosure, DxfRawHandleDiagnostic, DxfRawHandleDiagnosticKind,
    DxfRawHandleIndexOptions, DxfRawHandleOccurrence, DxfRawHandleRole, DxfRawReferenceTraversal,
};
use crate::io::dxf_raw_record::DxfRawRecord;
use crate::io::dxf_tag::DxfTag;

/// Immutable, context-aware identity and reference index over a [`DxfRawDocument`] snapshot.
///
/// Mirrors `netDxf.IO.DxfRawHandleIndex` and `DxfRawHandleOperations`.
#[derive(Clone, Debug)]
pub struct DxfRawHandleIndex {
    document: DxfRawDocument,
    options: DxfRawHandleIndexOptions,
    occurrences: Vec<DxfRawHandleOccurrence>,
    diagnostics: Vec<DxfRawHandleDiagnostic>,
    identities: HashMap<u64, Vec<usize>>,
    incoming: HashMap<u64, Vec<usize>>,
    by_record: HashMap<usize, Vec<usize>>,
    record_count: usize,
    has_opaque_object_code5: bool,
}

impl DxfRawHandleIndex {
    /// Builds a bounded handle index over `document`.
    pub fn create(document: &DxfRawDocument, options: DxfRawHandleIndexOptions) -> Result<Self> {
        let mut index = Self {
            document: document.clone(),
            options,
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
            identities: HashMap::new(),
            incoming: HashMap::new(),
            by_record: HashMap::new(),
            record_count: 0,
            has_opaque_object_code5: false,
        };

        let mut global_record_idx = 0usize;
        for section in &document.sections {
            let mut cursor = section.start_tag_index;
            let mut current_table: Option<String> = None;
            for record in &section.records {
                if global_record_idx >= index.options.maximum_records {
                    return Err(DxfError::InvalidValue(
                        "Raw handle record budget exceeded.".to_string(),
                    ));
                }
                index.read_unscoped(&section.name, cursor, record.start_tag_index)?;
                if section.name.eq_ignore_ascii_case("TABLES")
                    && record.name.eq_ignore_ascii_case("TABLE")
                {
                    current_table = record
                        .tags
                        .iter()
                        .find(|t| t.code == 2)
                        .map(|t| t.value.as_str().to_string());
                }
                index.read_record(
                    &section.name,
                    global_record_idx,
                    record,
                    current_table.as_deref(),
                )?;
                if record.name.eq_ignore_ascii_case("ENDTAB") {
                    current_table = None;
                }
                cursor = record.end_tag_index;
                global_record_idx += 1;
            }
            index.read_unscoped(&section.name, cursor, section.end_tag_index)?;
        }
        index.record_count = global_record_idx;
        index.resolve_diagnostics()?;
        index.find_owner_cycles()?;
        Ok(index)
    }

    /// Exposed handle slots in original tag order, including opaque slots.
    pub fn occurrences(&self) -> &[DxfRawHandleOccurrence] {
        &self.occurrences
    }

    /// Deterministic structural diagnostics found while indexing.
    pub fn diagnostics(&self) -> &[DxfRawHandleDiagnostic] {
        &self.diagnostics
    }

    /// Total number of indexed records across all sections.
    pub fn record_count(&self) -> usize {
        self.record_count
    }

    /// Finds all definitions of a hexadecimal handle (never choosing among duplicates).
    pub fn find_definitions(&self, handle: &str) -> Result<Vec<&DxfRawHandleOccurrence>> {
        let numeric = parse_handle(handle)?;
        Ok(self
            .identities
            .get(&numeric)
            .map(|idxs| idxs.iter().map(|&i| &self.occurrences[i]).collect())
            .unwrap_or_default())
    }

    /// Finds all interpreted references to a hexadecimal handle, including unresolved references.
    pub fn find_references(&self, handle: &str) -> Result<Vec<&DxfRawHandleOccurrence>> {
        let numeric = parse_handle(handle)?;
        Ok(self
            .incoming
            .get(&numeric)
            .map(|idxs| idxs.iter().map(|&i| &self.occurrences[i]).collect())
            .unwrap_or_default())
    }

    /// Gets all handle occurrences belonging to a global record index.
    pub fn get_occurrences(&self, record_index: usize) -> Result<Vec<&DxfRawHandleOccurrence>> {
        if record_index >= self.record_count {
            return Err(DxfError::InvalidValue(format!(
                "Record index {record_index} is out of range (record_count = {}).",
                self.record_count
            )));
        }
        Ok(self
            .by_record
            .get(&record_index)
            .map(|idxs| idxs.iter().map(|&i| &self.occurrences[i]).collect())
            .unwrap_or_default())
    }

    /// Iteratively traverses outgoing exposed references from `root_record_indices`.
    pub fn get_dependency_closure(
        &self,
        root_record_indices: &[usize],
        traversal: DxfRawReferenceTraversal,
    ) -> Result<DxfRawDependencyClosure> {
        let mut selected_records: HashSet<usize> = HashSet::new();
        let mut pending: VecDeque<usize> = VecDeque::new();
        let mut visited_handles: Vec<u64> = Vec::new();
        let mut seen_visited_handles: HashSet<u64> = HashSet::new();

        for (count, &root) in root_record_indices.iter().enumerate() {
            if count >= self.options.maximum_occurrences {
                return Err(DxfError::InvalidValue(
                    "Raw dependency root enumeration budget exceeded.".to_string(),
                ));
            }
            if root >= self.record_count {
                return Err(DxfError::InvalidValue(format!(
                    "Root record index {root} is out of range."
                )));
            }
            if selected_records.insert(root) {
                pending.push_back(root);
                if let Some(h) = self.record_identity_handle(root) {
                    if seen_visited_handles.insert(h) {
                        visited_handles.push(h);
                    }
                }
            }
        }

        let mut unresolved = Vec::new();
        let mut ambiguous = Vec::new();
        let mut opaque = Vec::new();

        while let Some(rec_idx) = pending.pop_front() {
            let Some(item_indices) = self.by_record.get(&rec_idx) else {
                continue;
            };
            for &occ_idx in item_indices {
                let item = &self.occurrences[occ_idx];
                if item.role == DxfRawHandleRole::Opaque {
                    opaque.push(item.handle);
                }
                if item.handle == 0 || !traversal.intersects(traversal_for(item.role)) {
                    continue;
                }
                let Some(targets) = self.identities.get(&item.handle) else {
                    unresolved.push(item.handle);
                    continue;
                };
                if targets.len() != 1 {
                    ambiguous.push(item.handle);
                    continue;
                }
                let next_record = self.occurrences[targets[0]].record_index;
                if selected_records.insert(next_record) {
                    pending.push_back(next_record);
                    if seen_visited_handles.insert(item.handle) {
                        visited_handles.push(item.handle);
                    }
                }
            }
        }

        Ok(DxfRawDependencyClosure {
            visited_handles,
            unresolved_handles: unresolved,
            ambiguous_references: ambiguous,
            uninterpreted_handles: opaque,
        })
    }

    /// Simultaneously remaps unique object identities and all interpreted exposed references.
    ///
    /// Supports simultaneous swaps and permutations, rejects ambiguous/duplicate/null identities,
    /// malformed control groups, unchanged collisions, capture of dangling references, and
    /// opaque handle slots touched by any source or target. Raises `$HANDSEED` past all
    /// identities when present and required.
    pub fn remap_handles(&self, mapping: &BTreeMap<String, String>) -> Result<DxfRawDocument> {
        let mut changes: HashMap<u64, u64> = HashMap::new();
        let mut supplied: HashSet<u64> = HashSet::new();

        for (count, (src_str, dst_str)) in mapping.iter().enumerate() {
            if count >= self.options.maximum_occurrences {
                return Err(DxfError::InvalidValue(
                    "Raw handle mapping budget exceeded.".to_string(),
                ));
            }
            let src = parse_handle(src_str)?;
            let dst = parse_handle(dst_str)?;
            if src == 0 || dst == 0 {
                return Err(DxfError::InvalidValue(
                    "Identity remapping cannot use the null handle.".to_string(),
                ));
            }
            if !supplied.insert(src) {
                return Err(DxfError::InvalidValue(
                    "Mapping keys alias the same numeric source handle.".to_string(),
                ));
            }
            let Some(defs) = self.identities.get(&src) else {
                return Err(DxfError::InvalidValue(format!(
                    "Source handle {src:X} does not have an indexed identity."
                )));
            };
            if defs.len() != 1 {
                return Err(DxfError::InvalidValue(format!(
                    "Source handle {src:X} must have exactly one indexed identity."
                )));
            }
            if src != dst {
                changes.insert(src, dst);
            }
        }

        if changes.is_empty() {
            return Ok(self.document.clone());
        }

        if self.has_opaque_object_code5 {
            return Err(DxfError::InvalidValue(
                "Opaque OBJECTS group-5 payloads require an application-specific schema before handle remapping."
                    .to_string(),
            ));
        }

        for diag in &self.diagnostics {
            if matches!(
                diag.kind,
                DxfRawHandleDiagnosticKind::DuplicateIdentity
                    | DxfRawHandleDiagnosticKind::MultipleIdentities
                    | DxfRawHandleDiagnosticKind::NullIdentity
                    | DxfRawHandleDiagnosticKind::InvalidControlGroup
            ) {
                return Err(DxfError::InvalidValue(
                    "Handle remapping requires unambiguous identities and valid common control framing."
                        .to_string(),
                ));
            }
        }

        let mut targets: HashSet<u64> = HashSet::new();
        for &target in changes.values() {
            if !targets.insert(target) {
                return Err(DxfError::InvalidValue(format!(
                    "Multiple identities cannot share target handle {target:X}."
                )));
            }
            if self.identities.contains_key(&target) && !changes.contains_key(&target) {
                return Err(DxfError::InvalidValue(format!(
                    "Target handle {target:X} collides with an unchanged object identity."
                )));
            }
            if !self.identities.contains_key(&target) && self.incoming.contains_key(&target) {
                return Err(DxfError::InvalidValue(format!(
                    "Target handle {target:X} would capture a previously unresolved reference."
                )));
            }
        }

        let mut maximum = 0u64;
        for &id in self.identities.keys() {
            let mapped = changes.get(&id).copied().unwrap_or(id);
            if mapped > maximum {
                maximum = mapped;
            }
        }

        let mut seed_occ: Option<&DxfRawHandleOccurrence> = None;
        let mut replacements: HashMap<usize, DxfTag> = HashMap::new();
        for item in &self.occurrences {
            if item.role == DxfRawHandleRole::Opaque
                && (changes.contains_key(&item.handle) || targets.contains(&item.handle))
            {
                return Err(DxfError::InvalidValue(
                    "An opaque handle slot is affected by handle remapping.".to_string(),
                ));
            }
            if item.role == DxfRawHandleRole::HeaderSeed {
                if seed_occ.is_some() {
                    return Err(DxfError::InvalidValue(
                        "Ambiguous repeated $HANDSEED declarations cannot be repaired implicitly."
                            .to_string(),
                    ));
                }
                seed_occ = Some(item);
                continue;
            }
            if (item.role == DxfRawHandleRole::Identity || item.is_reference())
                && changes.contains_key(&item.handle)
            {
                let new_val = changes[&item.handle];
                replacements.insert(
                    item.tag_index,
                    DxfTag::string(item.group_code as i16, format!("{new_val:X}")),
                );
            }
        }

        if let Some(seed) = seed_occ {
            if seed.handle <= maximum {
                let next_seed = maximum.checked_add(1).ok_or_else(|| {
                    DxfError::InvalidValue(
                        "No representable next $HANDSEED remains after remapping.".to_string(),
                    )
                })?;
                replacements.insert(
                    seed.tag_index,
                    DxfTag::string(seed.group_code as i16, format!("{next_seed:X}")),
                );
            }
        }

        let mut new_tags = self.document.tags.clone();
        for (idx, replacement) in replacements {
            if let Some(slot) = new_tags.get_mut(idx) {
                *slot = replacement;
            }
        }
        Ok(DxfRawDocument::create(new_tags, self.document.is_binary))
    }

    fn record_identity_handle(&self, record_index: usize) -> Option<u64> {
        self.by_record.get(&record_index).and_then(|idxs| {
            idxs.iter()
                .map(|&i| &self.occurrences[i])
                .find(|o| o.role == DxfRawHandleRole::Identity)
                .map(|o| o.handle)
        })
    }

    fn read_unscoped(&mut self, section_name: &str, start: usize, end: usize) -> Result<()> {
        let end = end.min(self.document.tags.len());
        for i in start..end {
            let tag = self.document.tags[i].clone();
            if DxfGroupCode::try_get_value_type(tag.code) == Some(DxfTagValueType::Handle) {
                if let Ok(handle) = parse_handle(tag.value.as_str()) {
                    self.add_occurrence(
                        section_name,
                        None,
                        i,
                        tag.code,
                        handle,
                        DxfRawHandleRole::Opaque,
                        None,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn read_record(
        &mut self,
        section_name: &str,
        record_index: usize,
        record: &DxfRawRecord,
        table: Option<&str>,
    ) -> Result<()> {
        let header = section_name.eq_ignore_ascii_case("HEADER");
        let database = section_name.eq_ignore_ascii_case("ENTITIES")
            || section_name.eq_ignore_ascii_case("BLOCKS")
            || section_name.eq_ignore_ascii_case("TABLES")
            || section_name.eq_ignore_ascii_case("OBJECTS");
        let dimstyle = section_name.eq_ignore_ascii_case("TABLES")
            && table.is_some_and(|t| t.eq_ignore_ascii_case("DIMSTYLE"))
            && record.name.eq_ignore_ascii_case("DIMSTYLE");
        let xrecord = section_name.eq_ignore_ascii_case("OBJECTS")
            && record.name.eq_ignore_ascii_case("XRECORD");

        let mut payload = false;
        let mut embedded = false;
        let mut uncertain = false;
        let mut subclass: Option<String> = None;
        let mut application: Option<String> = None;
        let mut groups: Vec<String> = Vec::new();

        let tag_end = record.end_tag_index.min(self.document.tags.len());
        let tag_start = record.start_tag_index.saturating_add(1).min(tag_end);

        for i in tag_start..tag_end {
            let tag = self.document.tags[i].clone();
            if tag.code == 999 {
                continue;
            }
            if section_name.eq_ignore_ascii_case("OBJECTS")
                && tag.code == 5
                && parse_handle(tag.value.as_str()).is_err()
            {
                self.has_opaque_object_code5 = true;
                continue;
            }
            if database
                && !payload
                && groups.is_empty()
                && tag.code == 101
                && tag.value.as_str().eq_ignore_ascii_case("Embedded Object")
            {
                payload = true;
                embedded = true;
                application = None;
                continue;
            }
            if !payload && tag.code == 102 {
                let control = tag.value.as_str();
                if let Some(stripped) = control.strip_prefix('{') {
                    groups.push(stripped.to_string());
                } else if control == "}" && !groups.is_empty() {
                    groups.pop();
                } else {
                    self.push_diagnostic(
                        DxfRawHandleDiagnosticKind::InvalidControlGroup,
                        record_index,
                        i,
                        0,
                        "Unmatched or invalid group-102 control string.",
                    )?;
                    uncertain = true;
                }
                continue;
            }
            if !embedded && groups.is_empty() {
                if !payload && tag.code == 100 {
                    let sc = tag.value.as_str().to_string();
                    if xrecord && sc.eq_ignore_ascii_case("AcDbXrecord") {
                        payload = true;
                    }
                    subclass = Some(sc);
                }
                if tag.code == 1001 {
                    application = Some(tag.value.as_str().to_string());
                } else if tag.code < 1000 {
                    application = None;
                }
            }
            if DxfGroupCode::try_get_value_type(tag.code) != Some(DxfTagValueType::Handle) {
                continue;
            }
            let Ok(handle) = parse_handle(tag.value.as_str()) else {
                continue;
            };
            let handle_kind = DxfGroupCode::get_handle_kind(tag.code);
            let mut role = DxfRawHandleRole::Opaque;
            if !uncertain && !embedded {
                if !groups.is_empty() {
                    if database
                        && groups.len() == 1
                        && groups[0].eq_ignore_ascii_case("ACAD_REACTORS")
                        && tag.code == 330
                    {
                        role = DxfRawHandleRole::Reactor;
                    } else if database
                        && groups.len() == 1
                        && groups[0].eq_ignore_ascii_case("ACAD_XDICTIONARY")
                        && tag.code == 360
                    {
                        role = DxfRawHandleRole::ExtensionDictionary;
                    }
                } else if header {
                    if record.name.eq_ignore_ascii_case("$HANDSEED") && tag.code == 5 {
                        role = DxfRawHandleRole::HeaderSeed;
                    } else if handle_kind == DxfHandleKind::Arbitrary {
                        role = DxfRawHandleRole::Arbitrary;
                    } else if role_for_kind(handle_kind) != DxfRawHandleRole::Opaque {
                        role = DxfRawHandleRole::HeaderReference;
                    }
                } else if database {
                    if application.is_some() {
                        role = if tag.code == 1005 {
                            DxfRawHandleRole::XData
                        } else {
                            DxfRawHandleRole::Opaque
                        };
                    } else if !payload {
                        let id_code = if dimstyle { 105 } else { 5 };
                        if subclass.is_none() && tag.code == id_code {
                            role = DxfRawHandleRole::Identity;
                        } else if subclass.is_none() && tag.code == 330 {
                            role = DxfRawHandleRole::Owner;
                        } else {
                            role = role_for_kind(handle_kind);
                        }
                    }
                }
            }
            self.add_occurrence(
                section_name,
                Some(record_index),
                i,
                tag.code,
                handle,
                role,
                subclass.clone(),
            )?;
        }

        if !groups.is_empty() {
            self.push_diagnostic(
                DxfRawHandleDiagnosticKind::InvalidControlGroup,
                record_index,
                tag_end.saturating_sub(1),
                0,
                "Unterminated group-102 control block.",
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_occurrence(
        &mut self,
        section_name: &str,
        record_index: Option<usize>,
        tag_index: usize,
        code: i16,
        handle: u64,
        role: DxfRawHandleRole,
        subclass: Option<String>,
    ) -> Result<()> {
        if self.occurrences.len() >= self.options.maximum_occurrences {
            return Err(DxfError::InvalidValue(
                "Raw handle occurrence budget exceeded.".to_string(),
            ));
        }
        let idx = self.occurrences.len();
        let occ = DxfRawHandleOccurrence {
            section_name: section_name.to_string(),
            record_index: record_index.unwrap_or(usize::MAX),
            tag_index,
            group_code: i32::from(code),
            handle,
            role,
            subclass,
        };
        let is_ref = occ.is_reference();
        self.occurrences.push(occ);

        if let Some(rec_idx) = record_index {
            self.by_record.entry(rec_idx).or_default().push(idx);
        }
        if role == DxfRawHandleRole::Identity {
            self.identities.entry(handle).or_default().push(idx);
        } else if is_ref {
            self.incoming.entry(handle).or_default().push(idx);
        }
        Ok(())
    }

    fn push_diagnostic(
        &mut self,
        kind: DxfRawHandleDiagnosticKind,
        record_index: usize,
        tag_index: usize,
        handle: u64,
        message: &str,
    ) -> Result<()> {
        if self.diagnostics.len() >= self.options.maximum_diagnostics {
            return Err(DxfError::InvalidValue(
                "Raw handle diagnostic budget exceeded.".to_string(),
            ));
        }
        self.diagnostics.push(DxfRawHandleDiagnostic {
            kind,
            handle,
            message: message.to_string(),
            record_index,
            tag_index_value: tag_index,
        });
        Ok(())
    }

    fn resolve_diagnostics(&mut self) -> Result<()> {
        let mut seen_identity: HashSet<usize> = HashSet::new();
        let mut seen_owner: HashSet<usize> = HashSet::new();
        let mut pending: Vec<(DxfRawHandleDiagnosticKind, usize, usize, u64, &'static str)> =
            Vec::new();

        for item in &self.occurrences {
            if item.role == DxfRawHandleRole::Identity {
                if item.handle == 0 {
                    pending.push((
                        DxfRawHandleDiagnosticKind::NullIdentity,
                        item.record_index,
                        item.tag_index,
                        item.handle,
                        "An object identity cannot be the null handle.",
                    ));
                }
                if self
                    .identities
                    .get(&item.handle)
                    .is_some_and(|v| v.len() > 1)
                {
                    pending.push((
                        DxfRawHandleDiagnosticKind::DuplicateIdentity,
                        item.record_index,
                        item.tag_index,
                        item.handle,
                        "Duplicate numeric object identity.",
                    ));
                }
                if !seen_identity.insert(item.record_index) {
                    pending.push((
                        DxfRawHandleDiagnosticKind::MultipleIdentities,
                        item.record_index,
                        item.tag_index,
                        item.handle,
                        "More than one identity slot in the record.",
                    ));
                }
            }
            if item.role == DxfRawHandleRole::Owner && !seen_owner.insert(item.record_index) {
                pending.push((
                    DxfRawHandleDiagnosticKind::MultipleOwners,
                    item.record_index,
                    item.tag_index,
                    item.handle,
                    "More than one common owner slot in the record.",
                ));
            }
            if !item.is_reference() || item.handle == 0 {
                continue;
            }
            match self.identities.get(&item.handle) {
                None => pending.push((
                    DxfRawHandleDiagnosticKind::UnresolvedReference,
                    item.record_index,
                    item.tag_index,
                    item.handle,
                    "Nonzero reference has no indexed identity.",
                )),
                Some(matches) if matches.len() != 1 => pending.push((
                    DxfRawHandleDiagnosticKind::AmbiguousReference,
                    item.record_index,
                    item.tag_index,
                    item.handle,
                    "Reference has more than one indexed definition.",
                )),
                Some(_) => {}
            }
        }

        for (kind, rec, tag, handle, msg) in pending {
            self.push_diagnostic(kind, rec, tag, handle, msg)?;
        }
        Ok(())
    }

    fn find_owner_cycles(&mut self) -> Result<()> {
        let mut owners: HashMap<usize, usize> = HashMap::new();
        let mut multiple: HashSet<usize> = HashSet::new();
        for (idx, item) in self.occurrences.iter().enumerate() {
            if item.role == DxfRawHandleRole::Owner {
                if let std::collections::hash_map::Entry::Vacant(e) =
                    owners.entry(item.record_index)
                {
                    e.insert(idx);
                } else {
                    multiple.insert(item.record_index);
                }
            }
        }
        for rec in multiple {
            owners.remove(&rec);
        }

        let mut finished: HashSet<usize> = HashSet::new();
        let mut cycle_diags: Vec<(usize, usize, u64)> = Vec::new();

        for seed in &self.occurrences {
            if seed.role != DxfRawHandleRole::Identity
                || seed.handle == 0
                || self
                    .identities
                    .get(&seed.handle)
                    .map_or(true, |v| v.len() != 1)
                || finished.contains(&seed.record_index)
            {
                continue;
            }
            let mut path: Vec<usize> = Vec::new();
            let mut current: HashMap<usize, usize> = HashMap::new();
            let mut node = Some(seed.record_index);
            while let Some(rec) = node {
                if finished.contains(&rec) {
                    break;
                }
                if let Some(&cycle_start) = current.get(&rec) {
                    for &member in &path[cycle_start..] {
                        if let Some(&owner_occ_idx) = owners.get(&member) {
                            let occ = &self.occurrences[owner_occ_idx];
                            cycle_diags.push((member, occ.tag_index, occ.handle));
                        }
                    }
                    break;
                }
                current.insert(rec, path.len());
                path.push(rec);
                node = owners.get(&rec).and_then(|&owner_occ_idx| {
                    let owner_handle = self.occurrences[owner_occ_idx].handle;
                    if owner_handle == 0 {
                        return None;
                    }
                    let defs = self.identities.get(&owner_handle)?;
                    if defs.len() == 1 {
                        Some(self.occurrences[defs[0]].record_index)
                    } else {
                        None
                    }
                });
            }
            for done in path {
                finished.insert(done);
            }
        }

        for (rec, tag, handle) in cycle_diags {
            self.push_diagnostic(
                DxfRawHandleDiagnosticKind::OwnerCycle,
                rec,
                tag,
                handle,
                "Cycle among common owner links.",
            )?;
        }
        Ok(())
    }
}

fn parse_handle(value: &str) -> Result<u64> {
    if value.is_empty() || value.len() > 16 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(DxfError::InvalidValue(format!(
            "Expected 1..=16 hexadecimal digits, got '{value}'."
        )));
    }
    u64::from_str_radix(value, 16)
        .map_err(|_| DxfError::InvalidValue(format!("Invalid hexadecimal handle '{value}'.")))
}

fn role_for_kind(kind: DxfHandleKind) -> DxfRawHandleRole {
    match kind {
        DxfHandleKind::SoftPointer => DxfRawHandleRole::SoftPointer,
        DxfHandleKind::HardPointer => DxfRawHandleRole::HardPointer,
        DxfHandleKind::SoftOwner => DxfRawHandleRole::SoftOwner,
        DxfHandleKind::HardOwner => DxfRawHandleRole::HardOwner,
        DxfHandleKind::Arbitrary => DxfRawHandleRole::Arbitrary,
        _ => DxfRawHandleRole::Opaque,
    }
}

fn traversal_for(role: DxfRawHandleRole) -> DxfRawReferenceTraversal {
    match role {
        DxfRawHandleRole::HardPointer => DxfRawReferenceTraversal::HARD_POINTERS,
        DxfRawHandleRole::SoftPointer => DxfRawReferenceTraversal::SOFT_POINTERS,
        DxfRawHandleRole::HardOwner | DxfRawHandleRole::ExtensionDictionary => {
            DxfRawReferenceTraversal::HARD_OWNERSHIP
        }
        DxfRawHandleRole::SoftOwner => DxfRawReferenceTraversal::SOFT_OWNERSHIP,
        DxfRawHandleRole::Owner => DxfRawReferenceTraversal::PARENT_OWNERS,
        DxfRawHandleRole::Reactor => DxfRawReferenceTraversal::REACTORS,
        DxfRawHandleRole::XData => DxfRawReferenceTraversal::XDATA,
        DxfRawHandleRole::HeaderReference => DxfRawReferenceTraversal::HEADER_REFERENCES,
        _ => DxfRawReferenceTraversal::NONE,
    }
}
