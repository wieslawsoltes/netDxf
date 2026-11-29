use netdxf::entities::{Attribute, AttributeDefinition, EntityObject};
use netdxf_shadow::{ObjectId, ShadowSnapshot, ShadowValue};

/// Captures and writes attribute and attribute-definition text payloads (`AttributeTextAccessors.cs`).
pub struct AttributeTextAccessors;

impl AttributeTextAccessors {
    pub fn read_attribute(attr: &Attribute) -> String {
        attr.value.clone()
    }

    pub fn write_attribute(attr: &mut Attribute, value: &ShadowValue) -> bool {
        let ShadowValue::Atom(a) = value else {
            return false;
        };
        attr.value = a.text.clone();
        true
    }

    pub fn read_definition(def: &AttributeDefinition) -> String {
        def.value.clone()
    }

    pub fn write_definition(def: &mut AttributeDefinition, value: &ShadowValue) -> bool {
        let ShadowValue::Atom(a) = value else {
            return false;
        };
        def.value = a.text.clone();
        true
    }

    pub fn read_entity_text(entity: &EntityObject) -> Option<String> {
        match entity {
            EntityObject::Text(t) => Some(t.value.clone()),
            EntityObject::MText(m) => Some(m.value.clone()),
            _ => None,
        }
    }

    pub fn read_from_snapshot(snapshot: &ShadowSnapshot, id: &ObjectId) -> String {
        crate::AttributeTextValues::read_text(snapshot, id)
    }
}
