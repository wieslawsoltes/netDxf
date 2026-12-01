use netdxf::entities::{Hatch, HatchBoundaryPath};

/// Plans associative boundary path updates on a `netdxf::entities::Hatch` (`SourceHatchSourcesPlan.cs`).
#[derive(Debug, Clone, PartialEq)]
pub struct SourceHatchSourcesPlan {
    pub boundary_paths: Vec<HatchBoundaryPath>,
    pub pattern_name: Option<String>,
    pub associative: Option<bool>,
}

impl SourceHatchSourcesPlan {
    pub fn from_hatch(hatch: &Hatch) -> Self {
        Self {
            boundary_paths: hatch.boundary_paths.clone(),
            pattern_name: Some(hatch.pattern.name.clone()),
            associative: Some(hatch.associative),
        }
    }

    pub fn apply(&self, hatch: &mut Hatch) {
        if !self.boundary_paths.is_empty() {
            hatch.boundary_paths = self.boundary_paths.clone();
        }
        if let Some(ref name) = self.pattern_name {
            hatch.pattern.name = name.clone();
        }
        if let Some(assoc) = self.associative {
            hatch.associative = assoc;
        }
    }
}
