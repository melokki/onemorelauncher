//! Native application discovery and launch. No background indexing service.
use oml_core::Application;
use std::{path::Path, process::{Command, Stdio}};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    pub applications: Vec<Application>,
    pub warnings: usize,
}

pub fn discover() -> Catalogue {
    #[cfg(target_os = "macos")]
    { macos::discover() }
    #[cfg(target_os = "linux")]
    { linux::discover() }
}

/// The target is a discovered bundle/desktop file, never the typed search string.
/// Let the operating system interpret launch metadata, quoting and field codes.
pub fn launch(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.exists() {
        return Err("Application is no longer available".into());
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-a").arg(path);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("gio");
        command.arg("launch").arg(path);
        command
    };
    let status = command.stdin(Stdio::null()).stdout(Stdio::null()).status()
        .map_err(|error| format!("Cannot start desktop launcher: {error}"))?;
    if status.success() { Ok(()) } else { Err(format!("Desktop launcher returned {status}")) }
}

fn children(path: &Path, warnings: &mut usize) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    match std::fs::read_dir(path) {
        Ok(entries) => for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(_) => *warnings += 1,
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(_) => *warnings += 1,
    }
    paths.sort();
    paths
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_icon_name(path: &Path) -> Option<String> {
    linux::icon_name(path)
}

/// The runtime already checks the plugin grant; independently limit the host
/// effect to HTTP(S) URLs and pass the URL as a single non-shell argument.
fn validate_url(url: &str) -> Result<(), String> {
    let authority = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || url.len() > 8192
        || url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err("Invalid HTTP(S) URL".into());
    }
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    validate_url(url)?;
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    let status = command.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).status().map_err(|error| error.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("URL opener returned {status}")) }
}

#[cfg(test)]
mod url_tests {
    use super::validate_url;
    #[test]
    fn restricts_host_url_effects() {
        assert!(validate_url("https://example.org/path?q=rust").is_ok());
        for url in ["file:///tmp/test", "https://", "https:///path", "https://user@example.org", "https://example.org/with space", "https://example.org/\npath"] {
            assert!(validate_url(url).is_err(), "{url:?}");
        }
    }
}
