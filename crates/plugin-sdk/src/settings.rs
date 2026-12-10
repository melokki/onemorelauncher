//! Declarative non-secret settings, independent of any GUI or filesystem.
use crate::manifest::valid_id;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_SETTINGS: usize = 32;
const MAX_TEXT: usize = 1024;
pub type Values = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub kind: Kind,
    pub default: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Kind {
    Boolean,
    Integer { min: i64, max: i64 },
    Select { options: Vec<String> },
    Text { max_bytes: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Boolean(bool),
    Integer(i64),
    Text(String),
}

fn text_ok(value: &str, max: usize) -> bool {
    value.len() <= max && !value.chars().any(char::is_control)
}

impl Setting {
    pub fn accepts(&self, value: &Value) -> bool {
        match (&self.kind, value) {
            (Kind::Boolean, Value::Boolean(_)) => true,
            (Kind::Integer { min, max }, Value::Integer(n)) => min <= n && n <= max,
            (Kind::Select { options }, Value::Text(s)) => options.contains(s),
            (Kind::Text { max_bytes }, Value::Text(s)) => text_ok(s, *max_bytes),
            _ => false,
        }
    }
}

pub fn validate_schema(schema: &[Setting]) -> Result<(), String> {
    if schema.len() > MAX_SETTINGS { return Err("too many settings".into()); }
    let mut ids = HashSet::new();
    for field in schema {
        let kind_ok = match &field.kind {
            Kind::Boolean => true,
            Kind::Integer { min, max } => min <= max,
            Kind::Select { options } => !options.is_empty() && options.len() <= 16
                && options.iter().all(|s| !s.trim().is_empty() && text_ok(s, 128))
                && options.iter().collect::<HashSet<_>>().len() == options.len(),
            Kind::Text { max_bytes } => (1..=MAX_TEXT).contains(max_bytes),
        };
        if !valid_id(&field.id) || !ids.insert(&field.id) || field.label.trim().is_empty()
            || !text_ok(&field.label, 128) || !text_ok(&field.description, 512)
            || !kind_ok || !field.accepts(&field.default) {
            return Err(format!("invalid setting: {}", field.id));
        }
    }
    Ok(())
}

/// Resolve overrides without silently accepting removed or incompatible fields.
pub fn resolve(schema: &[Setting], overrides: &Values) -> Result<Values, String> {
    validate_schema(schema)?;
    validate_wire(overrides)?;
    for (id, value) in overrides {
        if !schema.iter().any(|field| &field.id == id && field.accepts(value)) {
            return Err(format!("unknown or invalid setting: {id}"));
        }
    }
    Ok(schema.iter().map(|field| (field.id.clone(), overrides.get(&field.id).unwrap_or(&field.default).clone())).collect())
}

pub fn validate_wire(values: &Values) -> Result<(), String> {
    if values.len() > MAX_SETTINGS || values.iter().any(|(id, value)| {
        !valid_id(id) || matches!(value, Value::Text(s) if !text_ok(s, MAX_TEXT))
    }) { return Err("invalid settings payload".into()); }
    Ok(())
}
