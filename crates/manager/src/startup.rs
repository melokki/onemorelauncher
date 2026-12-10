//! Per-user login registration. No service is loaded into the current session.
use std::{fs, io, os::unix::fs::{OpenOptionsExt, PermissionsExt}, os::unix::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use oml_ipc::{Command as IpcCommand, ipc::{Endpoint, Instance}};
use std::io::Write;

fn home() -> io::Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("HOME must be absolute"))
}

fn installed_launcher() -> io::Result<PathBuf> {
    Ok(home()?.join(".local/bin/oml"))
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn installed() -> bool {
    installed_launcher().is_ok_and(|p| executable(&p) && executable(&p.with_file_name("oml-manager")))
}

struct Entry { path: PathBuf, content: String, legacy_content: Option<String> }

impl Entry {
    fn current() -> io::Result<Self> {
        let launcher = installed_launcher()?;
        let path = if cfg!(target_os = "macos") {
            home()?.join("Library/LaunchAgents/local.one-more-launcher.plist")
        } else {
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
                .unwrap_or(home()?.join(".config")).join("autostart/one-more-launcher.desktop")
        };
        let content = entry_content(&launcher, cfg!(target_os = "macos"))?;
        let legacy_content = entry_content(&launcher.with_file_name("one-more-launcher"), cfg!(target_os = "macos"))?;
        Ok(Self { path, content, legacy_content: Some(legacy_content) })
    }

    fn exists(&self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
            Ok(m) if m.is_file() && (m.len() == self.content.len() as u64 || self.legacy_content.as_ref().is_some_and(|s| m.len() == s.len() as u64)) => {
                let bytes = fs::read(&self.path)?;
                if bytes == self.content.as_bytes() || self.legacy_content.as_ref().is_some_and(|s| bytes == s.as_bytes()) {
                    Ok(true)
                } else {
                    Err(io::Error::other(format!("Unrecognized login entry at {}; not modifying it", self.path.display())))
                }
            }
            Ok(_) => Err(io::Error::other(format!("Unrecognized login entry at {}; not modifying it", self.path.display()))),
        }
    }

    fn set(&self, enabled: bool) -> io::Result<()> {
        let exists = self.exists()?;
        if enabled == exists { return Ok(()); }
        if !enabled { return fs::remove_file(&self.path); }
        let dir = self.path.parent().ok_or_else(|| io::Error::other("missing entry directory"))?;
        fs::create_dir_all(dir)?;
        // Create-only publication: never overwrite a user-created login entry.
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let temp = dir.join(format!(".oml-{}-{nonce}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
        let result = (|| {
            file.write_all(self.content.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::hard_link(&temp, &self.path)
        })();
        let _ = fs::remove_file(temp);
        result
    }
}

pub fn registered() -> io::Result<bool> { Entry::current()?.exists() }

pub fn set_registered(enabled: bool) -> io::Result<()> {
    if enabled && !installed() {
        return Err(io::Error::other("Install both executables first with just install-local. Login entries must not point into a build directory."));
    }
    Entry::current()?.set(enabled)
}

fn entry_content(launcher: &Path, mac: bool) -> io::Result<String> {
    let path = launcher.to_str().filter(|p| !p.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other("login executable path must be UTF-8 without control characters"))?;
    if mac {
        let escaped = path.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>local.one-more-launcher</string>\n<key>ProgramArguments</key><array><string>{escaped}</string><string>start</string></array>\n<key>RunAtLoad</key><true/>\n<key>LimitLoadToSessionType</key><string>Aqua</string>\n</dict></plist>\n"))
    } else {
        // Restrict uncommon paths rather than risking incorrect Desktop Entry field expansion.
        if !path.is_ascii() || path.contains(['"', '\\', '$', '`', '%']) {
            return Err(io::Error::other("Login startup on Linux currently requires an ASCII path without quotes, backslashes, dollar signs, backticks or percent signs"));
        }
        Ok(format!("[Desktop Entry]\nType=Application\nName=One More Launcher\nExec=\"{path}\" start\nTerminal=false\n"))
    }
}

/// Start the companion launcher without tying its lifetime to the Manager window.
/// Called only on an explicit user action, on a short-lived Manager worker.
pub fn start_now() -> Result<String, String> {
    let endpoint = Endpoint::for_user().map_err(|e| e.to_string())?;
    if matches!(endpoint.acquire(false).map_err(|e| e.to_string())?, Instance::Existing) {
        endpoint.send(IpcCommand::Status).map_err(|e| e.to_string())?;
        return Ok("Launcher already running.".into());
    }
    let path = oml_ipc::desktop::current_companion(oml_ipc::desktop::LAUNCHER).map_err(|e| e.to_string())?;
    if !executable(&path) { return Err("Companion launcher not installed. Run just build or just install-local.".into()); }
    let mut child = Command::new(path).arg("start").process_group(0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if matches!(endpoint.acquire(false).map_err(|e| e.to_string())?, Instance::Existing) && endpoint.send(IpcCommand::Status).is_ok() {
            // Reap the child if it was a racing secondary invocation. Otherwise it
            // remains independent of the Manager; it will be reparented on exit.
            let _ = child.try_wait();
            return Ok("Launcher is responding. Try your activation shortcut.".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("Launcher exited before becoming responsive ({status}). Run it from a terminal for diagnostics."));
        }
        if Instant::now() >= deadline { return Err("Launcher start could not be confirmed. Refresh or run it from a terminal; it may still be starting.".into()); }
        std::thread::sleep(Duration::from_millis(75));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_entries_start_only_the_launcher() {
        let mac = entry_content(Path::new("/a & b/oml"), true).unwrap();
        assert!(mac.contains("/a &amp; b/oml</string><string>start"));
        assert!(!mac.contains("KeepAlive"));
        let linux = entry_content(Path::new("/a b/oml"), false).unwrap();
        assert!(linux.contains("Exec=\"/a b/oml\" start\n"));
        assert!(entry_content(Path::new("/a%f/b"), false).is_err());
        assert!(entry_content(Path::new("/a\nb"), true).is_err());
    }
    #[test]
    fn registration_is_idempotent_and_preserves_foreign_files() {
        let dir = std::env::temp_dir().join(format!("oml-login-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let entry = Entry { path: dir.join("login"), content: "owned".into(), legacy_content: Some("legacy-owned".into()) };
        entry.set(true).unwrap();
        entry.set(true).unwrap();
        assert!(entry.exists().unwrap());
        entry.set(false).unwrap();
        entry.set(false).unwrap();
        assert!(!entry.exists().unwrap());
        fs::write(&entry.path, "legacy-owned").unwrap();
        assert!(entry.exists().unwrap());
        entry.set(true).unwrap();
        assert_eq!(fs::read_to_string(&entry.path).unwrap(), "legacy-owned");
        entry.set(false).unwrap();
        fs::write(&entry.path, "foreign").unwrap();
        assert!(entry.set(true).is_err());
        assert!(entry.set(false).is_err());
        assert_eq!(fs::read_to_string(&entry.path).unwrap(), "foreign");
        fs::remove_file(&entry.path).unwrap();
        let foreign = dir.join("foreign");
        fs::write(&foreign, "owned").unwrap();
        std::os::unix::fs::symlink(&foreign, &entry.path).unwrap();
        assert!(entry.set(false).is_err());
        assert_eq!(fs::read_to_string(foreign).unwrap(), "owned");
        fs::remove_dir_all(dir).unwrap();
    }
}
