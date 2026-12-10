//! Local package management. Never executes the inspected files.
use oml_config::Paths;
use oml_plugin_config::{Package, approvals::Approvals};
use oml_plugin_sdk::manifest::{Lifecycle, Manifest};
use std::{fs::{self, File, OpenOptions}, io::{self, Read}, os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const MAX_BINARY: u64 = 64 * 1024 * 1024;
fn invalid(message: &str) -> io::Error { io::Error::other(message) }

#[derive(Debug, Clone)]
pub struct Preview {
    pub source: PathBuf,
    pub manifest: Manifest,
    pub bytes: u64,
}

pub fn inspect(source: &Path) -> io::Result<Preview> {
    if !source.is_absolute() || !fs::symlink_metadata(source)?.is_dir() {
        return Err(invalid("Choose an absolute path to a package directory, not a symlink"));
    }
    let manifest_path = source.join("plugin.ron");
    if !fs::symlink_metadata(&manifest_path)?.is_file() { return Err(invalid("Manifest must be a regular file")); }
    let manifest = Manifest::from_reader(File::open(manifest_path)?).map_err(io::Error::other)?;
    let binary = fs::symlink_metadata(source.join(&manifest.executable))?;
    if !binary.is_file() || binary.permissions().mode() & 0o111 == 0 || binary.len() == 0 || binary.len() > MAX_BINARY {
        return Err(invalid("Expected an executable regular file of 1 byte to 64 MiB"));
    }
    Ok(Preview { source: source.canonicalize()?, manifest, bytes: binary.len() })
}

struct Staging(PathBuf);
impl Drop for Staging { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn install(paths: &Paths, expected: &Preview) -> io::Result<()> {
    let fresh = inspect(&expected.source)?;
    if fresh.manifest != expected.manifest || fresh.bytes != expected.bytes { return Err(invalid("Package changed; inspect it again")); }
    oml_config::private_directory(&paths.config)?;
    let root = paths.config.join("plugins");
    match fs::create_dir(&root) { Ok(()) => {}, Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}, Err(e) => return Err(e) }
    if !fs::symlink_metadata(&root)?.is_dir() { return Err(invalid("Invalid plugin directory")); }
    let dest = root.join(&fresh.manifest.id);
    match fs::symlink_metadata(&dest) { Ok(_) => return Err(invalid("Plugin already exists; uninstall it first")), Err(e) if e.kind() == io::ErrorKind::NotFound => {}, Err(e) => return Err(e) }
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let staging = root.join(format!(".stage-{}-{nonce}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let guard = Staging(staging);
    let manifest = oml_config::encode(&fresh.manifest)?;
    oml_config::write_new(&guard.0.join("plugin.ron"), &manifest)?;
    let mut input = File::open(fresh.source.join(&fresh.manifest.executable))?.take(MAX_BINARY + 1);
    let mut output = OpenOptions::new().write(true).create_new(true).mode(0o700).open(guard.0.join(&fresh.manifest.executable))?;
    let copied = io::copy(&mut input, &mut output)?;
    if copied != fresh.bytes || copied > MAX_BINARY { return Err(invalid("Executable changed during copy")); }
    output.sync_all()?;
    drop(output);
    let mut approvals = Approvals::load(paths)?;
    approvals.revoke(paths, &fresh.manifest.id)?;
    // Manager is single-instance. Concurrent manual filesystem writers are unsupported.
    match fs::symlink_metadata(&dest) { Err(e) if e.kind() == io::ErrorKind::NotFound => {}, Err(e) => return Err(e), Ok(_) => return Err(invalid("Destination appeared during installation")) }
    fs::rename(&guard.0, dest)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change { Enable, Disable, Uninstall }

fn change(paths: &Paths, expected: &Manifest, change: Change) -> io::Result<()> {
    let root = paths.config.join("plugins");
    let package = Package::load(&root, &expected.id)?;
    if package.manifest() != expected { return Err(invalid("Package changed; refresh before continuing")); }
    let mut approvals = Approvals::load(paths)?;
    match change {
        Change::Enable => {
            if expected.lifecycle == Lifecycle::Background { return Err(invalid("Background plugins are not supported yet")); }
            approvals.enable(paths, expected)
        }
        Change::Disable => approvals.revoke(paths, &expected.id),
        Change::Uninstall => {
            // Refuse to recursively delete unexpected user files.
            for entry in fs::read_dir(package.directory())? {
                let entry = entry?;
                if entry.file_name() != "plugin.ron" && entry.file_name() != expected.executable.as_str() {
                    return Err(invalid("Package contains unexpected files; inspect it manually"));
                }
            }
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
            let removed = root.join(format!(".removed-{}-{nonce}", std::process::id()));
            if fs::symlink_metadata(&removed).is_ok() { return Err(invalid("Temporary removal directory exists")); }
            approvals.revoke(paths, &expected.id)?;
            // Atomically remove from discovery before deleting the two known files.
            fs::rename(package.directory(), &removed)?;
            fs::remove_file(removed.join(&expected.executable))?;
            fs::remove_file(removed.join("plugin.ron"))?;
            fs::remove_dir(removed)
        }
    }
}

pub fn install_for_user(preview: &Preview) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    install(&paths, preview).map_err(|e| e.to_string())?;
    Ok(format!("{} installed. Select it in Installed to enable it.", preview.manifest.name))
}

pub fn change_for_user(manifest: &Manifest, action: Change) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    change(&paths, manifest, action).map_err(|e| e.to_string())?;
    Ok(match action {
        Change::Enable => "Plugin enabled. Available on the next query.",
        Change::Disable => "Plugin disabled. New queries and host actions are blocked; dismiss an existing plugin view to cancel its work.",
        Change::Uninstall => "Plugin removed. Settings retained.",
    }.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_install_is_disabled_and_never_overwrites() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp = Staging(std::env::temp_dir().join(format!("oml-install-{}-{nonce}", std::process::id())));
        let source = temp.0.join("source");
        fs::create_dir_all(&source).unwrap();
        let paths = Paths { config: temp.0.join("config"), state: temp.0.join("state") };
        fs::write(source.join("plugin.ron"), r#"(id: "org.example.test", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Static only", protocol: 1, executable: "peer", lifecycle: OnDemand, capabilities: [ClipboardWrite], activation: [Explicit])"#).unwrap();
        fs::write(source.join("peer"), "not a program").unwrap();
        fs::set_permissions(source.join("peer"), fs::Permissions::from_mode(0o700)).unwrap();
        let preview = inspect(&source).unwrap();
        install(&paths, &preview).unwrap();
        assert!(Approvals::load(&paths).unwrap().capabilities(&preview.manifest).is_none());
        assert!(install(&paths, &preview).is_err());
        change(&paths, &preview.manifest, Change::Enable).unwrap();
        assert!(Approvals::load(&paths).unwrap().capabilities(&preview.manifest).is_some());
        change(&paths, &preview.manifest, Change::Disable).unwrap();
        assert!(Approvals::load(&paths).unwrap().capabilities(&preview.manifest).is_none());
        let settings = paths.config.join("plugin-settings/org.example.test.ron");
        oml_config::write_atomic(&settings, "preserve me").unwrap();
        let extra = paths.config.join("plugins").join(&preview.manifest.id).join("extra");
        fs::write(&extra, "do not delete").unwrap();
        assert!(change(&paths, &preview.manifest, Change::Uninstall).is_err());
        assert!(extra.exists());
        fs::remove_file(extra).unwrap();
        change(&paths, &preview.manifest, Change::Uninstall).unwrap();
        assert_eq!(fs::read_to_string(settings).unwrap(), "preserve me");
        assert!(!paths.config.join("plugins").join(&preview.manifest.id).exists());
    }
}
