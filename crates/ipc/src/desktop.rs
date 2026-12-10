//! Resolve the companion in a local installation or a development build.
use std::path::{Path, PathBuf};

pub const LAUNCHER: &str = "one-more-launcher";
pub const MANAGER: &str = "one-more-launcher-manager";
const LAUNCHER_APP: &str = "One More Launcher.app";
const MANAGER_APP: &str = "One More Launcher Manager.app";

pub fn companion(executable: &Path, target: &str) -> PathBuf {
    if let Some(contents) = executable.parent().and_then(Path::parent)
        && executable.parent().and_then(Path::file_name).is_some_and(|name| name == "MacOS")
        && contents.file_name().is_some_and(|name| name == "Contents")
        && let Some(bundle) = contents.parent()
    {
        if target == MANAGER && bundle.file_name().is_some_and(|name| name == LAUNCHER_APP) {
            return contents.join("Helpers").join(MANAGER_APP).join("Contents/MacOS").join(target);
        }
        if target == LAUNCHER && bundle.file_name().is_some_and(|name| name == MANAGER_APP)
            && let Some(parent) = bundle.parent()
        {
            if parent.file_name().is_some_and(|name| name == "Helpers")
                && let Some(outer_contents) = parent.parent()
                && outer_contents.file_name().is_some_and(|name| name == "Contents")
                && outer_contents.parent().and_then(Path::file_name).is_some_and(|name| name == LAUNCHER_APP)
            {
                return outer_contents.join("MacOS").join(target);
            }
            // Legacy standalone Manager can still resolve the launcher during migration.
            return parent.join(LAUNCHER_APP).join("Contents/MacOS").join(target);
        }
    }
    executable.with_file_name(target)
}

pub fn current_companion(target: &str) -> std::io::Result<PathBuf> {
    Ok(companion(&std::env::current_exe()?.canonicalize()?, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_bundle_resolves_each_companion() {
        let launcher = Path::new("/home/a/Applications/One More Launcher.app/Contents/MacOS/one-more-launcher");
        let manager = Path::new("/home/a/Applications/One More Launcher.app/Contents/Helpers/One More Launcher Manager.app/Contents/MacOS/one-more-launcher-manager");
        assert_eq!(companion(launcher, MANAGER), manager);
        assert_eq!(companion(manager, LAUNCHER), launcher);
    }

    #[test]
    fn legacy_standalone_manager_can_find_launcher() {
        let manager = Path::new("/home/a/Applications/One More Launcher Manager.app/Contents/MacOS/one-more-launcher-manager");
        let launcher = Path::new("/home/a/Applications/One More Launcher.app/Contents/MacOS/one-more-launcher");
        assert_eq!(companion(manager, LAUNCHER), launcher);
    }

    #[test]
    fn development_and_linux_keep_siblings() {
        for dir in ["/a path/target/release", "/home/a/.local/bin"] {
            let dir = Path::new(dir);
            assert_eq!(companion(&dir.join(LAUNCHER), MANAGER), dir.join(MANAGER));
            assert_eq!(companion(&dir.join(MANAGER), LAUNCHER), dir.join(LAUNCHER));
        }
    }
}
