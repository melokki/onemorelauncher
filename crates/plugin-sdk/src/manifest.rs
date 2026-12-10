//! Static RON manifest, inspectable without running a plugin.
use crate::PROTOCOL_VERSION;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt, io::Read};

pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const MAX_COMMANDS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: String,
    pub protocol: u32,
    pub executable: String,
    pub lifecycle: Lifecycle,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub activation: Vec<Activation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<PluginCommand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<crate::settings::Setting>,
    /// Explicit read-only Manager query; never invoked during package discovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_mode: Option<String>,
    /// Text settings whose selectable values are supplied by settings_mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dynamic_settings: Vec<String>,
}

/// Named entry point into a plugin. Declaring a command neither executes it
/// nor grants permissions or reserves a keyboard shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
    pub description: String,
    pub mode: String,
    #[serde(default)]
    pub global_shortcut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lifecycle {
    OnDemand,
    Session,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Capability {
    ClipboardWrite,
    OpenUrl,
    Background,
    InvocationContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Activation {
    Explicit,
    Prefix(String),
    MathExpression,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError(pub String);
impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ManifestError {}

fn invalid(message: impl Into<String>) -> ManifestError {
    ManifestError(message.into())
}

/// Stable ASCII identifier, suitable for namespacing (not an arbitrary path).
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment.as_bytes()[0].is_ascii_lowercase()
                && segment.as_bytes()[segment.len() - 1].is_ascii_alphanumeric()
                && segment.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

impl Manifest {
    pub fn command(&self, id: &str) -> Option<&PluginCommand> {
        self.commands.iter().find(|command| command.id == id)
    }

    pub fn from_reader(reader: impl Read) -> Result<Self, ManifestError> {
        let mut bytes = Vec::new();
        reader.take((MAX_MANIFEST_BYTES + 1) as u64).read_to_end(&mut bytes)
            .map_err(|e| invalid(format!("manifest read: {e}")))?;
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(invalid("manifest exceeds 64 KiB"));
        }
        let manifest: Self = ron::de::from_bytes(&bytes)
            .map_err(|e| invalid(format!("manifest RON: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if !valid_id(&self.id) { return Err(invalid("invalid plugin id")); }
        if !valid_text(&self.name, 128) || !valid_text(&self.publisher, 128)
            || !valid_text(&self.description, 2048) {
            return Err(invalid("invalid name, publisher or description"));
        }
        if self.version.len() > 128 || semver::Version::parse(&self.version).is_err() {
            return Err(invalid("version must be SemVer"));
        }
        if self.protocol != PROTOCOL_VERSION {
            return Err(invalid(format!("unsupported protocol version {}", self.protocol)));
        }
        // Unix native executable basename only. No path traversal or absolute paths.
        if !valid_id(&self.executable) || self.executable.contains('.') {
            return Err(invalid("executable must be a lowercase ASCII basename without dots"));
        }
        let caps: HashSet<_> = self.capabilities.iter().collect();
        if caps.len() != self.capabilities.len() { return Err(invalid("duplicate capability")); }
        if (self.lifecycle == Lifecycle::Background) != self.capabilities.contains(&Capability::Background) {
            return Err(invalid("background lifecycle and capability must agree"));
        }
        if self.activation.is_empty() || self.activation.len() > 16 {
            return Err(invalid("manifest requires 1–16 activation rules"));
        }
        let rules: HashSet<_> = self.activation.iter().collect();
        if rules.len() != self.activation.len() { return Err(invalid("duplicate activation rule")); }
        for rule in &self.activation {
            if let Activation::Prefix(prefix) = rule
                && (prefix.is_empty() || prefix.len() > 32 || !prefix.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            {
                return Err(invalid("prefix must be a lowercase ASCII token"));
            }
        }
        if self.commands.len() > MAX_COMMANDS {
            return Err(invalid("too many plugin commands (maximum 16)"));
        }
        if !self.commands.is_empty() && (!self.activation.contains(&Activation::Explicit)
            || self.lifecycle == Lifecycle::Background) {
            return Err(invalid("commands require explicit activation and a foreground lifecycle"));
        }
        let mut command_ids = HashSet::new();
        for command in &self.commands {
            if !valid_id(&command.id) || !command_ids.insert(&command.id) || !valid_id(&command.mode) {
                return Err(invalid("invalid or duplicate command ID or invalid command mode"));
            }
            if !valid_text(&command.title, 128) || !valid_text(&command.description, 512) {
                return Err(invalid("invalid command title or description"));
            }
        }
        if self.settings_mode.as_ref().is_some_and(|mode| !valid_id(mode)
            || self.commands.iter().any(|command| &command.mode == mode)
            || self.settings.is_empty() || self.lifecycle == Lifecycle::Background
            || !self.activation.contains(&Activation::Explicit)) {
            return Err(invalid("invalid settings mode"));
        }
        let mut dynamic_ids = HashSet::new();
        if (!self.dynamic_settings.is_empty() && self.settings_mode.is_none()) || self.dynamic_settings.len() > self.settings.len()
            || self.dynamic_settings.iter().any(|id| !dynamic_ids.insert(id) || !self.settings.iter().any(|field|
                &field.id == id && matches!(field.kind, crate::settings::Kind::Text { .. }))) {
            return Err(invalid("invalid dynamic settings fields"));
        }
        crate::settings::validate_schema(&self.settings).map_err(invalid)?;
        Ok(())
    }
}
