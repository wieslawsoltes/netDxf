use netdxf_shadow::{ObjectId, ShadowSnapshot};

/// Captures and normalizes attribute / attribute-definition text values (`AttributeTextValues.cs`).
pub struct AttributeTextValues;

impl AttributeTextValues {
    pub fn read_text(snapshot: &ShadowSnapshot, id: &ObjectId) -> String {
        let r = snapshot.read(id.clone());
        let val = r.field("Value").text().to_string();
        if !val.is_empty() {
            return val;
        }
        r.field("TextData").field("Text").text().to_string()
    }

    /// Strips basic MTEXT paragraph/inline escape codes to yield readable display text.
    pub fn normalize_display(raw: &str) -> String {
        raw.replace("\\P", "\n")
            .replace("\\~", " ")
            .replace("%%d", "°")
            .replace("%%c", "Ø")
            .replace("%%p", "±")
    }
}
