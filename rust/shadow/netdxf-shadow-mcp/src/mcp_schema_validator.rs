use serde_json::Value;
use std::collections::HashSet;

/// Structural JSON Schema validator for MCP tool contracts (`McpSchemaValidator.cs`).
pub struct McpSchemaValidator;

impl McpSchemaValidator {
    pub const MAXIMUM_DEPTH: usize = 48;

    /// Validates `value` against `schema`. Returns `Ok(())` when valid or a descriptive error path.
    pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
        Self::validate_at(schema, value, "$", 0)
    }

    fn validate_at(schema: &Value, value: &Value, path: &str, depth: usize) -> Result<(), String> {
        if depth > Self::MAXIMUM_DEPTH {
            return Err(format!("{path}: maximum argument nesting exceeded."));
        }
        match schema {
            Value::Bool(true) => return Ok(()),
            Value::Bool(false) => return Err(format!("{path}: this value is not allowed.")),
            Value::Object(_) => {}
            _ => return Err("Invalid tool schema.".into()),
        }

        let obj = schema.as_object().unwrap();

        for combinator in ["allOf", "anyOf", "oneOf"] {
            if let Some(Value::Array(alternatives)) = obj.get(combinator) {
                let mut matches = 0usize;
                for alt in alternatives {
                    if Self::validate_at(alt, value, path, depth + 1).is_ok() {
                        matches += 1;
                    }
                }
                let ok = match combinator {
                    "allOf" => matches == alternatives.len(),
                    "anyOf" => matches > 0,
                    "oneOf" => matches == 1,
                    _ => true,
                };
                if !ok {
                    return Err(format!("{path}: value does not satisfy {combinator}."));
                }
            }
        }

        if let Some(declared) = obj.get("type") {
            let valid = match declared {
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|t| matches_type(t, value).unwrap_or(false)),
                Value::String(t) => matches_type(t, value)?,
                _ => false,
            };
            if !valid {
                return Err(format!(
                    "{path}: expected {declared}, received {}.",
                    value_kind_name(value)
                ));
            }
        }

        if let Some(Value::Array(choices)) = obj.get("enum") {
            if !choices.iter().any(|c| c == value) {
                return Err(format!("{path}: value is not in the allowed enum."));
            }
        }

        if let Some(constant) = obj.get("const") {
            if constant != value {
                return Err(format!("{path}: value differs from the required constant."));
            }
        }

        match value {
            Value::Object(map) => {
                if let Some(Value::Array(req)) = obj.get("required") {
                    for name in req.iter().filter_map(Value::as_str) {
                        if !map.contains_key(name) {
                            return Err(format!("{path}.{name}: required property is missing."));
                        }
                    }
                }
                let properties = obj.get("properties").and_then(Value::as_object);
                let additional = obj.get("additionalProperties");
                let mut seen = HashSet::new();
                for (k, v) in map {
                    seen.insert(k.as_str());
                    let child_path = format!("{path}.{k}");
                    if let Some(prop_schema) = properties.and_then(|p| p.get(k)) {
                        Self::validate_at(prop_schema, v, &child_path, depth + 1)?;
                    } else if let Some(add_schema) = additional {
                        Self::validate_at(add_schema, v, &child_path, depth + 1)?;
                    } else {
                        Self::validate_tree(v, &child_path, depth + 1)?;
                    }
                }
                check_limit(obj, "minProperties", seen.len() as f64, path, true)?;
                check_limit(obj, "maxProperties", seen.len() as f64, path, false)?;
            }
            Value::Array(items) => {
                check_limit(obj, "minItems", items.len() as f64, path, true)?;
                check_limit(obj, "maxItems", items.len() as f64, path, false)?;
                let item_schema = obj.get("items");
                for (i, item) in items.iter().enumerate() {
                    let child_path = format!("{path}[{i}]");
                    if let Some(is) = item_schema {
                        Self::validate_at(is, item, &child_path, depth + 1)?;
                    } else {
                        Self::validate_tree(item, &child_path, depth + 1)?;
                    }
                }
            }
            Value::String(s) => {
                let len = s.chars().count() as f64;
                check_limit(obj, "minLength", len, path, true)?;
                check_limit(obj, "maxLength", len, path, false)?;
            }
            Value::Number(n) => {
                let Some(f) = n.as_f64().filter(|v| v.is_finite()) else {
                    return Err(format!("{path}: numbers must be finite."));
                };
                check_limit(obj, "minimum", f, path, true)?;
                check_limit(obj, "maximum", f, path, false)?;
            }
            _ => {}
        }

        Ok(())
    }

    fn validate_tree(value: &Value, path: &str, depth: usize) -> Result<(), String> {
        let empty = Value::Object(serde_json::Map::new());
        Self::validate_at(&empty, value, path, depth)
    }
}

fn check_limit(
    schema: &serde_json::Map<String, Value>,
    keyword: &str,
    count: f64,
    path: &str,
    minimum: bool,
) -> Result<(), String> {
    if let Some(limit) = schema.get(keyword).and_then(Value::as_f64) {
        let violated = if minimum { count < limit } else { count > limit };
        if violated {
            return Err(format!("{path}: violates {keyword} {limit}."));
        }
    }
    Ok(())
}

fn matches_type(ty: &str, value: &Value) -> Result<bool, String> {
    match ty {
        "object" => Ok(value.is_object()),
        "array" => Ok(value.is_array()),
        "string" => Ok(value.is_string()),
        "number" => Ok(value.is_number()),
        "integer" => Ok(value.is_i64()
            || value.is_u64()
            || value.as_f64().is_some_and(|v| v.is_finite() && v.fract() == 0.0)),
        "boolean" => Ok(value.is_boolean()),
        "null" => Ok(value.is_null()),
        other => Err(format!("Unsupported JSON Schema type '{other}'.")),
    }
}

fn value_kind_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
