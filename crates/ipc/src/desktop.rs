//! Resolve the companion in a local installation or a development build.
use std::path::{Path, PathBuf};

pub const LAUNCHER: &str = "one-more-launcher";
pub const MANAGER: &str = "one-more-launcher-manager";
const LAUNCHER_APP: &str = "One More Launcher.app";
const MANAGER_APP: &str = "One More Launcher Manager.app";

pub fn companion(executable: &Path, target: &str) -> PathBuf {
    let (own_app, target_app) = if target == MANAGER {
        (LAUNCHER_APP, MANAGER_APP)
    } else {
        (MANAGER_APP, LAUNCHER_APP)
    };
    if let Some(bundle) = executable.parent().and_then(Path::parent).and_then(Path::parent)
        && bundle.file_name().is_some_and(|name| name == own_app)
        && executable.parent().and_then(Path::file_name).is_some_and(|name| name == "MacOS")
        && executable.parent().and_then(Path::parent).and_then(Path::file_name).is_some_and(|name| name == "Contents")
        && let Some(parent) = bundle.parent()
    {
        return parent.join(target_app).join("Contents/MacOS").join(target);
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
    fn separate_bundles_resolve_each_other() {
        let launcher = Path::new("/home/a/Applications/One More Launcher.app/Contents/MacOS/one-more-launcher");
        let manager = Path::new("/home/a/Applications/One More Launcher Manager.app/Contents/MacOS/one-more-launcher-manager");
        assert_eq!(companion(launcher, MANAGER), manager);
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
