//! Shared version-specific host grants. This is not a native-code sandbox.
use crate::invalid;
use oml_config::{Paths, decode, encode, read_private, write_atomic};
use oml_plugin_sdk::manifest::{Capability, Manifest, valid_id};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    id: String,
    version: String,
    capabilities: Vec<Capability>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approvals {
    version: u32,
    plugins: Vec<Grant>,
}

impl Approvals {
    pub fn load(paths: &Paths) -> io::Result<Self> {
        let content = match read_private(&paths.config.join("plugin-approvals.ron")) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self { version: 1, plugins: Vec::new() }),
            Err(error) => return Err(error),
        };
        if content.len() > 64 * 1024 { return Err(invalid("Plugin approval file too large")); }
        let value: Self = decode(&content)?;
        let mut ids = HashSet::new();
        if value.version != 1 || value.plugins.len() > 256 || value.plugins.iter().any(|grant| {
            !valid_id(&grant.id) || !ids.insert(&grant.id) || grant.version.len() > 128
                || grant.version.is_empty() || grant.capabilities.iter().collect::<HashSet<_>>().len() != grant.capabilities.len()
        }) { return Err(invalid("Invalid or ambiguous plugin approval file")); }
        Ok(value)
    }

    /// IDs with recorded grants; callers must still validate each current manifest.
    pub fn enabled_ids(&self) -> impl Iterator<Item = &str> {
        self.plugins.iter().map(|grant| grant.id.as_str())
    }

    pub fn capabilities(&self, manifest: &Manifest) -> Option<Vec<Capability>> {
        self.plugins.iter().find(|grant| grant.id == manifest.id && grant.version == manifest.version
            && grant.capabilities.iter().all(|cap| manifest.capabilities.contains(cap)))
            .map(|grant| grant.capabilities.clone())
    }

    /// Remove a stale grant before installing or uninstalling a package.
    pub fn revoke(&mut self, paths: &Paths, id: &str) -> io::Result<()> {
        let before = self.plugins.len();
        self.plugins.retain(|grant| grant.id != id);
        if before != self.plugins.len() { self.save(paths)?; }
        Ok(())
    }

    pub fn enable(&mut self, paths: &Paths, manifest: &Manifest) -> io::Result<()> {
        manifest.validate().map_err(io::Error::other)?;
        self.plugins.retain(|grant| grant.id != manifest.id);
        self.plugins.push(Grant { id: manifest.id.clone(), version: manifest.version.clone(), capabilities: manifest.capabilities.clone() });
        self.save(paths)
    }

    /// Restore the exact previous grants after a failed package replacement.
    pub fn restore(&self, paths: &Paths) -> io::Result<()> { self.save(paths) }

    fn save(&self, paths: &Paths) -> io::Result<()> {
        let content = encode(self)?;
        if self.plugins.len() > 256 || content.len() > 64 * 1024 { return Err(invalid("Plugin approval limit exceeded")); }
        write_atomic(&paths.config.join("plugin-approvals.ron"), &content)
    }
}
