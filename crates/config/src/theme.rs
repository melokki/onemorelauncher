//! Shared theme file schema; no renderer dependency.
use serde::{Deserialize, Serialize};
use std::{io, path::Path};
use crate::{VERSION, decode, encode, read_bounded, write};

fn version() -> u32 { VERSION }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeFile {
    #[serde(default = "version")]
    pub version: u32,
    pub name: String,
    pub background: String,
    pub surface: String,
    pub foreground: String,
    pub muted: String,
    pub accent: String,
    pub accent_bright: String,
    pub selection: String,
    pub selection_text: String,
    pub border: String,
    pub success: String,
    pub warning: String,
    pub danger: String,
    pub secondary: String,
}

impl ThemeFile {
    pub fn parse(content: &str) -> io::Result<Self> {
        let file: Self = decode(content)?;
        file.validate()?;
        Ok(file)
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let content = read_bounded(path)?;
        if path.extension().is_some_and(|ext| ext == "toml") {
            let file: Self = toml::from_str(&content).map_err(io::Error::other)?;
            file.validate()?;
            Ok(file)
        } else { Self::parse(&content) }
    }
    pub fn validate(&self) -> io::Result<()> {
        if self.version != VERSION || self.name.trim().is_empty() || self.name.len() > 256 {
            return Err(io::Error::other("unsupported theme version or invalid name"));
        }
        for (key, value) in [
            ("background", &self.background),
            ("surface", &self.surface),
            ("foreground", &self.foreground),
            ("muted", &self.muted),
            ("accent", &self.accent),
            ("accent_bright", &self.accent_bright),
            ("selection", &self.selection),
            ("selection_text", &self.selection_text),
            ("border", &self.border),
            ("success", &self.success),
            ("warning", &self.warning),
            ("danger", &self.danger),
            ("secondary", &self.secondary),
        ] {
            if !value.strip_prefix('#').is_some_and(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit())) {
                return Err(io::Error::other(format!("{key}: expected #RRGGBB")));
            }
        }
        Ok(())
    }
    /// Explicit conversion; original stays untouched and an existing destination is never replaced.
    pub fn migrate_toml(path: &Path) -> io::Result<std::path::PathBuf> {
        if !path.extension().is_some_and(|ext| ext == "toml") {
            return Err(io::Error::other("expected a .toml theme"));
        }
        let file = Self::load(path)?;
        let destination = path.with_extension("ron");
        write(&destination, &encode(&file)?, true, false)?;
        Ok(destination)
    }
}
