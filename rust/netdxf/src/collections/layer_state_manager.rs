use std::path::Path;

use indexmap::IndexMap;

use crate::collections::TableObjects;
use crate::error::{DxfError, Result};
use crate::io::DxfAtomicFile;
use crate::objects::{LayerPropertiesRestoreFlags, LayerState, LayerStateProperties};
use crate::tables::{Layer, Linetype, TableObject};

/// Diff entry describing a layer whose current properties diverge from a saved [`LayerState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerStateDiffEntry {
    pub layer_name: String,
    pub missing_in_drawing: bool,
    pub differences: Vec<&'static str>,
}

/// Manages the collection of named [`LayerState`] snapshots in a drawing.
///
/// Mirrors `netDxf.Collections.LayerStateManager`.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerStateManager {
    states: IndexMap<String, LayerState>,
    options: LayerPropertiesRestoreFlags,
}

impl Default for LayerStateManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LayerStateManager {
    /// Creates an empty `LayerStateManager` with [`LayerPropertiesRestoreFlags::ALL`].
    pub fn new() -> Self {
        Self {
            states: IndexMap::new(),
            options: LayerPropertiesRestoreFlags::ALL,
        }
    }

    /// Creates a manager pre-populated from a `TableObjects<LayerState>`.
    pub fn from_table(table: &TableObjects<LayerState>) -> Self {
        let mut manager = Self::new();
        for state in table.iter() {
            manager
                .states
                .insert(state.name().to_ascii_lowercase(), state.clone());
        }
        manager
    }

    /// Gets the active restore/update flags.
    pub fn options(&self) -> LayerPropertiesRestoreFlags {
        self.options
    }

    /// Sets the active restore/update flags.
    pub fn set_options(&mut self, options: LayerPropertiesRestoreFlags) {
        self.options = options;
    }

    /// Number of stored layer states.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Whether there are no stored layer states.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Checks whether a layer state with `name` exists (case-insensitive).
    pub fn contains(&self, name: &str) -> bool {
        self.states.contains_key(&name.to_ascii_lowercase())
    }

    /// Looks up a layer state by name (case-insensitive).
    pub fn get(&self, name: &str) -> Option<&LayerState> {
        self.states.get(&name.to_ascii_lowercase())
    }

    /// Mutably looks up a layer state by name (case-insensitive).
    pub fn get_mut(&mut self, name: &str) -> Option<&mut LayerState> {
        self.states.get_mut(&name.to_ascii_lowercase())
    }

    /// Lists all layer state names in insertion order.
    pub fn names(&self) -> Vec<&str> {
        self.states.values().map(|s| s.name()).collect()
    }

    /// Iterates over all stored layer states.
    pub fn iter(&self) -> impl Iterator<Item = &LayerState> {
        self.states.values()
    }

    /// Captures the current `layers` and `current_layer` into a new named [`LayerState`].
    pub fn add_new(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        layers: &TableObjects<Layer>,
        current_layer: &str,
    ) -> Result<&LayerState> {
        let name_str = name.into();
        let mut state = LayerState::new(name_str.clone())?;
        state.description = description.into();
        state.current_layer = current_layer.to_string();
        state.capture_from_layers(layers.iter());
        let key = name_str.to_ascii_lowercase();
        if !self.states.contains_key(&key) {
            self.states.insert(key.clone(), state);
        }
        Ok(&self.states[&key])
    }

    /// Registers a [`LayerState`], auto-creating missing layers in `layers` and falling back
    /// missing linetypes to `"Continuous"` (matching C# `LayerStateManager.Add`).
    pub fn add(
        &mut self,
        mut state: LayerState,
        layers: &mut TableObjects<Layer>,
        linetypes: &TableObjects<Linetype>,
    ) -> Result<&LayerState> {
        let key = state.name().to_ascii_lowercase();
        if self.states.contains_key(&key) {
            return Ok(&self.states[&key]);
        }
        for prop in state.properties.values_mut() {
            if !layers.contains(&prop.name) {
                if let Ok(new_layer) = Layer::new(&prop.name) {
                    layers.add(new_layer);
                }
            }
            if !linetypes.contains(&prop.linetype) {
                prop.linetype = Linetype::DEFAULT_NAME.to_string();
            }
        }
        self.states.insert(key.clone(), state);
        Ok(&self.states[&key])
    }

    /// Restores layer properties and current layer according to the named [`LayerState`] and active `options`.
    pub fn restore(
        &self,
        name: &str,
        layers: &mut TableObjects<Layer>,
        current_layer: &mut String,
    ) -> Result<()> {
        let state = self.get(name).ok_or_else(|| {
            DxfError::InvalidValue(format!("Invalid layer state name: '{name}'."))
        })?;
        *current_layer = state.current_layer.clone();
        for prop in state.properties.values() {
            if let Some(layer) = layers.get_mut(&prop.name) {
                prop.copy_to_with_flags(layer, self.options);
            } else {
                let mut layer = Layer::new(&prop.name)?;
                prop.copy_to_with_flags(&mut layer, self.options);
                layers.add(layer);
            }
        }
        Ok(())
    }

    /// Updates an existing [`LayerState`] from the current `layers` and `current_layer`, honoring `options`.
    pub fn update(
        &mut self,
        name: &str,
        layers: &TableObjects<Layer>,
        current_layer: &str,
    ) -> Result<()> {
        let options = self.options;
        let state = self.get_mut(name).ok_or_else(|| {
            DxfError::InvalidValue(format!("Invalid layer state name: '{name}'."))
        })?;
        state.current_layer = current_layer.to_string();
        for layer in layers.iter() {
            if let Some(existing) = state.properties.get_mut(layer.name()) {
                existing.copy_from_with_flags(layer, options);
            } else {
                state
                    .properties
                    .insert(layer.name().to_string(), LayerStateProperties::from(layer));
            }
        }
        Ok(())
    }

    /// Imports a `.las` text payload, optionally overwriting an existing state, and restores it.
    pub fn import_las_text(
        &mut self,
        las_text: &str,
        overwrite: bool,
        layers: &mut TableObjects<Layer>,
        linetypes: &TableObjects<Linetype>,
        current_layer: &mut String,
    ) -> Result<String> {
        let state = LayerState::from_las_text(las_text)?;
        let name = state.name().to_string();
        let key = name.to_ascii_lowercase();
        if self.states.contains_key(&key) {
            if overwrite {
                self.states.shift_remove(&key);
                self.add(state, layers, linetypes)?;
            }
        } else {
            self.add(state, layers, linetypes)?;
        }
        self.restore(&name, layers, current_layer)?;
        Ok(name)
    }

    /// Imports a `.las` file from disk, optionally overwriting an existing state, and restores it.
    pub fn import_las_file(
        &mut self,
        path: impl AsRef<Path>,
        overwrite: bool,
        layers: &mut TableObjects<Layer>,
        linetypes: &TableObjects<Linetype>,
        current_layer: &mut String,
    ) -> Result<String> {
        let state = LayerState::load(path)?;
        let name = state.name().to_string();
        let key = name.to_ascii_lowercase();
        if self.states.contains_key(&key) {
            if overwrite {
                self.states.shift_remove(&key);
                self.add(state, layers, linetypes)?;
            }
        } else {
            self.add(state, layers, linetypes)?;
        }
        self.restore(&name, layers, current_layer)?;
        Ok(name)
    }

    /// Exports a named layer state to AutoCAD `.las` text.
    pub fn export_las_text(&self, name: &str) -> Result<String> {
        let state = self.get(name).ok_or_else(|| {
            DxfError::InvalidValue(format!("Invalid layer state name: '{name}'."))
        })?;
        Ok(state.to_las_text())
    }

    /// Exports a named layer state to a `.las` file on disk.
    pub fn export_las_file(&self, path: impl AsRef<Path>, name: &str) -> Result<()> {
        let state = self.get(name).ok_or_else(|| {
            DxfError::InvalidValue(format!("Invalid layer state name: '{name}'."))
        })?;
        state.save(path)
    }

    /// Imports a `.las` file from disk, matching C# `LayerStateManager.Import`.
    pub fn import(
        &mut self,
        path: impl AsRef<Path>,
        overwrite: bool,
        layers: &mut TableObjects<Layer>,
        linetypes: &TableObjects<Linetype>,
        current_layer: &mut String,
    ) -> Result<String> {
        self.import_las_file(path, overwrite, layers, linetypes, current_layer)
    }

    /// Exports a named layer state to a `.las` file, matching C# `LayerStateManager.Export`.
    pub fn export(&self, path: impl AsRef<Path>, name: &str) -> Result<()> {
        self.export_las_file(path, name)
    }

    /// Atomically exports a named layer state to a `.las` file via temp-file rename, matching C# `LayerStateManager.ExportAtomic`.
    pub fn export_atomic(&self, path: impl AsRef<Path>, name: &str) -> Result<()> {
        let text = self.export_las_text(name)?;
        DxfAtomicFile::write_all(path, text.as_bytes())
    }

    /// Renames a stored layer state while preserving insertion bucket validity.
    pub fn rename_state(&mut self, old_name: &str, new_name: &str) -> Result<()> {
        let old_key = old_name.to_ascii_lowercase();
        let new_key = new_name.to_ascii_lowercase();
        if !self.states.contains_key(&old_key) {
            return Err(DxfError::InvalidValue(format!(
                "Layer state '{old_name}' does not exist."
            )));
        }
        if old_key != new_key && self.states.contains_key(&new_key) {
            return Err(DxfError::InvalidValue(format!(
                "There is already another layer state named '{new_name}'."
            )));
        }
        if let Some(mut state) = self.states.shift_remove(&old_key) {
            state.table.name = new_name.to_string();
            self.states.insert(new_key, state);
        }
        Ok(())
    }

    /// Propagates a layer rename across all stored layer states (updating both `current_layer` and property keys).
    pub fn propagate_layer_rename(&mut self, old_layer: &str, new_layer: &str) {
        for state in self.states.values_mut() {
            if state.current_layer.eq_ignore_ascii_case(old_layer) {
                state.current_layer = new_layer.to_string();
            }
            let matching_key = state
                .properties
                .keys()
                .find(|k| k.eq_ignore_ascii_case(old_layer))
                .cloned();
            if let Some(key) = matching_key {
                if let Some(mut prop) = state.properties.shift_remove(&key) {
                    prop.name = new_layer.to_string();
                    state.properties.insert(new_layer.to_string(), prop);
                }
            }
        }
    }

    /// Removes a layer state by name (returns `false` if absent or reserved).
    pub fn remove(&mut self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        if self.states.get(&key).is_some_and(|s| s.table.is_reserved) {
            return false;
        }
        self.states.shift_remove(&key).is_some()
    }

    /// Removes all non-reserved layer states.
    pub fn remove_all(&mut self) {
        self.states.retain(|_, s| s.table.is_reserved);
    }

    /// Compares a stored layer state against the live `layers` table and returns any differences.
    pub fn diff_with_layers(
        &self,
        name: &str,
        layers: &TableObjects<Layer>,
    ) -> Result<Vec<LayerStateDiffEntry>> {
        let state = self.get(name).ok_or_else(|| {
            DxfError::InvalidValue(format!("Invalid layer state name: '{name}'."))
        })?;
        let mut diffs = Vec::new();
        for prop in state.properties.values() {
            let Some(layer) = layers.get(&prop.name) else {
                diffs.push(LayerStateDiffEntry {
                    layer_name: prop.name.clone(),
                    missing_in_drawing: true,
                    differences: vec!["missing"],
                });
                continue;
            };
            let mut fields = Vec::new();
            if prop.is_visible != layer.is_visible {
                fields.push("is_visible");
            }
            if prop.is_frozen != layer.is_frozen {
                fields.push("is_frozen");
            }
            if prop.is_locked != layer.is_locked {
                fields.push("is_locked");
            }
            if prop.plot != layer.plot {
                fields.push("plot");
            }
            if prop.color != layer.color {
                fields.push("color");
            }
            if !prop.linetype.eq_ignore_ascii_case(&layer.linetype) {
                fields.push("linetype");
            }
            if prop.lineweight != layer.lineweight {
                fields.push("lineweight");
            }
            if prop.transparency != layer.transparency {
                fields.push("transparency");
            }
            if !fields.is_empty() {
                diffs.push(LayerStateDiffEntry {
                    layer_name: prop.name.clone(),
                    missing_in_drawing: false,
                    differences: fields,
                });
            }
        }
        Ok(diffs)
    }
}
