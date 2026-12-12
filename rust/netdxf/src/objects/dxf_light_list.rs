use crate::dxf_object::DxfObject;

/// Single light reference entry in a [`DxfLightList`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DxfLightListEntry {
    pub light_handle: String,
    pub light_name: String,
}

impl DxfLightListEntry {
    pub fn new(light_handle: impl Into<String>, light_name: impl Into<String>) -> Self {
        Self {
            light_handle: light_handle.into(),
            light_name: light_name.into(),
        }
    }

    #[inline] pub fn light(&self) -> &str { &self.light_handle }
    #[inline] pub fn name(&self) -> &str {
        if self.light_name.is_empty() {
            &self.light_handle
        } else {
            &self.light_name
        }
    }
}

/// First-class DXF `LIGHTLIST` database object.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfLightList {
    pub object: DxfObject,
    pub version: i32,
    pub entries: Vec<DxfLightListEntry>,
}

impl Default for DxfLightList {
    fn default() -> Self {
        Self::new()
    }
}

impl DxfLightList {
    pub fn new() -> Self {
        Self {
            object: DxfObject::new("LIGHTLIST"),
            version: 1,
            entries: Vec::new(),
        }
    }

    #[inline]
    pub fn stored_version(&self) -> i32 {
        self.version
    }
}
