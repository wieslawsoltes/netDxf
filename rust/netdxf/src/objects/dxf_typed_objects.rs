use crate::dxf_object::DxfObject;
use crate::io::dxf_tag::DxfTag;

/// Represents a DXF `OBJECT_PTR` database object.
#[derive(Clone, Debug, PartialEq)]
pub struct DxfObjectPtr {
    pub object: DxfObject,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfObjectPtr {
    fn default() -> Self {
        Self::new()
    }
}

impl DxfObjectPtr {
    pub fn new() -> Self {
        Self {
            object: DxfObject::new("OBJECT_PTR"),
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `CELLSTYLEMAP` database object (`AcDbCellStyleMap`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfCellStyleMap {
    pub object: DxfObject,
    pub cell_style_count: i32,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfCellStyleMap {
    fn default() -> Self {
        Self::new()
    }
}

impl DxfCellStyleMap {
    pub fn new() -> Self {
        Self {
            object: DxfObject::new("CELLSTYLEMAP"),
            cell_style_count: 0,
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `TABLECONTENT` database object (`AcDbLinkedData` / `AcDbTableContent`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfTableContent {
    pub object: DxfObject,
    pub name: String,
    pub description: String,
    pub table_style_handle: Option<String>,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfTableContent {
    fn default() -> Self {
        Self::new("", "")
    }
}

impl DxfTableContent {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            object: DxfObject::new("TABLECONTENT"),
            name: name.into(),
            description: description.into(),
            table_style_handle: None,
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `TABLEGEOMETRY` database object (`AcDbTableGeometry`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfTableGeometry {
    pub object: DxfObject,
    pub num_rows: i32,
    pub num_columns: i32,
    pub num_cells: i32,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfTableGeometry {
    fn default() -> Self {
        Self::new(0, 0, 0)
    }
}

impl DxfTableGeometry {
    pub fn new(num_rows: i32, num_columns: i32, num_cells: i32) -> Self {
        Self {
            object: DxfObject::new("TABLEGEOMETRY"),
            num_rows,
            num_columns,
            num_cells,
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `FIELDLIST` database object (`AcDbIdSet` / `AcDbFieldList`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfFieldList {
    pub object: DxfObject,
    pub flags: i32,
    pub field_handles: Vec<String>,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfFieldList {
    fn default() -> Self {
        Self::new()
    }
}

impl DxfFieldList {
    pub fn new() -> Self {
        Self {
            object: DxfObject::new("FIELDLIST"),
            flags: 0,
            field_handles: Vec::new(),
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `SCALE` annotation scale database object (`AcDbScale`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfScale {
    pub object: DxfObject,
    pub flags: i16,
    pub name: String,
    pub paper_units: f64,
    pub drawing_units: f64,
    pub is_unit_scale: bool,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfScale {
    fn default() -> Self {
        Self::new("1:1", 1.0, 1.0)
    }
}

impl DxfScale {
    pub fn new(name: impl Into<String>, paper_units: f64, drawing_units: f64) -> Self {
        Self {
            object: DxfObject::new("SCALE"),
            flags: 0,
            name: name.into(),
            paper_units,
            drawing_units,
            is_unit_scale: false,
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `MATERIAL` database object (`AcDbMaterial`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfMaterial {
    pub object: DxfObject,
    pub name: String,
    pub description: String,
    pub ambient_color_method: Option<i16>,
    pub ambient_color_factor: Option<f64>,
    pub ambient_color_value: Option<i32>,
    pub diffuse_color_method: Option<i16>,
    pub diffuse_color_factor: Option<f64>,
    pub diffuse_color_value: Option<i32>,
    pub opacity_percent: Option<f64>,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfMaterial {
    fn default() -> Self {
        Self::new("")
    }
}

impl DxfMaterial {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            object: DxfObject::new("MATERIAL"),
            name: name.into(),
            description: String::new(),
            ambient_color_method: None,
            ambient_color_factor: None,
            ambient_color_value: None,
            diffuse_color_method: None,
            diffuse_color_factor: None,
            diffuse_color_value: None,
            opacity_percent: None,
            extra_tags: Vec::new(),
        }
    }
}

/// Represents a DXF `VISUALSTYLE` database object (`AcDbVisualStyle`).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfVisualStyle {
    pub object: DxfObject,
    pub description: String,
    pub style_type: i16,
    pub face_lighting_model: Option<i16>,
    pub face_lighting_quality: Option<i16>,
    pub face_color_mode: Option<i16>,
    pub face_opacity: Option<f64>,
    pub is_internal_only: bool,
    pub extra_tags: Vec<DxfTag>,
}

impl Default for DxfVisualStyle {
    fn default() -> Self {
        Self::new("")
    }
}

impl DxfVisualStyle {
    pub fn new(description: impl Into<String>) -> Self {
        Self {
            object: DxfObject::new("VISUALSTYLE"),
            description: description.into(),
            style_type: 0,
            face_lighting_model: None,
            face_lighting_quality: None,
            face_color_mode: None,
            face_opacity: None,
            is_internal_only: false,
            extra_tags: Vec::new(),
        }
    }
}
