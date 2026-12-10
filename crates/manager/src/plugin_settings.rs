//! Manager-side presentation model for static plugin settings.
use oml_config::Paths;
use oml_plugin_config::{discover, load_settings, save_settings, approvals::Approvals};
use oml_plugin_sdk::{manifest::{Capability, Manifest}, settings::{Kind, Value, Values, resolve}};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub icon: Option<Vec<u8>>,
    pub manifest: Result<Manifest, String>,
    pub values: Result<Values, String>,
    pub enabled: Result<bool, String>,
    pub granted: Option<Vec<Capability>>,
    pub rollback: Option<Manifest>,
}

pub fn inspect(paths: &Paths) -> Result<Vec<Entry>, String> {
    let approvals = Approvals::load(paths).map_err(|e| e.to_string());
    discover(&paths.config.join("plugins")).map_err(|e| e.to_string()).map(|entries| {
        entries.into_iter().map(|(id, package)| match package {
            Ok(package) => Entry { icon: crate::plugin_icon::read(&package.directory().join(crate::plugin_icon::NAME)), rollback: super::local_plugins::rollback_manifest(paths, &id), id, values: load_settings(paths, package.manifest()).map_err(|e| e.to_string()), enabled: approvals.as_ref().map(|a| a.capabilities(package.manifest()).is_some()).map_err(Clone::clone), granted: approvals.as_ref().ok().and_then(|a| a.capabilities(package.manifest())), manifest: Ok(package.manifest().clone()) },
            Err(error) => Entry { granted: None, icon: None, rollback: None, id, manifest: Err(error.to_string()), values: Err("Invalid package".into()), enabled: Err("Invalid package".into()) },
        }).collect()
    })
}

/// A failed write is safe to retry only against the same manifest and saved values.
pub fn same_baseline(old: &Entry, new: &Entry) -> bool {
    old.id == new.id && old.manifest.is_ok() && old.values.is_ok()
        && old.manifest == new.manifest && old.values == new.values
}

pub type Draft = BTreeMap<String, String>;

pub fn draft(values: &Values) -> Draft {
    values.iter().map(|(id, value)| (id.clone(), match value {
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Text(value) => value.clone(),
    })).collect()
}

pub fn parse(manifest: &Manifest, draft: &Draft) -> Result<Values, String> {
    let mut values = Values::new();
    for field in &manifest.settings {
        let raw = draft.get(&field.id).ok_or_else(|| format!("Missing setting: {}", field.label))?;
        let value = match &field.kind {
            Kind::Boolean => Value::Boolean(raw.parse().map_err(|_| format!("{} must be true or false", field.label))?),
            Kind::Integer { min, max } => Value::Integer(raw.parse().map_err(|_| format!("{} must be an integer between {min} and {max}", field.label))?),
            Kind::Select { .. } | Kind::Text { .. } => Value::Text(raw.clone()),
        };
        if !field.accepts(&value) { return Err(format!("Invalid value for {}", field.label)); }
        values.insert(field.id.clone(), value);
    }
    resolve(&manifest.settings, &values)
}

pub fn save(manifest: &Manifest, expected: &Values, values: &Values) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    save_settings(&paths, manifest, expected, values).map_err(|e| e.to_string())?;
    Ok("Plugin settings saved. Applied on its next query.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_requires_unchanged_persisted_baseline() {
        let manifest = Manifest::from_reader(include_bytes!("../../../examples/plugin-fixture/plugin.ron").as_slice()).unwrap();
        let defaults = resolve(&manifest.settings, &Values::new()).unwrap();
        let old = Entry { id: manifest.id.clone(), icon: None, manifest: Ok(manifest), values: Ok(defaults), enabled: Ok(true), granted: None, rollback: None };
        assert!(same_baseline(&old, &old));
        let mut changed = old.clone();
        changed.values.as_mut().unwrap().insert("precision".into(), Value::Integer(12));
        assert!(!same_baseline(&old, &changed));
        changed.values = Err("unavailable".into());
        assert!(!same_baseline(&old, &changed));
    }

    #[test]
    fn invalid_integer_drafts_are_never_saved() {
        let manifest = Manifest::from_reader(include_bytes!("../../../examples/plugin-fixture/plugin.ron").as_slice()).unwrap();
        let defaults = resolve(&manifest.settings, &Values::new()).unwrap();
        let mut edits = draft(&defaults);
        assert_eq!(parse(&manifest, &edits).unwrap(), defaults);
        for invalid in ["", "-", "99", "1.5"] {
            edits.insert("precision".into(), invalid.into());
            assert!(parse(&manifest, &edits).is_err());
        }
        edits.insert("precision".into(), "12".into());
        assert_eq!(parse(&manifest, &edits).unwrap()["precision"], Value::Integer(12));
    }
}
