use std::collections::{HashMap, HashSet, VecDeque};

use indexmap::IndexMap;

use crate::entities::DxfTag as EntityDxfTag;
use crate::error::{DxfError, Result};
use crate::io::{DxfGroupCode, DxfHandleKind};
use crate::objects::{
    DxfCellStyleMap, DxfDataTable, DxfDictionary, DxfDictionaryEntry, DxfDictionaryVariable,
    DxfDictionaryWithDefault, DxfFieldList, DxfFieldResult, DxfGeoData, DxfIdBuffer,
    DxfLayerFilter, DxfLayerIndex, DxfLightList, DxfMLeaderStyle, DxfMaterial, DxfObjectPtr,
    DxfOpaqueObject, DxfPlaceholder, DxfPlotSettingsObject, DxfScale, DxfSectionSettings,
    DxfSortentsTable, DxfSpatialFilter, DxfSpatialIndex, DxfStandardFieldEvaluator,
    DxfStoredDimAssoc, DxfStoredField, DxfStoredSectionManager, DxfStoredSunStudy, DxfSun,
    DxfTableContent, DxfTableGeometry, DxfTableStyle, DxfVbaProject, DxfVisualStyle,
    DxfWipeoutVariables, DxfXRecord,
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
    LayerFilter(DxfLayerFilter),
    ObjectPtr(DxfObjectPtr),
    CellStyleMap(DxfCellStyleMap),
    TableContent(DxfTableContent),
    TableGeometry(DxfTableGeometry),
    FieldList(DxfFieldList),
    Scale(DxfScale),
    Material(DxfMaterial),
    VisualStyle(DxfVisualStyle),
    LightList(DxfLightList),
    PlotSettings(DxfPlotSettingsObject),
    SectionSettings(DxfSectionSettings),
    SectionManager(DxfStoredSectionManager),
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
            Self::LayerFilter(_) => "LAYER_FILTER",
            Self::ObjectPtr(_) => "OBJECT_PTR",
            Self::CellStyleMap(_) => "CELLSTYLEMAP",
            Self::TableContent(_) => "TABLECONTENT",
            Self::TableGeometry(_) => "TABLEGEOMETRY",
            Self::FieldList(_) => "FIELDLIST",
            Self::Scale(_) => "SCALE",
            Self::Material(_) => "MATERIAL",
            Self::VisualStyle(_) => "VISUALSTYLE",
            Self::LightList(_) => "LIGHTLIST",
            Self::PlotSettings(_) => "PLOTSETTINGS",
            Self::SectionSettings(_) => "SECTIONSETTINGS",
            Self::SectionManager(_) => "SECTIONMANAGER",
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

    /// Returns a reference to the underlying [`crate::dxf_object::DxfObject`] metadata.
    pub fn dxf_object(&self) -> &crate::dxf_object::DxfObject {
        match self {
            Self::Dictionary(v) => &v.object,
            Self::DictionaryWithDefault(v) => &v.dictionary.object,
            Self::DictionaryVariable(v) => &v.object,
            Self::XRecord(v) => &v.object,
            Self::IdBuffer(v) => &v.object,
            Self::Placeholder(v) => &v.object,
            Self::SortentsTable(v) => &v.object,
            Self::SpatialFilter(v) => &v.object,
            Self::SpatialIndex(v) => &v.object,
            Self::LayerIndex(v) => &v.object,
            Self::LayerFilter(v) => &v.object,
            Self::ObjectPtr(v) => &v.object,
            Self::CellStyleMap(v) => &v.object,
            Self::TableContent(v) => &v.object,
            Self::TableGeometry(v) => &v.object,
            Self::FieldList(v) => &v.object,
            Self::Scale(v) => &v.object,
            Self::Material(v) => &v.object,
            Self::VisualStyle(v) => &v.object,
            Self::LightList(v) => &v.object,
            Self::PlotSettings(v) => &v.object,
            Self::SectionSettings(v) => &v.object,
            Self::SectionManager(v) => &v.object,
            Self::DataTable(v) => &v.object,
            Self::VbaProject(v) => &v.object,
            Self::WipeoutVariables(v) => &v.object,
            Self::TableStyle(v) => &v.table.object,
            Self::MLeaderStyle(v) => &v.table.object,
            Self::GeoData(v) => &v.object,
            Self::Sun(v) => &v.object,
            Self::SunStudy(v) => &v.object,
            Self::Field(v) => &v.object,
            Self::DimAssoc(v) => &v.object,
            Self::Opaque(v) => &v.object,
        }
    }

    /// Returns a mutable reference to the underlying [`crate::dxf_object::DxfObject`] metadata.
    pub fn dxf_object_mut(&mut self) -> &mut crate::dxf_object::DxfObject {
        match self {
            Self::Dictionary(v) => &mut v.object,
            Self::DictionaryWithDefault(v) => &mut v.dictionary.object,
            Self::DictionaryVariable(v) => &mut v.object,
            Self::XRecord(v) => &mut v.object,
            Self::IdBuffer(v) => &mut v.object,
            Self::Placeholder(v) => &mut v.object,
            Self::SortentsTable(v) => &mut v.object,
            Self::SpatialFilter(v) => &mut v.object,
            Self::SpatialIndex(v) => &mut v.object,
            Self::LayerIndex(v) => &mut v.object,
            Self::LayerFilter(v) => &mut v.object,
            Self::ObjectPtr(v) => &mut v.object,
            Self::CellStyleMap(v) => &mut v.object,
            Self::TableContent(v) => &mut v.object,
            Self::TableGeometry(v) => &mut v.object,
            Self::FieldList(v) => &mut v.object,
            Self::Scale(v) => &mut v.object,
            Self::Material(v) => &mut v.object,
            Self::VisualStyle(v) => &mut v.object,
            Self::LightList(v) => &mut v.object,
            Self::PlotSettings(v) => &mut v.object,
            Self::SectionSettings(v) => &mut v.object,
            Self::SectionManager(v) => &mut v.object,
            Self::DataTable(v) => &mut v.object,
            Self::VbaProject(v) => &mut v.object,
            Self::WipeoutVariables(v) => &mut v.object,
            Self::TableStyle(v) => &mut v.table.object,
            Self::MLeaderStyle(v) => &mut v.table.object,
            Self::GeoData(v) => &mut v.object,
            Self::Sun(v) => &mut v.object,
            Self::SunStudy(v) => &mut v.object,
            Self::Field(v) => &mut v.object,
            Self::DimAssoc(v) => &mut v.object,
            Self::Opaque(v) => &mut v.object,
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
    document_name: String,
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
    /// Safety bounds for recursive field tree evaluation (matching C# `DxfObjectDatabase`).
    pub const MAXIMUM_FIELD_EVALUATION_DEPTH: usize = 64;
    pub const MAXIMUM_FIELD_RESULT_COUNT: usize = 10_000;
    pub const MAXIMUM_FIELD_RESULT_CHARACTERS: usize = 1_048_576;
    pub const MAXIMUM_FIELD_RESULT_BYTES: usize = 16 * 1024 * 1024;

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
            document_name: String::new(),
            root_handle,
            next_handle: 0x100,
            objects,
        }
    }

    /// Name/identifier of the document owning this object database.
    pub fn document(&self) -> &str {
        &self.document_name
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

    /// Updates the root named object dictionary handle when a loaded DXF uses a non-default
    /// root handle (e.g. a `DICTIONARY` whose `330` owner is `"0"`).
    /// When `remove_previous_if_empty` is `true`, removes the previous default root record if it
    /// is still an empty unowned dictionary placeholder.
    pub fn set_root_handle(&mut self, handle: &str, remove_previous_if_empty: bool) {
        let norm = normalize_handle(handle);
        if norm.is_empty() || is_null_handle(&norm) || norm == self.root_handle {
            return;
        }
        if !matches!(
            self.objects.get(&norm).map(|r| &r.payload),
            Some(DxfDatabaseObjectPayload::Dictionary(_))
        ) {
            return;
        }
        let prev = std::mem::replace(&mut self.root_handle, norm);
        if remove_previous_if_empty {
            let can_remove = self.objects.get(&prev).is_some_and(|r| {
                r.owner_handle.is_none()
                    && match &r.payload {
                        DxfDatabaseObjectPayload::Dictionary(d) => d.entries.is_empty(),
                        _ => false,
                    }
            });
            if can_remove {
                self.objects.shift_remove(&prev);
            }
        }
    }

    /// Looks up a named entry directly inside the root named object dictionary, returning its target handle.
    pub fn root_entry_handle(&self, name: &str) -> Option<&str> {
        let rec = self.objects.get(&self.root_handle)?;
        let entries = match &rec.payload {
            DxfDatabaseObjectPayload::Dictionary(d) => &d.entries,
            DxfDatabaseObjectPayload::DictionaryWithDefault(d) => &d.dictionary.entries,
            _ => return None,
        };
        entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .map(|e| e.target_handle.as_str())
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

    /// Inserts or replaces a database record loaded from a DXF stream without requiring
    /// its owner handle to already be registered (since DXF `OBJECTS` records may appear
    /// before their owning dictionary).
    pub(crate) fn upsert_loaded(&mut self, mut record: DxfDatabaseRecord) -> String {
        let handle = normalize_handle(&record.handle);
        let handle = if handle.is_empty() || is_null_handle(&handle) {
            self.allocate_handle()
        } else {
            if let Ok(num) = u64::from_str_radix(&handle, 16) {
                if num >= self.next_handle {
                    self.next_handle = num.saturating_add(1);
                }
            }
            handle
        };
        record.handle = handle.clone();
        record.owner_handle = record
            .owner_handle
            .take()
            .map(|h| normalize_handle(&h))
            .filter(|h| !h.is_empty() && !is_null_handle(h));
        record.extension_dictionary = record
            .extension_dictionary
            .take()
            .map(|h| normalize_handle(&h))
            .filter(|h| !h.is_empty() && !is_null_handle(h));
        record.persistent_reactors = record
            .persistent_reactors
            .into_iter()
            .map(|h| normalize_handle(&h))
            .filter(|h| !h.is_empty() && !is_null_handle(h))
            .collect();
        self.objects.insert(handle.clone(), record);
        handle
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
                rec.owner_handle.as_deref().map(resolve_handle)
            };
            rec.extension_dictionary = rec.extension_dictionary.as_deref().map(resolve_handle);
            rec.persistent_reactors = rec
                .persistent_reactors
                .iter()
                .map(|r| resolve_handle(r))
                .collect();

            {
                let obj = rec.payload.dxf_object_mut();
                obj.handle = Some(new_h.clone());
                obj.owner_handle = rec.owner_handle.clone();
                obj.extension_dictionary_handle = rec.extension_dictionary.clone();
                obj.persistent_reactors = rec.persistent_reactors.clone();
            }

            match &mut rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    for entry in &mut d.entries {
                        entry.target_handle = resolve_handle(&entry.target_handle);
                    }
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(dwd) => {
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
                DxfDatabaseObjectPayload::TableContent(tc) => {
                    if let Some(style_h) = tc.table_style_handle.as_mut() {
                        if !is_null_handle(style_h) {
                            *style_h = resolve_handle(style_h);
                        }
                    }
                }
                DxfDatabaseObjectPayload::FieldList(fl) => {
                    for fh in &mut fl.field_handles {
                        if !is_null_handle(fh) {
                            *fh = resolve_handle(fh);
                        }
                    }
                }
                DxfDatabaseObjectPayload::IdBuffer(buf) => {
                    for h in &mut buf.object_handles {
                        if !is_null_handle(h) {
                            *h = resolve_handle(h);
                        }
                    }
                }
                DxfDatabaseObjectPayload::Field(field) => {
                    for ch in &mut field.child_handles {
                        if !is_null_handle(ch) {
                            *ch = resolve_handle(ch);
                        }
                    }
                    for oid in &mut field.object_ids {
                        if !is_null_handle(oid) {
                            *oid = resolve_handle(oid);
                        }
                    }
                }
                DxfDatabaseObjectPayload::Opaque(opaque) => {
                    let mut replaced_handle = false;
                    let mut replaced_owner = false;
                    let mut in_group_102 = false;
                    let mut saw_subclass = false;
                    for tag in &mut opaque.tags {
                        if tag.code == 102 {
                            let s = tag.value.as_str();
                            if s.starts_with('{') {
                                in_group_102 = true;
                            } else if s == "}" {
                                in_group_102 = false;
                            }
                            continue;
                        }
                        if tag.code == 100 {
                            saw_subclass = true;
                            continue;
                        }
                        if tag.code == 5 && !replaced_handle && !saw_subclass {
                            tag.value = crate::io::CodeValue::String(new_h.clone());
                            replaced_handle = true;
                        } else if tag.code == 330
                            && !replaced_owner
                            && !in_group_102
                            && !saw_subclass
                        {
                            if let Some(ref own) = rec.owner_handle {
                                tag.value = crate::io::CodeValue::String(own.clone());
                            }
                            replaced_owner = true;
                        } else if matches!(
                            DxfGroupCode::get_handle_kind(tag.code),
                            DxfHandleKind::SoftPointer
                                | DxfHandleKind::HardPointer
                                | DxfHandleKind::SoftOwner
                                | DxfHandleKind::HardOwner
                                | DxfHandleKind::XData
                        ) {
                            let s = tag.value.as_str();
                            if !s.is_empty() && !is_null_handle(s) {
                                let norm = normalize_handle(s);
                                if remap.contains_key(&norm) || external_map.contains_key(&norm) {
                                    tag.value = crate::io::CodeValue::String(resolve_handle(s));
                                }
                            }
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

    /// Clones a registered dictionary subtree into `destination_dict_handle` under `name`.
    pub fn clone_object(
        &mut self,
        source_handle: &str,
        destination_dict_handle: &str,
        name: impl Into<String>,
        external_map: &HashMap<String, String>,
    ) -> Result<String> {
        self.clone_subtree(source_handle, destination_dict_handle, name, external_map)
    }

    /// Clones an extension dictionary subtree and attaches it to `destination_owner_handle`.
    pub fn clone_extension_dictionary(
        &mut self,
        source_dict_handle: &str,
        destination_owner_handle: &str,
        external_map: &HashMap<String, String>,
    ) -> Result<String> {
        let temp_name = format!("__EXT_CLONE_{}", self.next_handle);
        let root = self.root_handle.clone();
        let cloned = self.clone_subtree(source_dict_handle, &root, &temp_name, external_map)?;
        // Detach temporary root entry and attach as extension dictionary
        if let DxfDatabaseObjectPayload::Dictionary(d) =
            &mut self.objects.get_mut(&root).expect("root").payload
        {
            d.entries.retain(|e| e.name != temp_name);
        }
        self.set_extension_dictionary(destination_owner_handle, &cloned)?;
        Ok(cloned)
    }

    /// Erases `handle` and all transitively owned descendants from the database.
    pub fn erase_owned_tree(&mut self, handle: &str) -> Result<usize> {
        let key = normalize_handle(handle);
        if key == self.root_handle {
            return Err(DxfError::InvalidValue(
                "The root named object dictionary cannot be erased.".to_string(),
            ));
        }
        let mut to_remove = Vec::new();
        let mut queue = VecDeque::new();
        let mut seen = HashSet::new();
        if self.objects.contains_key(&key) {
            queue.push_back(key.clone());
            seen.insert(key.clone());
        }
        while let Some(h) = queue.pop_front() {
            to_remove.push(h.clone());
            for (cand_h, rec) in &self.objects {
                if rec.owner_handle.as_deref() == Some(h.as_str()) && seen.insert(cand_h.clone()) {
                    queue.push_back(cand_h.clone());
                }
            }
        }
        // Detach from any owning dictionary entries or extension dictionary slots
        for rec in self.objects.values_mut() {
            if rec
                .extension_dictionary
                .as_ref()
                .is_some_and(|e| seen.contains(e))
            {
                rec.extension_dictionary = None;
            }
            match &mut rec.payload {
                DxfDatabaseObjectPayload::Dictionary(d) => {
                    d.entries
                        .retain(|e| !seen.contains(&normalize_handle(&e.target_handle)));
                }
                DxfDatabaseObjectPayload::DictionaryWithDefault(dwd) => {
                    dwd.dictionary
                        .entries
                        .retain(|e| !seen.contains(&normalize_handle(&e.target_handle)));
                }
                _ => {}
            }
        }
        let count = to_remove.len();
        for h in to_remove {
            self.objects.shift_remove(&h);
        }
        Ok(count)
    }

    fn ensure_root_subdictionary(&mut self, name: &str) -> Result<String> {
        if let Some(existing) = self.resolve_path(&[name]) {
            return Ok(existing.handle.clone());
        }
        let root = self.root_handle.clone();
        let dict_h = self.register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&root),
            None,
        )?;
        self.add_dictionary_entry(&root, name, &dict_h, true)?;
        Ok(dict_h)
    }

    /// Registers an `MLEADERSTYLE` inside `ACAD_MLEADERSTYLE`.
    pub fn add_mleader_style(
        &mut self,
        name: impl Into<String>,
        style: DxfMLeaderStyle,
    ) -> Result<String> {
        let dict = self.ensure_root_subdictionary("ACAD_MLEADERSTYLE")?;
        let h = self.register(
            DxfDatabaseObjectPayload::MLeaderStyle(style),
            Some(&dict),
            None,
        )?;
        self.add_dictionary_entry(&dict, name, &h, true)?;
        Ok(h)
    }

    /// Registers a `PLOTSETTINGS` object inside `ACAD_PLOTSETTINGS`.
    pub fn add_plot_settings(
        &mut self,
        name: impl Into<String>,
        settings: DxfPlotSettingsObject,
    ) -> Result<String> {
        let dict = self.ensure_root_subdictionary("ACAD_PLOTSETTINGS")?;
        let h = self.register(
            DxfDatabaseObjectPayload::PlotSettings(settings),
            Some(&dict),
            None,
        )?;
        self.add_dictionary_entry(&dict, name, &h, true)?;
        Ok(h)
    }

    /// Creates and attaches a `SORTENTSTABLE` under `owner_handle`'s extension dictionary (`ACAD_SORTENTS`).
    pub fn create_sortents_table(
        &mut self,
        owner_handle: &str,
        table: DxfSortentsTable,
    ) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let h = self.register(
            DxfDatabaseObjectPayload::SortentsTable(table),
            Some(&ext),
            None,
        )?;
        self.add_dictionary_entry(&ext, "ACAD_SORTENTS", &h, true)?;
        Ok(h)
    }

    /// Creates a `CELLSTYLEMAP` dictionary under `owner_handle`.
    pub fn create_cell_style_map(&mut self, owner_handle: &str) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let h = self.register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&ext),
            None,
        )?;
        self.add_dictionary_entry(&ext, "ACAD_CELLSTYLEMAP", &h, true)?;
        Ok(h)
    }

    /// Creates and registers a `SECTIONMANAGER` under `ACAD_SECTIONVIEWSTYLE` / `ACAD_SECTION_MANAGER`.
    pub fn create_section_manager(&mut self, manager: DxfStoredSectionManager) -> Result<String> {
        let root = self.root_handle.clone();
        let h = self.register(
            DxfDatabaseObjectPayload::SectionManager(manager),
            Some(&root),
            None,
        )?;
        self.add_dictionary_entry(&root, "ACAD_SECTION_MANAGER", &h, true)?;
        Ok(h)
    }

    /// Erases the registered `SECTIONMANAGER` subtree, if present.
    pub fn erase_section_manager(&mut self) -> Result<bool> {
        let Some(h) = self
            .resolve_path(&["ACAD_SECTION_MANAGER"])
            .map(|r| r.handle.clone())
        else {
            return Ok(false);
        };
        self.erase_owned_tree(&h)?;
        Ok(true)
    }

    /// Attaches a `SECTIONSETTINGS` object to `owner_handle`'s extension dictionary.
    pub fn set_section_settings(
        &mut self,
        owner_handle: &str,
        settings: DxfSectionSettings,
    ) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let h = self.register(
            DxfDatabaseObjectPayload::SectionSettings(settings),
            Some(&ext),
            None,
        )?;
        self.add_dictionary_entry(&ext, "ACAD_SECTIONSETTINGS", &h, true)?;
        Ok(h)
    }

    /// Clones a registered section settings/manager object into `destination_dict_handle`.
    pub fn clone_section(
        &mut self,
        source_handle: &str,
        destination_dict_handle: &str,
        name: impl Into<String>,
        external_map: &HashMap<String, String>,
    ) -> Result<String> {
        self.clone_subtree(source_handle, destination_dict_handle, name, external_map)
    }

    /// Erases a registered section object subtree.
    pub fn erase_section(&mut self, section_handle: &str) -> Result<usize> {
        self.erase_owned_tree(section_handle)
    }

    /// Attaches a `SPATIAL_FILTER` to `owner_handle`'s extension dictionary (`ACAD_FILTER/SPATIAL`).
    pub fn set_spatial_filter(
        &mut self,
        owner_handle: &str,
        filter: DxfSpatialFilter,
    ) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let filter_dict = self.register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&ext),
            None,
        )?;
        self.add_dictionary_entry(&ext, "ACAD_FILTER", &filter_dict, true)?;
        let h = self.register(
            DxfDatabaseObjectPayload::SpatialFilter(filter),
            Some(&filter_dict),
            None,
        )?;
        self.add_dictionary_entry(&filter_dict, "SPATIAL", &h, true)?;
        Ok(h)
    }

    /// Registers a `SUN` object under `owner_handle`'s extension dictionary (`ACAD_SUN`).
    pub fn set_sun(&mut self, owner_handle: &str, sun: DxfSun) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let h = self.register(DxfDatabaseObjectPayload::Sun(sun), Some(&ext), None)?;
        self.add_dictionary_entry(&ext, "ACAD_SUN", &h, true)?;
        Ok(h)
    }

    /// Clones a registered `SUN` object and attaches it to `destination_owner_handle`.
    pub fn clone_sun(
        &mut self,
        source_sun_handle: &str,
        destination_owner_handle: &str,
    ) -> Result<String> {
        let sun = match self
            .get(source_sun_handle)
            .map(|r| &r.payload)
        {
            Some(DxfDatabaseObjectPayload::Sun(s)) => s.clone(),
            _ => {
                return Err(DxfError::InvalidValue(format!(
                    "Handle '{source_sun_handle}' is not a registered SUN object."
                )));
            }
        };
        self.set_sun(destination_owner_handle, sun)
    }

    /// Returns the registered `GEODATA` object, if any.
    pub fn get_geo_data(&self) -> Option<&DxfGeoData> {
        self.objects.values().find_map(|r| match &r.payload {
            DxfDatabaseObjectPayload::GeoData(g) => Some(g),
            _ => None,
        })
    }

    /// Registers a `GEODATA` object under `owner_handle`'s extension dictionary (`ACAD_GEOGRAPHICDATA`).
    pub fn set_geo_data(&mut self, owner_handle: &str, geo: DxfGeoData) -> Result<String> {
        let ext = self.ensure_extension_dictionary_for(owner_handle)?;
        let h = self.register(DxfDatabaseObjectPayload::GeoData(geo), Some(&ext), None)?;
        self.add_dictionary_entry(&ext, "ACAD_GEOGRAPHICDATA", &h, true)?;
        Ok(h)
    }

    /// Returns the registered `WIPEOUTVARIABLES` object under `ACAD_WIPEOUT_VARS`, if any.
    pub fn get_wipeout_variables(&self) -> Option<&DxfWipeoutVariables> {
        self.resolve_path(&["ACAD_WIPEOUT_VARS"])
            .and_then(|r| match &r.payload {
                DxfDatabaseObjectPayload::WipeoutVariables(w) => Some(w),
                _ => None,
            })
    }

    /// Registers or replaces `WIPEOUTVARIABLES` under root entry `ACAD_WIPEOUT_VARS`.
    pub fn set_wipeout_variables(&mut self, vars: DxfWipeoutVariables) -> Result<String> {
        if let Some(existing_h) = self
            .resolve_path(&["ACAD_WIPEOUT_VARS"])
            .map(|r| r.handle.clone())
        {
            if let Some(rec) = self.objects.get_mut(&existing_h) {
                rec.payload = DxfDatabaseObjectPayload::WipeoutVariables(vars);
            }
            return Ok(existing_h);
        }
        let root = self.root_handle.clone();
        let h = self.register(
            DxfDatabaseObjectPayload::WipeoutVariables(vars),
            Some(&root),
            None,
        )?;
        self.add_dictionary_entry(&root, "ACAD_WIPEOUT_VARS", &h, true)?;
        Ok(h)
    }

    /// Evaluates a single registered `FIELD` record using [`DxfStandardFieldEvaluator`].
    pub fn evaluate_field_tree(&self, field_handle: &str) -> Result<DxfFieldResult> {
        let rec = self.get(field_handle).ok_or_else(|| {
            DxfError::InvalidValue(format!("Field handle '{field_handle}' is not registered."))
        })?;
        let DxfDatabaseObjectPayload::Field(field) = &rec.payload else {
            return Err(DxfError::InvalidValue(format!(
                "Handle '{field_handle}' is not a FIELD object."
            )));
        };
        let evaluator = DxfStandardFieldEvaluator::default();
        evaluator.evaluate(&field.field_code)
    }

    /// Evaluates all registered `FIELD` records in the database up to [`Self::MAXIMUM_FIELD_RESULT_COUNT`].
    pub fn evaluate_field_trees(&self) -> Vec<(String, DxfFieldResult)> {
        let mut results = Vec::new();
        for (handle, rec) in &self.objects {
            if results.len() >= Self::MAXIMUM_FIELD_RESULT_COUNT {
                break;
            }
            if matches!(rec.payload, DxfDatabaseObjectPayload::Field(_)) {
                if let Ok(res) = self.evaluate_field_tree(handle) {
                    results.push((handle.clone(), res));
                }
            }
        }
        results
    }

    /// Applies precomputed `(field_handle, DxfFieldResult)` evaluations back onto stored `FIELD` records.
    pub fn apply_field_results(&mut self, results: &[(String, DxfFieldResult)]) -> usize {
        let mut updated = 0usize;
        for (handle, result) in results {
            let key = normalize_handle(handle);
            if let Some(rec) = self.objects.get_mut(&key) {
                if let DxfDatabaseObjectPayload::Field(field) = &mut rec.payload {
                    field.evaluation_status = result.status();
                    field.evaluated_text = result.formatted_text();
                    field.value = result.value();
                    updated += 1;
                }
            }
        }
        updated
    }

    /// Applies evaluated field results and updates text-host field entries.
    pub fn apply_field_results_and_update_text_hosts(
        &mut self,
        results: &[(String, DxfFieldResult)],
    ) -> usize {
        self.apply_field_results(results)
    }

    /// Evaluates all stored field trees and writes their updated display strings back into the database.
    pub fn evaluate_field_trees_and_update_text_hosts(&mut self) -> usize {
        let results = self.evaluate_field_trees();
        self.apply_field_results_and_update_text_hosts(&results)
    }

    fn ensure_extension_dictionary_for(&mut self, owner_handle: &str) -> Result<String> {
        let owner = normalize_handle(owner_handle);
        if let Some(existing) = self
            .objects
            .get(&owner)
            .and_then(|r| r.extension_dictionary.clone())
        {
            return Ok(existing);
        }
        let dict_h = self.register(
            DxfDatabaseObjectPayload::Dictionary(DxfDictionary::new()),
            Some(&owner),
            None,
        )?;
        self.set_extension_dictionary(&owner, &dict_h)?;
        Ok(dict_h)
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
