//! Static package inspection and host-owned settings. No plugin execution.
pub mod approvals;
use oml_plugin_sdk::{manifest::{Manifest, valid_id}, settings::{Values, resolve}};
use oml_config::{Paths, read_private, write_atomic, encode, decode};
use serde::{Deserialize, Serialize};
use std::{fs::{self, File}, io, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};
fn invalid(message: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message.into()) }

/// Static package inspection; never starts an executable. Package directories
/// are named after manifest IDs. The caller must supply a trusted local root.
#[derive(Debug, Clone)]
pub struct Package {
    directory: PathBuf,
    manifest: Manifest,
}
impl Package {
    pub fn load(root: &Path, id: &str) -> io::Result<Self> {
        if !valid_id(id) { return Err(invalid("invalid plugin ID")); }
        if !fs::symlink_metadata(root)?.is_dir() { return Err(invalid("invalid plugin root")); }
        let directory = root.join(id);
        if !fs::symlink_metadata(&directory)?.is_dir() { return Err(invalid("invalid plugin directory")); }
        let directory = directory.canonicalize()?;
        let path = directory.join("plugin.ron");
        if !fs::symlink_metadata(&path)?.is_file() { return Err(invalid("invalid plugin manifest file")); }
        let manifest = Manifest::from_reader(File::open(path)?).map_err(io::Error::other)?;
        if manifest.id != id { return Err(invalid("plugin directory and manifest ID differ")); }
        let package = Self { directory, manifest };
        package.executable()?;
        Ok(package)
    }
    pub fn directory(&self) -> &Path { &self.directory }
    pub fn manifest(&self) -> &Manifest { &self.manifest }
    pub fn executable(&self) -> io::Result<PathBuf> {
        let path = self.directory.join(&self.manifest.executable);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
            return Err(invalid("plugin executable must be an executable regular file, not a symlink"));
        }
        Ok(path)
    }
}

pub type DiscoveryEntry = (String, io::Result<Package>);

/// Enumerate packages without launching them. Invalid entries are reported
/// independently. At most 256 directory entries are inspected per call.
pub fn discover(root: &Path) -> io::Result<Vec<DiscoveryEntry>> {
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Err(invalid("invalid plugin root")),
        Ok(_) => {}
    }
    let mut entries = Vec::new();
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        if index >= 256 { return Err(invalid("plugin directory entry limit exceeded")); }
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else { continue };
        if !valid_id(&id) { continue; }
        entries.push((id.clone(), Package::load(root, &id)));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    values: Values,
}

fn settings_path(paths: &Paths, id: &str) -> io::Result<PathBuf> {
    if !valid_id(id) { return Err(invalid("invalid plugin ID")); }
    Ok(paths.config.join("plugin-settings").join(format!("{id}.ron")))
}

/// Defaults for new settings are resolved on every explicit interaction.
pub fn load_settings(paths: &Paths, manifest: &Manifest) -> io::Result<Values> {
    let path = settings_path(paths, &manifest.id)?;
    let overrides = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Values::new(),
        Err(error) => return Err(error),
        Ok(_) => {
            let data = read_private(&path)?;
            if data.len() > 64 * 1024 { return Err(invalid("settings file too large")); }
            let stored: Stored = decode(&data)?;
            if stored.version != 1 { return Err(invalid("unsupported settings file version")); }
            stored.values
        }
    };
    resolve(&manifest.settings, &overrides).map_err(invalid)
}

/// Manager uses a fresh static package and expected snapshot before saving.
/// Concurrent manual writers are not supported as a transactional operation.
pub fn save_settings(paths: &Paths, expected_manifest: &Manifest, expected: &Values, values: &Values) -> io::Result<()> {
    let package = Package::load(&paths.config.join("plugins"), &expected_manifest.id)?;
    if package.manifest() != expected_manifest || &load_settings(paths, package.manifest())? != expected {
        return Err(invalid("plugin or settings changed; refresh before saving"));
    }
    let resolved = resolve(&package.manifest().settings, values).map_err(invalid)?;
    let overrides = resolved.into_iter().filter(|(id, value)| package.manifest().settings.iter().any(|field| &field.id == id && &field.default != value)).collect();
    let data = encode(&Stored { version: 1, values: overrides })?;
    if data.len() > 64 * 1024 { return Err(invalid("settings file too large")); }
    oml_config::private_directory(&paths.config)?;
    write_atomic(&settings_path(paths, &expected_manifest.id)?, &data)
}

/// Check a host shortcut against the currently installed and approved package.
/// No executable is started by this inspection.
pub fn shortcut_eligible(paths: &oml_config::Paths, plugin: &str, command: &str) -> bool {
    let Ok(package) = Package::load(&paths.config.join("plugins"), plugin) else { return false; };
    let manifest = package.manifest();
    manifest.lifecycle != oml_plugin_sdk::manifest::Lifecycle::Background
        && manifest.activation.contains(&oml_plugin_sdk::manifest::Activation::Explicit)
        && manifest.command(command).is_some_and(|command| command.global_shortcut)
        && approvals::Approvals::load(paths).is_ok_and(|approvals| approvals.capabilities(manifest).is_some())
}
