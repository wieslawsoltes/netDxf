use crate::entities::entity_object::EntityCommon;
use crate::entities::entity_type::EntityType;

/// Raw DXF `(group_code, value)` tag for opaque/round-tripped entities.
#[derive(Clone, Debug, PartialEq)]
pub struct DxfTag {
    pub code: i16,
    pub value: String,
}

impl DxfTag {
    pub fn new(code: i16, value: impl Into<String>) -> Self {
        Self {
            code,
            value: value.into(),
        }
    }
}

/// Preserves unsupported or custom DXF entities losslessly across read/write round trips.
#[derive(Clone, Debug, PartialEq)]
pub struct DxfOpaqueEntity {
    pub common: EntityCommon,
    pub entity_name: String,
    pub raw_tags: Vec<DxfTag>,
    pub source_version: Option<crate::header::DxfVersion>,
}

impl DxfOpaqueEntity {
    pub fn new(entity_name: impl Into<String>, raw_tags: Vec<DxfTag>) -> Self {
        let name = entity_name.into();
        let mut common = EntityCommon::new(EntityType::Opaque, "");
        common.object.code_name = name.clone();
        Self {
            common,
            entity_name: name,
            raw_tags,
            source_version: None,
        }
    }

    pub fn normal(&self) -> crate::vector3::Vector3 {
        self.common.normal
    }

    pub fn source_handle(&self) -> Option<&str> {
        self.common.object.handle.as_deref()
    }

    pub fn source_tags(&self) -> &[DxfTag] {
        &self.raw_tags
    }

    pub fn references(&self) -> Vec<&str> {
        self.raw_tags
            .iter()
            .filter(|t| matches!(t.code, 330..=369 | 390..=399 | 480..=481))
            .map(|t| t.value.as_str())
            .collect()
    }

    pub fn transform_by(
        &mut self,
        transformation: crate::matrix3::Matrix3,
        translation: crate::vector3::Vector3,
    ) {
        let new_normal = crate::vector3::Vector3::normalize(transformation * self.common.normal);
        if !crate::vector3::Vector3::is_nan(new_normal) {
            self.common.normal = new_normal;
        }
        // Transform contiguous (10+k, 20+k, optional 30+k) coordinate tuples in raw_tags.
        let mut i = 0;
        while i < self.raw_tags.len() {
            let c = self.raw_tags[i].code;
            if (10..=18).contains(&c) {
                let offset = c - 10;
                if let Ok(x) = self.raw_tags[i].value.trim().parse::<f64>() {
                    let y_idx = if i + 1 < self.raw_tags.len() && self.raw_tags[i + 1].code == 20 + offset {
                        Some(i + 1)
                    } else {
                        None
                    };
                    if let Some(yi) = y_idx {
                        if let Ok(y) = self.raw_tags[yi].value.trim().parse::<f64>() {
                            let z_idx = if yi + 1 < self.raw_tags.len() && self.raw_tags[yi + 1].code == 30 + offset {
                                Some(yi + 1)
                            } else {
                                None
                            };
                            let z = z_idx
                                .and_then(|zi| self.raw_tags[zi].value.trim().parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let pt = transformation * crate::vector3::Vector3::new(x, y, z) + translation;
                            self.raw_tags[i].value = format!("{:.16}", pt.x);
                            self.raw_tags[yi].value = format!("{:.16}", pt.y);
                            if let Some(zi) = z_idx {
                                self.raw_tags[zi].value = format!("{:.16}", pt.z);
                                i = zi + 1;
                            } else {
                                i = yi + 1;
                            }
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
    }
}
