//! Manager discovery is relative to the installed launcher, never PATH or a shell.
use std::{io, os::unix::{fs::PermissionsExt, process::CommandExt}, path::PathBuf, process::{Command, Stdio}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Settings,
    Marketplace,
    About,
}

impl Page {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "settings" => Some(Self::Settings),
            "marketplace" | "extensions" => Some(Self::Marketplace),
            "about" => Some(Self::About),
            _ => None,
        }
    }

    pub fn argument(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Marketplace => "marketplace",
            Self::About => "about",
        }
    }
}

pub fn executable() -> io::Result<PathBuf> {
    let path = oml_ipc::desktop::current_companion(oml_ipc::desktop::MANAGER)?;
    if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("Manager not installed at {}. Build or reinstall the companion Manager.", path.display())));
    }
    Ok(path)
}

#[cfg(target_os = "macos")]
fn open_bundle(page: Page, path: &std::path::Path) -> io::Result<bool> {
    use oml_ipc::{Command as IpcCommand, ipc::{Endpoint, Instance}};
    let Some(bundle) = path.parent().and_then(std::path::Path::parent).and_then(std::path::Path::parent)
        .filter(|bundle| bundle.file_name().is_some_and(|name| name == "One More Launcher Manager.app")) else { return Ok(false); };
    let endpoint = Endpoint::for_manager()?;
    if matches!(endpoint.acquire(false)?, Instance::Existing) {
        endpoint.send(match page {
            Page::Settings => IpcCommand::ShowSettings,
            Page::Marketplace => IpcCommand::ShowMarketplace,
            Page::About => IpcCommand::ShowAbout,
        })?;
    } else {
        // Launch the inner app explicitly, rather than asking LaunchServices to open the outer agent.
        let status = Command::new("/usr/bin/open").arg("-n").arg("-a").arg(bundle)
            .arg("--args").arg(page.argument()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        if !status.success() { return Err(io::Error::other(format!("Manager launch failed ({status})"))); }
    }
    Ok(true)
}

fn spawn(page: Page, path: PathBuf) -> io::Result<std::process::Child> {
    Command::new(path)
        .arg(page.argument())
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The tray worker waits to reap the child without tying it to a terminal.
pub fn open(page: Page) -> io::Result<()> {
    let path = executable()?;
    #[cfg(target_os = "macos")]
    if open_bundle(page, &path)? { return Ok(()); }
    let status = spawn(page, path)?.wait()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Manager exited with {status}"))) }
}

/// A short-lived CLI process returns immediately; the desktop process is independent.
/// Successful spawn does not prove the Manager has painted a window.
pub fn open_detached(page: Page) -> io::Result<()> {
    // The calling CLI exits immediately, so the OS adopts/reaps the child.
    let path = executable()?;
    #[cfg(target_os = "macos")]
    if open_bundle(page, &path)? { return Ok(()); }
    let _child = spawn(page, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manager_pages_are_allowlisted() {
        for page in [Page::Settings, Page::Marketplace, Page::About] {
            assert_eq!(Page::parse(page.argument()), Some(page));
        }
        assert_eq!(Page::parse("settings; something"), None);
    }
}
