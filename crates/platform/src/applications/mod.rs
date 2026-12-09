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
