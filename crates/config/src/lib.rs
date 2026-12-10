//! Shared, GUI-independent configuration and local storage primitives.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fs::{self, DirBuilder, File, OpenOptions}, io::{self, Read, Write}, os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

pub const VERSION: u32 = 1;
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config: PathBuf,
    pub state: PathBuf,
}

impl Paths {
    pub fn for_user() -> io::Result<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        #[cfg(target_os = "macos")]
        let (config, state) = {
            let base = home.ok_or_else(|| io::Error::other("HOME must be absolute"))?.join("Library/Application Support");
            (base.clone(), base)
        };
        #[cfg(not(target_os = "macos"))]
        let (config, state) = {
            let resolve = |key, fallback| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute())
                .or_else(|| home.as_ref().map(|p| p.join(fallback)))
                .ok_or_else(|| io::Error::other("no absolute configuration/state directory available"));
            (resolve("XDG_CONFIG_HOME", ".config")?, resolve("XDG_STATE_HOME", ".local/state")?)
        };
        Ok(Self { config: config.join("one-more-launcher"), state: state.join("one-more-launcher") })
    }

    pub fn preferences(&self) -> PathBuf { self.config.join("config.ron") }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub version: u32,
    pub general: General,
    pub appearance: Appearance,
    pub shortcuts: Shortcuts,
    pub search: SearchPreferences,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { version: VERSION, general: General::default(), appearance: Appearance::default(), shortcuts: Shortcuts::default(), search: SearchPreferences::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub launch_at_login: bool,
    pub show_tray_icon: bool,
    pub dismiss_on_focus_loss: bool,
    pub onboarding_completed: bool,
}
impl Default for General {
    fn default() -> Self { Self { launch_at_login: false, show_tray_icon: true, dismiss_on_focus_loss: true, onboarding_completed: false } }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance { pub theme: String }
impl Default for Appearance {
    fn default() -> Self { Self { theme: "forgejo-dark".into() } }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    pub toggle_launcher: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_commands: Vec<CommandShortcut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandShortcut {
    pub plugin: String,
    pub command: String,
    pub shortcut: String,
}

impl Shortcuts {
    pub fn command(&self, plugin: &str, command: &str) -> Option<&str> {
        self.plugin_commands.iter().find(|entry| entry.plugin == plugin && entry.command == command).map(|entry| entry.shortcut.as_str())
    }

    pub fn set_command(&mut self, plugin: String, command: String, shortcut: Option<String>) {
        self.plugin_commands.retain(|entry| entry.plugin != plugin || entry.command != command);
        if let Some(shortcut) = shortcut { self.plugin_commands.push(CommandShortcut { plugin, command, shortcut }); }
    }
}
impl Default for Shortcuts {
    fn default() -> Self { Self { toggle_launcher: "ctrl+shift+space".into(), plugin_commands: Vec::new() } }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchPreferences { pub personalized_ranking: bool }
impl Default for SearchPreferences {
    fn default() -> Self { Self { personalized_ranking: true } }
}

impl Preferences {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != VERSION { return Err(io::Error::other("unsupported preferences version")); }
        let theme = &self.appearance.theme;
        if theme.len() > 4096 || theme.contains('\0') || (!matches!(theme.as_str(), "forgejo-dark" | "forgejo-light") && !Path::new(theme).is_absolute()) {
            return Err(io::Error::other("theme must be forgejo-dark, forgejo-light or an absolute theme path"));
        }
        let shortcut = &self.shortcuts.toggle_launcher;
        if shortcut.trim().is_empty() || shortcut.len() > 128 || shortcut.chars().any(char::is_control) {
            return Err(io::Error::other("invalid activation shortcut"));
        }
        let mut targets = std::collections::HashSet::new();
        let valid_id = |id: &str| !id.is_empty() && id.len() <= 128 && id.split('.').all(|segment| {
            !segment.is_empty() && segment.as_bytes()[0].is_ascii_lowercase()
                && segment.as_bytes()[segment.len() - 1].is_ascii_alphanumeric()
                && segment.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
        if self.shortcuts.plugin_commands.len() > 64 || self.shortcuts.plugin_commands.iter().any(|entry| {
            !valid_id(&entry.plugin) || !valid_id(&entry.command) || !targets.insert((&entry.plugin, &entry.command))
                || entry.shortcut.trim().is_empty() || entry.shortcut.len() > 128 || entry.shortcut.chars().any(char::is_control)
        }) { return Err(io::Error::other("invalid or duplicate plugin command shortcut")); }
        Ok(())
    }

    pub fn load(paths: &Paths) -> io::Result<Self> {
        let value: Self = match read_private(&paths.preferences()) {
            Ok(content) => decode(&content)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e),
        };
        value.validate()?;
        Ok(value)
    }

    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        self.validate()?;
        write_atomic(&paths.preferences(), &encode(self)?)
    }

    /// First launch creates defaults without replacing an existing file.
    pub fn initialize(paths: &Paths) -> io::Result<Self> {
        match read_private(&paths.preferences()) {
            Ok(content) => {
                let prefs: Self = decode(&content)?;
                prefs.validate()?;
                Ok(prefs)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let defaults = Self::default();
                match write_new(&paths.preferences(), &encode(&defaults)?) {
                    Ok(()) => Ok(defaults),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Self::load(paths),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }
}

pub fn decode<T: DeserializeOwned>(content: &str) -> io::Result<T> {
    ron::from_str(content).map_err(io::Error::other)
}
pub fn encode<T: Serialize>(value: &T) -> io::Result<String> {
    ron::ser::to_string_pretty(value, ron::ser::PrettyConfig::default()).map_err(io::Error::other)
}

pub fn private_directory(directory: &Path) -> io::Result<()> {
    if let Some(parent) = directory.parent() { fs::create_dir_all(parent)?; }
    match DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {},
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "configuration/state directory must be private (0700) and not a symlink"));
    }
    Ok(())
}

pub fn read_private(path: &Path) -> io::Result<String> {
    private_directory(path.parent().ok_or_else(|| io::Error::other("missing parent directory"))?)?;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 || metadata.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("configuration/state file must be a private regular file within the size limit"));
    }
    read_bounded(path)
}

pub fn read_bounded(path: &Path) -> io::Result<String> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES { return Err(io::Error::other("expected a regular file within the size limit")); }
    let mut content = String::new();
    File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_string(&mut content)?;
    if content.len() as u64 > MAX_FILE_BYTES { return Err(io::Error::other("file exceeds size limit")); }
    Ok(content)
}

pub fn write_atomic(path: &Path, content: &str) -> io::Result<()> { write(path, content, false, true) }
pub fn write_new(path: &Path, content: &str) -> io::Result<()> { write(path, content, true, true) }

fn write(path: &Path, content: &str, create_only: bool, private: bool) -> io::Result<()> {
    if content.len() as u64 > MAX_FILE_BYTES { return Err(io::Error::other("file exceeds size limit")); }
    let directory = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if private { private_directory(directory)?; }
    match fs::symlink_metadata(path) {
        Ok(_) if create_only => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination exists")),
        Ok(meta) if !meta.is_file() => return Err(io::Error::other("destination is not a regular file")),
        Ok(_) => {},
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e),
    }
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temporary = directory.join(format!(".oml-{}-{nonce}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if create_only { fs::hard_link(&temporary, path)?; } else { fs::rename(&temporary, path)?; }
        Ok(())
    })();
    let _ = fs::remove_file(&temporary);
    result
}

pub mod theme;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
            Self(std::env::temp_dir().join(format!("oml-config-{}-{nonce}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
        }
        fn paths(&self) -> Paths { Paths { config: self.0.join("config"), state: self.0.join("state") } }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn plugin_shortcuts_round_trip_without_changing_launcher_binding() {
        let temp = Temp::new();
        let paths = temp.paths();
        let mut prefs = Preferences::initialize(&paths).unwrap();
        let main = prefs.shortcuts.toggle_launcher.clone();
        prefs.shortcuts.set_command("org.example.fixture".into(), "schedule".into(), Some("ctrl+super+c".into()));
        prefs.save(&paths).unwrap();
        let mut loaded = Preferences::load(&paths).unwrap();
        assert_eq!(loaded.shortcuts.toggle_launcher, main);
        assert_eq!(loaded.shortcuts.command("org.example.fixture", "schedule"), Some("ctrl+super+c"));
        loaded.shortcuts.set_command("org.example.fixture".into(), "schedule".into(), None);
        assert!(loaded.shortcuts.plugin_commands.is_empty());
    }

    #[test]
    fn duplicate_targets_and_invalid_bindings_are_rejected() {
        let mut prefs = Preferences::default();
        let entry = CommandShortcut { plugin: "org.example.fixture".into(), command: "schedule".into(), shortcut: "ctrl+super+c".into() };
        prefs.shortcuts.plugin_commands = vec![entry.clone(), entry];
        assert!(prefs.validate().is_err());
        let _ = prefs.shortcuts.plugin_commands.pop();
        prefs.shortcuts.plugin_commands[0].command = "../invalid".into();
        assert!(prefs.validate().is_err());
    }

    #[test]
    fn defaults_round_trip_and_existing_config_is_retained() {
        let temp = Temp::new();
        let paths = temp.paths();
        let mut prefs = Preferences::initialize(&paths).unwrap();
        assert_eq!(prefs, Preferences::default());
        prefs.appearance.theme = "forgejo-light".into();
        prefs.search.personalized_ranking = false;
        prefs.save(&paths).unwrap();
        assert_eq!(Preferences::initialize(&paths).unwrap(), prefs);
        assert_eq!(fs::metadata(paths.preferences()).unwrap().permissions().mode() & 0o777, 0o600);
    }
    #[test]
    fn invalid_versions_and_corrupt_files_are_not_overwritten() {
        let temp = Temp::new();
        let paths = temp.paths();
        write_new(&paths.preferences(), "(version: 99,)").unwrap();
        assert!(Preferences::initialize(&paths).is_err());
        assert_eq!(read_private(&paths.preferences()).unwrap(), "(version: 99,)");
        write_atomic(&paths.preferences(), "not valid RON [").unwrap();
        assert!(Preferences::load(&paths).is_err());
        assert_eq!(read_private(&paths.preferences()).unwrap(), "not valid RON [");
    }
    #[test]
    fn missing_fields_default_and_unknown_fields_fail() {
        let prefs: Preferences = decode("(version: 1, general: (dismiss_on_focus_loss: false,))").unwrap();
        assert!(!prefs.general.dismiss_on_focus_loss);
        assert!(prefs.general.show_tray_icon);
        assert!(decode::<Preferences>("(unknown: true,)").is_err());
        let mut invalid = Preferences::default();
        invalid.appearance.theme = "relative.ron".into();
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn theme_conversion_retains_source_and_refuses_overwrite() {
        let temp = Temp::new();
        private_directory(&temp.0).unwrap();
        let legacy = include_str!("../../../themes/forgejo-dark.toml");
        let source = temp.0.join("custom.toml");
        write_new(&source, legacy).unwrap();
        let destination = theme::ThemeFile::migrate_toml(&source).unwrap();
        assert_eq!(read_private(&source).unwrap(), legacy);
        assert_eq!(theme::ThemeFile::load(&destination).unwrap().background, "#171b1e");
        assert!(theme::ThemeFile::migrate_toml(&source).is_err());
    }
    #[test]
    fn symlink_destinations_rejected() {
        let temp = Temp::new();
        private_directory(&temp.0).unwrap();
        let target = temp.0.join("original");
        let alias = temp.0.join("alias");
        write_new(&target, "original").unwrap();
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        assert!(read_private(&alias).is_err());
        assert!(write_atomic(&alias, "changed").is_err());
        assert_eq!(read_private(&target).unwrap(), "original");
    }
}
