//! Manager discovery is relative to the installed launcher, never PATH or a shell.
use std::{io, os::unix::{fs::PermissionsExt, process::CommandExt}, path::{Path, PathBuf}, process::{Command, Stdio}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Settings,
    Marketplace,
}

impl Page {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "settings" => Some(Self::Settings),
            "marketplace" => Some(Self::Marketplace),
            _ => None,
        }
    }

    pub fn argument(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Marketplace => "marketplace",
        }
    }
}

fn sibling(executable: &Path) -> PathBuf {
    executable.with_file_name("one-more-launcher-manager")
}

pub fn executable() -> io::Result<PathBuf> {
    let path = sibling(&std::env::current_exe()?);
    if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("Manager not installed at {}. Build or reinstall the companion Manager.", path.display())));
    }
    Ok(path)
}

fn spawn(page: Page) -> io::Result<std::process::Child> {
    Command::new(executable()?)
        .arg(page.argument())
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The tray worker waits to reap the child without tying it to a terminal.
pub fn open(page: Page) -> io::Result<()> {
    let status = spawn(page)?.wait()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Manager exited with {status}"))) }
}

/// A short-lived CLI process returns immediately; the desktop process is independent.
/// Successful spawn does not prove the Manager has painted a window.
pub fn open_detached(page: Page) -> io::Result<()> {
    // The calling CLI exits immediately, so the OS adopts/reaps the child.
    let _child = spawn(page)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manager_path_is_a_sibling() {
        assert_eq!(sibling(Path::new("/a path/one-more-launcher")), Path::new("/a path/one-more-launcher-manager"));
    }

    #[test]
    fn manager_pages_are_allowlisted() {
        for page in [Page::Settings, Page::Marketplace] {
            assert_eq!(Page::parse(page.argument()), Some(page));
        }
        assert_eq!(Page::parse("settings; something"), None);
    }
}
