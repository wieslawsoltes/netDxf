use std::collections::BTreeMap;

/// Cached descriptor for a reflected DXF property (`ShadowCapturePropertyCache.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPropertyDescriptor {
    pub name: &'static str,
    pub writable: bool,
    pub value_kind: &'static str,
}

/// Memoizes static property descriptors per DXF type name to accelerate capture and write-back.
#[derive(Debug, Default)]
pub struct ShadowCapturePropertyCache {
    by_type: BTreeMap<String, Vec<CachedPropertyDescriptor>>,
}

impl ShadowCapturePropertyCache {
    pub fn new() -> Self {
        let mut cache = Self::default();
        cache.register_defaults();
        cache
    }

    pub fn properties_for(&self, type_name: &str) -> &[CachedPropertyDescriptor] {
        self.by_type
            .get(type_name)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn is_writable(&self, type_name: &str, property: &str) -> bool {
        self.properties_for(type_name)
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(property) && p.writable)
    }

    fn register_defaults(&mut self) {
        let common = vec![
            CachedPropertyDescriptor { name: "Layer", writable: true, value_kind: "String" },
            CachedPropertyDescriptor { name: "Color", writable: true, value_kind: "AciColor" },
            CachedPropertyDescriptor { name: "Linetype", writable: true, value_kind: "String" },
            CachedPropertyDescriptor { name: "Lineweight", writable: true, value_kind: "Lineweight" },
            CachedPropertyDescriptor { name: "IsVisible", writable: true, value_kind: "Bool" },
        ];
        for (ty, extra) in [
            ("Line", vec![
                CachedPropertyDescriptor { name: "StartPoint", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "EndPoint", writable: true, value_kind: "Vector3" },
            ]),
            ("Circle", vec![
                CachedPropertyDescriptor { name: "Center", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Radius", writable: true, value_kind: "Double" },
            ]),
            ("Arc", vec![
                CachedPropertyDescriptor { name: "Center", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Radius", writable: true, value_kind: "Double" },
                CachedPropertyDescriptor { name: "StartAngle", writable: true, value_kind: "Double" },
                CachedPropertyDescriptor { name: "EndAngle", writable: true, value_kind: "Double" },
            ]),
            ("Text", vec![
                CachedPropertyDescriptor { name: "Value", writable: true, value_kind: "String" },
                CachedPropertyDescriptor { name: "Position", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Height", writable: true, value_kind: "Double" },
                CachedPropertyDescriptor { name: "Rotation", writable: true, value_kind: "Double" },
            ]),
            ("MText", vec![
                CachedPropertyDescriptor { name: "Value", writable: true, value_kind: "String" },
                CachedPropertyDescriptor { name: "Position", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Height", writable: true, value_kind: "Double" },
                CachedPropertyDescriptor { name: "RectangleWidth", writable: true, value_kind: "Double" },
                CachedPropertyDescriptor { name: "Rotation", writable: true, value_kind: "Double" },
            ]),
            ("Insert", vec![
                CachedPropertyDescriptor { name: "Block", writable: false, value_kind: "String" },
                CachedPropertyDescriptor { name: "Position", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Scale", writable: true, value_kind: "Vector3" },
                CachedPropertyDescriptor { name: "Rotation", writable: true, value_kind: "Double" },
            ]),
        ] {
            let mut props = common.clone();
            props.extend(extra);
            self.by_type.insert(ty.to_string(), props);
        }
    }
}
