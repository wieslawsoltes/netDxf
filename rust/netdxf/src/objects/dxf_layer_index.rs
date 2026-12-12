use crate::dxf_object::DxfObject;

/// Represents a DXF `LAYER_INDEX` object (`netDxf.Objects.DxfLayerIndex`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfLayerIndex {
    pub object: DxfObject,
    pub timestamp: f64,
    pub entries: Vec<(String, i32)>,
}

impl Default for DxfLayerIndex {
    fn default() -> Self {
        Self {
            object: DxfObject::new("LAYER_INDEX"),
            timestamp: 0.0,
            entries: Vec::new(),
        }
    }
}

impl DxfLayerIndex {
    pub fn set_entries(&mut self, entries: Vec<(String, i32)>) {
        self.entries = entries;
    }
}

/// Represents a DXF `LAYER_FILTER` object (`netDxf.Objects.DxfLayerFilter`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfLayerFilter {
    pub object: DxfObject,
    pub layer_names: Vec<String>,
    pub extra_tags: Vec<crate::io::dxf_tag::DxfTag>,
}

impl Default for DxfLayerFilter {
    fn default() -> Self {
        Self {
            object: DxfObject::new("LAYER_FILTER"),
            layer_names: Vec::new(),
            extra_tags: Vec::new(),
        }
    }
}

/// Single layer entry inside a [`DxfLayerIndex`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DxfLayerIndexEntry {
    pub layer_name: String,
    pub id_buffer_handle: String,
    pub entity_count: i32,
}

impl DxfLayerIndexEntry {
    #[inline] pub fn buffer(&self) -> &str { &self.id_buffer_handle }
    #[inline] pub fn count(&self) -> i32 { self.entity_count }
}
