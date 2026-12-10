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
    pub icon: Option<Vec<u8>>,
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
    Ok(Preview { source: source.canonicalize()?, manifest, bytes: binary.len(), icon: crate::plugin_icon::read(&source.join(crate::plugin_icon::NAME)) })
}

struct Staging(PathBuf);
impl Drop for Staging { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn stage(paths: &Paths, expected: &Preview) -> io::Result<Staging> {
    let fresh = inspect(&expected.source)?;
    if fresh.manifest != expected.manifest || fresh.bytes != expected.bytes || fresh.icon != expected.icon { return Err(invalid("Package changed; inspect it again")); }
    oml_config::private_directory(&paths.config)?;
    let root = paths.config.join("plugins");
    match fs::create_dir(&root) { Ok(()) => {}, Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}, Err(e) => return Err(e) }
    if !fs::symlink_metadata(&root)?.is_dir() { return Err(invalid("Invalid plugin directory")); }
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
    if let Some(bytes) = &fresh.icon { crate::plugin_icon::write(&guard.0.join(crate::plugin_icon::NAME), bytes)?; }
    output.sync_all()?;
    drop(output);
    Ok(guard)
}

fn install(paths: &Paths, expected: &Preview) -> io::Result<()> {
    let guard = stage(paths, expected)?;
    let dest = paths.config.join("plugins").join(&expected.manifest.id);
    match fs::symlink_metadata(&dest) { Err(e) if e.kind() == io::ErrorKind::NotFound => {}, Err(e) => return Err(e), Ok(_) => return Err(invalid("Plugin already exists")) }
    let mut approvals = Approvals::load(paths)?;
    approvals.revoke(paths, &expected.manifest.id)?;
    fs::rename(&guard.0, dest)?;
    Ok(())
}

fn backup_path(root: &Path, id: &str) -> PathBuf { root.join(format!(".rollback-{id}")) }

fn known_package(path: &Path, manifest: &Manifest) -> io::Result<()> {
    let preview = inspect(path)?;
    if &preview.manifest != manifest { return Err(invalid("Package changed; refresh before continuing")); }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || (entry.file_name() != "plugin.ron" && entry.file_name() != manifest.executable.as_str() && entry.file_name() != crate::plugin_icon::NAME) {
            return Err(invalid("Package contains unexpected files; inspect it manually"));
        }
    }
    Ok(())
}

pub fn rollback_manifest(paths: &Paths, id: &str) -> Option<Manifest> {
    if !oml_plugin_sdk::manifest::valid_id(id) { return None; }
    let preview = inspect(&backup_path(&paths.config.join("plugins"), id)).ok()?;
    (preview.manifest.id == id).then_some(preview.manifest)
}

// Only carry existing grants forward if every requested capability was approved.
// A version requesting more privileges is installed disabled.
fn preserve_grant(old: &Manifest, new: &Manifest, approvals: &Approvals) -> bool {
    new.lifecycle != Lifecycle::Background && approvals.capabilities(old)
        .is_some_and(|granted| new.capabilities.iter().all(|cap| granted.contains(cap)))
}

fn swap(paths: &Paths, expected: &Manifest, candidate: &Preview) -> io::Result<bool> {
    if expected.id != candidate.manifest.id {
        return Err(invalid("Expected the same plugin ID"));
    }
    let root = paths.config.join("plugins");
    let dest = root.join(&expected.id);
    let backup = backup_path(&root, &expected.id);
    known_package(&dest, expected)?;
    // Refuse an incompatible settings schema rather than dropping overrides.
    oml_plugin_config::load_settings(paths, &candidate.manifest)?;
    let staged = stage(paths, candidate)?;
    let mut approvals = Approvals::load(paths)?;
    // Same-version replacement is an explicit local development operation.
    // Never implicitly authorize a different executable under the same grant.
    let keep_enabled = expected.version != candidate.manifest.version
        && preserve_grant(expected, &candidate.manifest, &approvals);
    let original_approvals = approvals.clone();
    let old_backup = staged.0.with_extension("previous");
    let had_backup = match fs::symlink_metadata(&backup) {
        Ok(_) => {
            let old = inspect(&backup)?;
            if old.manifest.id != expected.id { return Err(invalid("Invalid rollback package")); }
            known_package(&backup, &old.manifest)?;
            fs::rename(&backup, &old_backup)?;
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    let restore_backup = || -> io::Result<()> {
        if had_backup { fs::rename(&old_backup, &backup)?; }
        Ok(())
    };
    if let Err(error) = fs::rename(&dest, &backup) {
        restore_backup()?;
        return Err(error);
    }
    if let Err(error) = fs::rename(&staged.0, &dest) {
        fs::rename(&backup, &dest)?;
        restore_backup()?;
        return Err(error);
    }
    let result = if keep_enabled { approvals.enable(paths, &candidate.manifest) } else { approvals.revoke(paths, &expected.id) };
    if let Err(error) = result {
        fs::rename(&dest, &staged.0)?;
        fs::rename(&backup, &dest)?;
        restore_backup()?;
        original_approvals.restore(paths)?;
        return Err(error);
    }
    // The prior backup is no longer needed. Never delete uninspected packages.
    if had_backup && let Err(error) = fs::remove_dir_all(&old_backup) {
        eprintln!("Could not remove older rollback package {}: {error}", old_backup.display());
    }
    Ok(keep_enabled)
}

pub fn update_for_user(expected: &Manifest, candidate: &Preview) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    if !crate::marketplace::newer(&expected.version, &candidate.manifest.version) { return Err("Update must be a newer version".into()); }
    let enabled = swap(&paths, expected, candidate).map_err(|e| e.to_string())?;
    Ok(format!("{} updated to {}. Previous package retained. {}{}", candidate.manifest.name, candidate.manifest.version, if enabled { "Enabled." } else { "Disabled; enable to approve capabilities." }, refresh_shortcuts()))
}

pub fn replace_local_for_user(expected: &Manifest, candidate: &Preview) -> Result<String, String> {
    if expected.id != candidate.manifest.id || expected.version != candidate.manifest.version {
        return Err("Local replacement requires the same plugin ID and version".into());
    }
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    swap(&paths, expected, candidate).map_err(|e| e.to_string())?;
    Ok(format!("{} replaced locally. Previous package retained; settings and shortcuts retained. Enable the new build to approve capabilities.{}", candidate.manifest.name, refresh_shortcuts()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change { Enable, Disable, Uninstall, Rollback }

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
        Change::Rollback => {
            let preview = inspect(&backup_path(&root, &expected.id))?;
            swap(paths, expected, &preview)?;
            Ok(())
        }
        Change::Uninstall => {
            let backup = backup_path(&root, &expected.id);
            let has_backup = match fs::symlink_metadata(&backup) {
                Ok(_) => { let previous = inspect(&backup)?; if previous.manifest.id != expected.id { return Err(invalid("Invalid rollback package")); } known_package(&backup, &previous.manifest)?; true }
                Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                Err(error) => return Err(error),
            };
            // Refuse to recursively delete unexpected user files or symlinks.
            known_package(package.directory(), expected)?;
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
            let removed = root.join(format!(".removed-{}-{nonce}", std::process::id()));
            if fs::symlink_metadata(&removed).is_ok() { return Err(invalid("Temporary removal directory exists")); }
            approvals.revoke(paths, &expected.id)?;
            // Atomically remove from discovery before deleting the known files.
            fs::rename(package.directory(), &removed)?;
            fs::remove_file(removed.join(&expected.executable))?;
            fs::remove_file(removed.join("plugin.ron"))?;
            match fs::remove_file(removed.join(crate::plugin_icon::NAME)) { Ok(()) => {}, Err(e) if e.kind() == io::ErrorKind::NotFound => {}, Err(e) => return Err(e) }
            fs::remove_dir(removed)?;
            if has_backup { fs::remove_dir_all(backup)?; }
            Ok(())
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
    let cleanup = if action == Change::Uninstall {
        let result = (|| -> io::Result<()> {
            let mut prefs = oml_config::Preferences::load(&paths)?;
            let before = prefs.shortcuts.plugin_commands.len();
            prefs.shortcuts.plugin_commands.retain(|entry| entry.plugin != manifest.id);
            if prefs.shortcuts.plugin_commands.len() != before { prefs.save(&paths)?; }
            Ok(())
        })();
        if result.is_err() { " Shortcut assignments could not be removed; review configuration." } else { "" }
    } else { "" };
    let notice = match action {
        Change::Enable => "Plugin enabled. Available on the next query.",
        Change::Disable => "Plugin disabled. New queries and host actions are blocked; dismiss an existing plugin view to cancel its work.",
        Change::Uninstall => "Plugin removed. Settings retained.",
        Change::Rollback => "Previous package restored. Settings retained; check activation and enable if needed.",
    };
    Ok(format!("{notice}{cleanup}{}", refresh_shortcuts()))
}

fn refresh_shortcuts() -> &'static str {
    use oml_ipc::{Command, ipc::{Endpoint, Instance}};
    match Endpoint::for_user().and_then(|endpoint| match endpoint.acquire(false)? {
        Instance::Existing => endpoint.send(Command::ApplyPreferences),
        Instance::Absent => Ok(()),
        Instance::Primary(_) => unreachable!("client-only endpoint"),
    }) {
        Ok(()) => "",
        Err(_) => " Launcher refresh not confirmed; reload or restart the launcher.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_and_rollback_preserve_settings_and_require_new_grants() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp = Staging(std::env::temp_dir().join(format!("oml-update-{}-{nonce}", std::process::id())));
        let source = temp.0.join("source");
        fs::create_dir_all(&source).unwrap();
        let paths = Paths { config: temp.0.join("config"), state: temp.0.join("state") };
        let mut manifest = Manifest::from_reader(include_bytes!("../../../examples/plugin-fixture/plugin.ron").as_slice()).unwrap();
        fs::write(source.join(&manifest.executable), "version one").unwrap();
        fs::set_permissions(source.join(&manifest.executable), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(source.join("plugin.ron"), oml_config::encode(&manifest).unwrap()).unwrap();
        let first_icon = crate::plugin_icon::test_png(16,16,128);
        fs::write(source.join(crate::plugin_icon::NAME), &first_icon).unwrap();
        let first = inspect(&source).unwrap();
        install(&paths, &first).unwrap();
        change(&paths, &first.manifest, Change::Enable).unwrap();
        let values = oml_plugin_config::load_settings(&paths, &first.manifest).unwrap();
        let mut changed = values.clone();
        changed.insert("precision".into(), oml_plugin_sdk::settings::Value::Integer(12));
        oml_plugin_config::save_settings(&paths, &first.manifest, &values, &changed).unwrap();
        manifest.version = "0.2.0".into();
        fs::write(source.join("plugin.ron"), oml_config::encode(&manifest).unwrap()).unwrap();
        fs::write(source.join(&manifest.executable), "version two").unwrap();
        let second_icon = crate::plugin_icon::test_png(16,16,255);
        fs::write(source.join(crate::plugin_icon::NAME), &second_icon).unwrap();
        let second = inspect(&source).unwrap();
        assert!(swap(&paths, &first.manifest, &second).unwrap());
        let root = paths.config.join("plugins");
        assert_eq!(Package::load(&root, &manifest.id).unwrap().manifest(), &second.manifest);
        assert_eq!(rollback_manifest(&paths, &manifest.id).unwrap(), first.manifest);
        assert_eq!(fs::read(root.join(&manifest.id).join(crate::plugin_icon::NAME)).unwrap(), second_icon);
        assert_eq!(fs::read(backup_path(&root,&manifest.id).join(crate::plugin_icon::NAME)).unwrap(), first_icon);
        assert_eq!(oml_plugin_config::load_settings(&paths, &second.manifest).unwrap(), changed);
        // A removed override must not silently disappear during an update.
        manifest.version = "0.3.0".into();
        manifest.settings.retain(|field| field.id != "precision");
        fs::write(source.join("plugin.ron"), oml_config::encode(&manifest).unwrap()).unwrap();
        assert!(swap(&paths, &second.manifest, &inspect(&source).unwrap()).is_err());
        assert_eq!(Package::load(&root, &manifest.id).unwrap().manifest(), &second.manifest);
        // Roll back the actual executable and keep enablement when grants suffice.
        change(&paths, &second.manifest, Change::Rollback).unwrap();
        assert_eq!(Package::load(&root, &manifest.id).unwrap().manifest(), &first.manifest);
        assert!(Approvals::load(&paths).unwrap().capabilities(&first.manifest).is_some());
        assert_eq!(fs::read(root.join(&manifest.id).join(crate::plugin_icon::NAME)).unwrap(),first_icon);
        manifest = first.manifest.clone();
        manifest.version = "0.4.0".into();
        manifest.capabilities.push(oml_plugin_sdk::manifest::Capability::OpenUrl);
        fs::write(source.join("plugin.ron"), oml_config::encode(&manifest).unwrap()).unwrap();
        let third = inspect(&source).unwrap();
        assert!(!swap(&paths, &first.manifest, &third).unwrap());
        assert!(Approvals::load(&paths).unwrap().capabilities(&manifest).is_none());
        change(&paths, &third.manifest, Change::Uninstall).unwrap();
        assert!(rollback_manifest(&paths, &manifest.id).is_none());
        assert!(!root.join(&manifest.id).exists());
    }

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
        fs::write(source.join("peer"), "replacement executable").unwrap();
        let replacement = inspect(&source).unwrap();
        assert!(!swap(&paths, &preview.manifest, &replacement).unwrap());
        let installed = paths.config.join("plugins").join(&preview.manifest.id);
        assert_eq!(fs::read_to_string(installed.join("peer")).unwrap(), "replacement executable");
        assert!(Approvals::load(&paths).unwrap().capabilities(&preview.manifest).is_none());
        change(&paths, &replacement.manifest, Change::Enable).unwrap();
        change(&paths, &replacement.manifest, Change::Rollback).unwrap();
        assert_eq!(fs::read_to_string(installed.join("peer")).unwrap(), "not a program");
        assert!(Approvals::load(&paths).unwrap().capabilities(&preview.manifest).is_none());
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
