use serde::{Deserialize, Serialize};

/// Controls whether write-back against `netdxf::DxfDocument` performs eager validation
/// (`ShadowSourceValidationMode.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShadowSourceValidationMode {
    #[default]
    Strict,
    Permissive,
    EditedProperties,
    FullGraph,
}
