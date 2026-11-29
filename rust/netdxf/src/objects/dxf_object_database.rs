use std::collections::{HashMap, HashSet, VecDeque};

use indexmap::IndexMap;

use crate::entities::DxfTag as EntityDxfTag;
use crate::error::{DxfError, Result};
use crate::io::{DxfGroupCode, DxfHandleKind};
use crate::objects::{
    DxfDataTable, DxfDictionary, DxfDictionaryEntry, DxfDictionaryVariable,
    DxfDictionaryWithDefault, DxfGeoData, DxfIdBuffer, DxfLayerIndex, DxfLightList,
    DxfMLeaderStyle, DxfOpaqueObject, DxfPlaceholder, DxfPlotSettingsObject, DxfSectionSettings,
    DxfSortentsTable, DxfSpatialFilter, DxfSpatialIndex, DxfStoredDimAssoc, DxfStoredField,
    DxfStoredSunStudy, DxfSun, DxfTableStyle, DxfVbaProject, DxfWipeoutVariables, DxfXRecord,
};

/// Typed payload stored in a [`DxfObjectDatabase`] record.
#[derive(Clone, Debug, PartialEq)]
pub enum DxfDatabaseObjectPayload {
    Dictionary(DxfDictionary),
    DictionaryWithDefault(DxfDictionaryWithDefault),
    DictionaryVariable(DxfDictionaryVariable),
    XRecord(DxfXRecord),
    IdBuffer(DxfIdBuffer),
    Placeholder(DxfPlaceholder),
    SortentsTable(DxfSortentsTable),
    SpatialFilter(DxfSpatialFilter),
    SpatialIndex(DxfSpatialIndex),
    LayerIndex(DxfLayerIndex),
    LightList(DxfLightList),
    PlotSettings(DxfPlotSettingsObject),
    SectionSettings(DxfSectionSettings),
    DataTable(DxfDataTable),
    VbaProject(DxfVbaProject),
    WipeoutVariables(DxfWipeoutVariables),
    TableStyle(DxfTableStyle),
    MLeaderStyle(DxfMLeaderStyle),
    GeoData(DxfGeoData),
    Sun(DxfSun),
    SunStudy(DxfStoredSunStudy),
    Field(DxfStoredField),
    DimAssoc(DxfStoredDimAssoc),
    Opaque(DxfOpaqueObject),
}

impl DxfDatabaseObjectPayload {
    /// Returns the DXF object code name for this database object.
    pub fn code_name(&self) -> &'static str {
        match self {
            Self::Dictionary(_) => "DICTIONARY",
            Self::DictionaryWithDefault(_) => "ACDBDICTIONARYWDFLT",
            Self::DictionaryVariable(_) => "DICTIONARYVAR",
            Self::XRecord(_) => "XRECORD",
            Self::IdBuffer(_) => "IDBUFFER",
            Self::Placeholder(_) => "ACDBPLACEHOLDER",
            Self::SortentsTable(_) => "SORTENTSTABLE",
            Self::SpatialFilter(_) => "SPATIAL_FILTER",
            Self::SpatialIndex(_) => "SPATIAL_INDEX",
            Self::LayerIndex(_) => "LAYER_INDEX",
            Self::LightList(_) => "LIGHTLIST",
            Self::PlotSettings(_) => "PLOTSETTINGS",
            Self::SectionSettings(_) => "SECTIONSETTINGS",
            Self::DataTable(_) => "DATATABLE",
            Self::VbaProject(_) => "VBA_PROJECT",
            Self::WipeoutVariables(_) => "WIPEOUTVARIABLES",
            Self::TableStyle(_) => "TABLESTYLE",
            Self::MLeaderStyle(_) => "MLEADERSTYLE",
            Self::GeoData(_) => "GEODATA",
            Self::Sun(_) => "SUN",
            Self::SunStudy(_) => "SUNSTUDY",
            Self::Field(_) => "FIELD",
            Self::DimAssoc(_) => "DIMASSOC",
            Self::Opaque(_) => "OPAQUE",
        }
    }
}

/// A registered object entry inside [`DxfObjectDatabase`].
#[derive(Clone, Debug, PartialEq)]
pub struct DxfDatabaseRecord {
    pub handle: String,
    pub owner_handle: Option<String>,
    pub extension_dictionary: Option<String>,
    pub persistent_reactors: Vec<String>,
    pub payload: DxfDatabaseObjectPayload,
}

/// Manages document object registration, ownership, extension dictionaries, validation, and graph cloning.
///
/// Mirrors `netDxf.Objects.DxfObjectDatabase`.
#[derive(Clone, Debug, PartialEq)]
pub struct DxfObjectDatabase {
    root_handle: String,
    next_handle: u64,
    objects: IndexMap<String, DxfDatabaseRecord>,
}

impl Default for DxfObjectDatabase {
    fn default() -> Self {
        Self::new()
    }
}

impl DxfObjectDatabase {
    /// Reserved top-level named object dictionary keys managed by DXF collections.
    pub const RESERVED_ROOT_NAMES: &'static [&'static str] = &[
        "ACAD_GROUP",
        "ACAD_LAYOUT",
        "ACAD_MLINESTYLE",
        "ACAD_IMAGE_DICT",
        "ACAD_IMAGE_VARS",
        "ACAD_DGNDEFINITIONS",
        "ACAD_DWFDEFINITIONS",
        "ACAD_PDFDEFINITIONS",
    ];

    /// Creates a new `DxfObjectDatabase` with an initialized root named object dictionary (`handle = "C"`).
    pub fn new() -> Self {
        let root_handle = "C".to_string();
        let mut root = DxfDictionary::default();
        root.object.handle = Some(root_handle.clone());
        let mut objects = IndexMap::new();
        objects.insert(
            root_handle.clone(),
            DxfDatabaseRecord {
                handle: root_handle.clone(),
                owner_handle: None,
                extension_dictionary: None,
                persistent_reactors: Vec::new(),
                payload: DxfDatabaseObjectPayload::Dictionary(root),
            },
        );
        Self {
            root_handle,
            next_handle: 0x100,
            objects,
        }
    }

    /// Returns whether `name` is reserved inside the root named object dictionary.
    pub fn is_reserved_name(name: &str) -> bool {
        Self::RESERVED_ROOT_NAMES
            .iter()
            .any(|&r| r.eq_ignore_ascii_case(name))
    }

    /// Handle of the root named object dictionary.
    pub fn root_handle(&self) -> &str {
        &self.root_handle
    }

    /// Returns a reference to the root named object dictionary.
    pub fn root(&self) -> &DxfDictionary {
        match &self.objects[&self.root_handle].payload {
            DxfDatabaseObjectPayload::Dictionary(d) => d,
            _ => unreachable!("Root record is always a DxfDictionary"),
        }
    }

    /// Returns a mutable reference to the root named object dictionary.
    pub fn root_mut(&mut self) -> &mut DxfDictionary {
        match &mut self.objects[&self.root_handle].payload {
            DxfDatabaseObjectPayload::Dictionary(d) => d,
            _ => unreachable!("Root record is always a DxfDictionary"),
        }
    }

    /// Snapshot of all registered database records, including the root dictionary.
    pub fn items(&self) -> Vec<&DxfDatabaseRecord> {
        self.objects.values().collect()
    }

    /// Looks up a registered record by hexadecimal handle (case-insensitive).
    pub fn get(&self, handle: &str) -> Option<&DxfDatabaseRecord> {
        self.objects.get(&normalize_handle(handle))
    }

    /// Mutably looks up a registered record by hexadecimal handle (case-insensitive).
    pub fn get_mut(&mut self, handle: &str) -> Option<&mut DxfDatabaseRecord> {
        self.objects.get_mut(&normalize_handle(handle))
    }

    /// Checks whether `handle` is registered in this database.
    pub fn is_registered(&self, handle: &str) -> bool {
        self.objects.contains_key(&normalize_handle(handle))
    }

    /// Allocates the next unique uppercase hexadecimal handle.
    pub fn allocate_handle(&mut self) -> String {
        loop {
            let candidate = format!("{:X}", self.next_handle);
            self.next_handle = self.next_handle.saturating_add(1);
            if !self.objects.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Registers an object payload under `owner_handle`, optionally preserving an explicit `handle`.
    pub fn register(
        &mut self,
        payload: DxfDatabaseObjectPayload,
        owner_handle: Option<&str>,
        explicit_handle: Option<&str>,
    ) -> Result<String> {
        let handle = if let Some(h) = explicit_handle {
            let norm = normalize_handle(h);
            if norm.is_empty() || is_null_handle(&norm) {
                return Err(DxfError::InvalidValue(format!(
                    "Invalid database object handle: '{h}'."
                )));
            }
            if self.objects.contains_key(&norm) {
                return Err(DxfError::InvalidValue(format!(
                    "Duplicate database object handle: '{norm}'."
                )));
            }
            if let Ok(num) = u64::from_str_radix(&norm, 16) {
                if num >= self.next_handle {
                    self.next_handle = num.saturating_add(1);
                }
            }
            norm
        } else {
            self.allocate_handle()
        };

        let owner_norm = owner_handle.map(normalize_handle);
        if let Some(ref owner) = owner_norm {
            if !self.objects.contains_key(owner) {
                return Err(DxfError::InvalidValue(format!(
                    "Owner handle '{owner}' is not registered in this database."
                )));
            }
        }

        self.objects.insert(
            handle.clone(),
            DxfDatabaseRecord {
                handle: handle.clone(),
                owner_handle: owner_norm,
                extension_dictionary: None,
                persistent_reactors: Vec::new(),
                payload,
            },
        );
        Ok(handle)
    }

    /// Adds a named entry to a registered dictionary, updating the target's owner handle.
    pub fn add_dictionary_entry(
        &mut self,
        dict_handle: &str,
        name: impl Into<String>,
        target_handle: &str,
        hard_owner: bool,
    ) -> Result<()> {
        let dict_key = normalize_handle(dict_handle);
        let target_key = normalize_handle(target_handle);
        let entry_name = name.into();
        if entry_name.trim().is_empty() {
            return Err(DxfError::InvalidValue(
                "Dictionary entry name cannot be empty.".to_string(),
            ));
        }
        if dict_key == self.root_handle && Self::is_reserved_name(&entry_name) {
            return Err(DxfError::InvalidValue(format!(
                "Dictionary entry name '{entry_name}' is reserved in the root dictionary."
            )));
        }
        if !self.objects.contains_key(&target_key) {
            return Err(DxfError::InvalidValue(format!(
                "Target handle '{target_key}' is not registered in this database."
            )));
        }
        if self.is_ancestor(&target_key, &dict_key) {
            return Err(DxfError::InvalidValue(
                "Dictionary entry would introduce an ownership cycle.".to_string(),
            ));
        }
        let dict_rec = self.objects.get_mut(&dict_key).ok_or_else(|| {
            DxfError::InvalidValue(format!("Dictionary handle '{dict_key}' not found."))
        })?;
        match &mut dict_rec.payload {
            DxfDatabaseObjectPayload::Dictionary(d) => {
                if d.entries
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(&entry_name))
                {
                    return Err(DxfError::InvalidValue(format!(
                        "Dictionary already contains entry '{entry_name}'."
                    )));
                }
                d.entries.push(DxfDictionaryEntry {
                    name: entry_name,
                    target_handle: target_key.clone(),
                    hard_owner,
                });
            }
            DxfDatabaseObjectPayload::DictionaryWithDefault(d) => {
                if d.dictionary
                    .entries
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(&entry_name))
                {
                    return Err(DxfError::InvalidValue(format!(
                        "Dictionary already contains entry '{entry_name}'."
                    )));
                }
                d.dictionary.entries.push(DxfDictionaryEntry {
                    name: entry_name,
                    target_handle: target_key.clone(),
                    hard_owner,
                });
            }
            _ => {
                return Err(DxfError::InvalidValue(format!(
                    "Handle '{dict_key}' is not a dictionary."
                )));
            }
        }
        if let Some(target_rec) = self.objects.get_mut(&target_key) {
            target_rec.owner_handle = Some(dict_key);
        }
        Ok(())
    }

    /// Attaches a registered dictionary as the hard-owned extension dictionary of `owner_handle`.
    pub fn set_extension_dictionary(
        &mut self,
        owner_handle: &str,
        dictionary_handle: &str,
    ) -> Result<()> {
        let owner = normalize_handle(owner_handle);
        let dict = normalize_handle(dictionary_handle);
        if !self.objects.contains_key(&owner) {
            return Err(DxfError::InvalidValue(format!(
                "Owner '{owner}' is not registered in this database."
            )));
        }
        match self.objects.get(&dict).map(|r| &r.payload) {
            Some(DxfDatabaseObjectPayload::Dictionary(_)) => {}
            _ => {
                return Err(DxfError::InvalidValue(format!(
                    "Extension dictionary '{dict}' must be a registered DICTIONARY."
                )));
            }
        }
        if self.is_ancestor(&dict, &owner) {
            return Err(DxfError::InvalidValue(
                "Extension dictionary ownership cannot form a cycle.".to_string(),
            ));
        }
        if let Some(existing) = self.objects[&owner].extension_dictionary.as_ref() {
            if existing != &dict {
                return Err(DxfError::InvalidValue(
                    "An extension dictionary is already attached.".to_string(),
                ));
            }
        }
        if let Some(owner_rec) = self.objects.get_mut(&owner) {
            owner_rec.extension_dictionary = Some(dict.clone());
        }
        if let Some(dict_rec) = self.objects.get_mut(&dict) {
            dict_rec.owner_handle = Some(owner);
        }
        Ok(())
    }

    /// Resolves a named dictionary path starting from the root named object dictionary.
    pub fn resolve_path(&self, segments: &[&str]) -> Option<&DxfDatabaseRecord> {
        let mut current = self.root_handle.as_str();
        for seg in segments {
            let rec = self.objects.get(current)?;
            let entries = match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => &d.entries,
                DxfDatabaseObjectPayload::DictionaryWithDefault(d) => &d.dictionary.entries,
                _ => return None,
            };
            let entry = entries.iter().find(|e| e.name.eq_ignore_ascii_case(seg))?;
            current = entry.target_handle.as_str();
        }
        self.objects.get(current)
    }

    /// Returns `true` if `possible_ancestor` is equal to `item` or an owner ancestor of `item`.
    pub fn is_ancestor(&self, possible_ancestor: &str, item: &str) -> bool {
        let ancestor = normalize_handle(possible_ancestor);
        let mut cur = Some(normalize_handle(item));
        let mut seen = HashSet::new();
        while let Some(h) = cur {
            if !seen.insert(h.clone()) {
                return false;
            }
            if h == ancestor {
                return true;
            }
            cur = self.objects.get(&h).and_then(|r| r.owner_handle.clone());
        }
        false
    }

    /// Validates ownership, dictionary entries, extension dictionaries, reactors, and XRECORD handle references.
    ///
    /// Returns a deterministic list of diagnostic messages; an empty vector means valid.
    pub fn validate(&self, allow_unresolved_soft_entries: bool) -> Vec<String> {
        let mut errors = Vec::new();
        for (handle, rec) in &self.objects {
            if handle != &self.root_handle {
                match rec.owner_handle.as_deref() {
                    None => errors.push(format!("Object has no owner: {handle}")),
                    Some(owner) if !self.objects.contains_key(owner) => {
                        errors.push(format!("Owner is outside the database: {handle} -> {owner}"));
                    }
                    Some(owner) => {
                        if let Some(owner_rec) = self.objects.get(owner) {
                            let is_ext = owner_rec
                                .extension_dictionary
                                .as_deref()
                                .is_some_and(|e| e == handle);
                            if !is_ext {
                                if let DxfDatabaseObjectPayload::Dictionary(parent) =
                                    &owner_rec.payload
                                {
                                    if !parent
                                        .entries
                                        .iter()
                                        .any(|e| normalize_handle(&e.target_handle) == *handle)
                                    {
                                        errors.push(format!(
                                            "Owned object has no owning dictionary entry: {handle}"
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Ownership cycle detection.
            let mut ancestors = HashSet::new();
            let mut cur = Some(handle.as_str());
            while let Some(h) = cur {
                if !ancestors.insert(h) {
                    errors.push(format!("Ownership cycle: {handle}"));
                    break;
                }
                cur = self.objects.get(h).and_then(|r| r.owner_handle.as_deref());
            }

            // Extension dictionary consistency.
            if let Some(ref ext) = rec.extension_dictionary {
                match self.objects.get(ext) {
                    Some(ext_rec) if ext_rec.owner_handle.as_deref() == Some(handle.as_str()) => {}
                    _ => errors.push(format!("Invalid extension dictionary: {handle} -> {ext}")),
                }
            }

            // Persistent reactors.
            for reactor in &rec.persistent_reactors {
                if !self.is_registered(reactor) {
                    errors.push(format!("Unregistered persistent reactor: {handle} -> {reactor}"));
                }
            }

            // Type-specific reference checks.
            match &rec.payload {
                DxfDatabaseObjectPayload::Dictionary(dict) => {
                    self.validate_dictionary_entries(
                        handle,
                        dict,
                        allow_unresolved_soft_entries,
                        &mut errors,
                    );
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(dwd) => {
                    self.validate_dictionary_entries(
                        handle,
                        &dwd.dictionary,
                        allow_unresolved_soft_entries,
                        &mut errors,
                    );
                    if let Some(ref def_h) = dwd.default_entry_handle {
                        if !is_null_handle(def_h) && !self.is_registered(def_h) {
                            errors.push(format!("Unregistered dictionary default: {handle} -> {def_h}"));
                        }
                    }
                }
                DxfDatabaseObjectPayload::XRecord(xr) => {
                    for tag in &xr.entries {
                        if is_reference_tag(tag) {
                            let h = tag.value.as_str();
                            if !is_null_handle(h) && !self.is_registered(h) {
                                errors.push(format!(
                                    "Unresolved XRECORD reference {}: {}",
                                    tag.code, h
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        errors
    }

    fn validate_dictionary_entries(
        &self,
        dict_handle: &str,
        dict: &DxfDictionary,
        allow_unresolved_soft_entries: bool,
        errors: &mut Vec<String>,
    ) {
        for entry in &dict.entries {
            let target = normalize_handle(&entry.target_handle);
            match self.objects.get(&target) {
                None => {
                    if entry.hard_owner || dict.is_hard_owner {
                        errors.push(format!("Invalid unresolved hard dictionary target: {}", entry.name));
                    } else if !allow_unresolved_soft_entries {
                        errors.push(format!(
                            "Unresolved soft dictionary target: {} -> {}",
                            entry.name, target
                        ));
                    }
                }
                Some(target_rec) => {
                    if target_rec.owner_handle.as_deref() != Some(dict_handle) {
                        errors.push(format!("Dictionary ownership mismatch: {}", entry.name));
                    }
                }
            }
        }
    }

    /// Two-pass deep clone of an ownership subtree rooted at `source_handle`, registering the clone
    /// under `destination_dict_handle` with name `new_name` and remapping all internal handles and
    /// `XRECORD` references.
    pub fn clone_subtree(
        &mut self,
        source_handle: &str,
        destination_dict_handle: &str,
        new_name: impl Into<String>,
        external_map: &HashMap<String, String>,
    ) -> Result<String> {
        let source_key = normalize_handle(source_handle);
        let dest_key = normalize_handle(destination_dict_handle);
        let entry_name = new_name.into();

        if !self.objects.contains_key(&source_key) {
            return Err(DxfError::InvalidValue(format!(
                "Source handle '{source_key}' is not registered."
            )));
        }
        if !matches!(
            self.objects.get(&dest_key).map(|r| &r.payload),
            Some(DxfDatabaseObjectPayload::Dictionary(_))
        ) {
            return Err(DxfError::InvalidValue(format!(
                "Destination handle '{dest_key}' must be a registered DICTIONARY."
            )));
        }
        if dest_key == self.root_handle && Self::is_reserved_name(&entry_name) {
            return Err(DxfError::InvalidValue(format!(
                "Destination name '{entry_name}' is reserved in the root dictionary."
            )));
        }
        let errors = self.validate(true);
        if !errors.is_empty() {
            return Err(DxfError::InvalidValue(format!(
                "Cannot clone from invalid database: {}",
                errors.join("; ")
            )));
        }

        // Collect all owned records in subtree via BFS.
        let mut subtree_handles = Vec::new();
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(source_key.clone());
        visited.insert(source_key.clone());

        while let Some(h) = queue.pop_front() {
            subtree_handles.push(h.clone());
            for (cand_h, cand_rec) in &self.objects {
                if cand_rec.owner_handle.as_deref() == Some(h.as_str())
                    && visited.insert(cand_h.clone())
                {
                    queue.push_back(cand_h.clone());
                }
            }
        }

        // Pass 1: allocate fresh handles for every record in the subtree.
        let mut remap: HashMap<String, String> = HashMap::new();
        for old_h in &subtree_handles {
            let new_h = self.allocate_handle();
            remap.insert(old_h.clone(), new_h);
        }

        let resolve_handle = |h: &str| -> String {
            let norm = normalize_handle(h);
            if let Some(mapped) = remap.get(&norm) {
                return mapped.clone();
            }
            if let Some(ext) = external_map.get(&norm) {
                return normalize_handle(ext);
            }
            norm
        };

        // Pass 2: clone records and remap internal handles, dictionary entries, reactors, and XRECORD tags.
        let mut new_records = Vec::with_capacity(subtree_handles.len());
        for old_h in &subtree_handles {
            let mut rec = self.objects[old_h].clone();
            let new_h = remap[old_h].clone();
            rec.handle = new_h.clone();
            rec.owner_handle = if old_h == &source_key {
                Some(dest_key.clone())
            } else {
                rec.owner_handle.as_deref().map(&resolve_handle)
            };
            rec.extension_dictionary = rec.extension_dictionary.as_deref().map(&resolve_handle);
            rec.persistent_reactors = rec
                .persistent_reactors
                .iter()
                .map(|r| resolve_handle(r))
                .collect();

            match &mut rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    d.object.handle = Some(new_h.clone());
                    for entry in &mut d.entries {
                        entry.target_handle = resolve_handle(&entry.target_handle);
                    }
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(dwd) => {
                    dwd.dictionary.object.handle = Some(new_h.clone());
                    for entry in &mut dwd.dictionary.entries {
                        entry.target_handle = resolve_handle(&entry.target_handle);
                    }
                    if let Some(def) = dwd.default_entry_handle.as_mut() {
                        *def = resolve_handle(def);
                    }
                }
                DxfDatabaseObjectPayload::XRecord(xr) => {
                    for tag in &mut xr.entries {
                        if is_reference_tag(tag) && !is_null_handle(tag.value.as_str()) {
                            let remapped = resolve_handle(tag.value.as_str());
                            *tag = EntityDxfTag::new(tag.code, remapped);
                        }
                    }
                }
                _ => {}
            }
            new_records.push(rec);
        }

        let new_root = remap[&source_key].clone();
        for rec in new_records {
            self.objects.insert(rec.handle.clone(), rec);
        }
        self.add_dictionary_entry(&dest_key, entry_name, &new_root, true)?;
        Ok(new_root)
    }
}

fn normalize_handle(handle: &str) -> String {
    let trimmed = handle.trim();
    if let Ok(v) = u64::from_str_radix(trimmed, 16) {
        format!("{v:X}")
    } else {
        trimmed.to_ascii_uppercase()
    }
}

fn is_null_handle(handle: &str) -> bool {
    let trimmed = handle.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 16
        && u64::from_str_radix(trimmed, 16).is_ok_and(|v| v == 0)
}

fn is_reference_tag(tag: &EntityDxfTag) -> bool {
    matches!(
        DxfGroupCode::get_handle_kind(tag.code),
        DxfHandleKind::SoftPointer
            | DxfHandleKind::HardPointer
            | DxfHandleKind::SoftOwner
            | DxfHandleKind::HardOwner
    )
}
