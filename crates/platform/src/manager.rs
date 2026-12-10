//! Manager discovery is relative to the installed launcher, never PATH or a shell.
use std::{io, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::{Command, Stdio}};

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

/// Blocking; invoke on a worker or from a CLI process, never the GUI thread.
/// The Manager routes subsequent invocations to its existing window.
pub fn open(page: Page) -> io::Result<()> {
    let status = Command::new(executable()?)
        .arg(page.argument())
        .stdin(Stdio::null())
        .status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Manager exited with {status}"))) }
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
