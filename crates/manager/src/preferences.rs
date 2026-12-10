//! Manager-side preference transactions. No desktop or launcher dependencies.
use oml_config::{Paths, Preferences, read_private, write_atomic};
use oml_design_system::LauncherTheme;
use oml_ipc::{Command, ipc::{Endpoint, Instance, Reply}};
use std::io;

#[derive(Debug, Clone)]
pub enum Edit {
    Tray(bool),
    Dismiss(bool),
    Ranking(bool),
    Theme(String),
    Shortcut(String),
    PluginShortcut(String, String, Option<String>),
    Login(bool),
    CompleteOnboarding,
}

impl Edit {
    fn apply(self, prefs: &mut Preferences) {
        match self {
            Self::Login(value) => prefs.general.launch_at_login = value,
            Self::CompleteOnboarding => prefs.general.onboarding_completed = true,
            Self::Tray(value) => prefs.general.show_tray_icon = value,
            Self::Dismiss(value) => prefs.general.dismiss_on_focus_loss = value,
            Self::Ranking(value) => prefs.search.personalized_ranking = value,
            Self::Theme(value) => prefs.appearance.theme = value.trim().to_owned(),
            Self::Shortcut(value) => prefs.shortcuts.toggle_launcher = value.trim().to_owned(),
            Self::PluginShortcut(plugin, command, value) => prefs.shortcuts.set_command(plugin, command, value),
        }
    }
}

/// Built-in themes are selected by cards, not entered as file paths.
pub fn custom_theme_input(theme: &str) -> &str {
    if matches!(theme, "forgejo-dark" | "forgejo-light") { "" } else { theme }
}

pub fn custom_theme_valid(value: &str) -> bool {
    let value = value.trim();
    value.len() <= 4096 && !value.contains('\0') && std::path::Path::new(value).is_absolute()
}

pub fn save(expected: &Preferences, edit: Edit) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    if matches!(&edit, Edit::Login(_) | Edit::CompleteOnboarding) {
        return save_manager_preference(&paths, expected, edit);
    }
    let endpoint = Endpoint::for_user().map_err(|e| e.to_string())?;
    let connected = match endpoint.acquire(false).map_err(|e| e.to_string())? {
        Instance::Existing => true,
        Instance::Absent => false,
        Instance::Primary(_) => unreachable!("client-only endpoint"),
    };
    if matches!(&edit, Edit::Shortcut(_) | Edit::PluginShortcut(..)) && (!cfg!(target_os = "macos") || !connected) {
        return Err("Start the launcher on macOS to validate a new shortcut. Linux shortcuts are managed by your desktop.".into());
    }
    if let Edit::PluginShortcut(plugin, command, Some(_)) = &edit
        && !oml_plugin_config::shortcut_eligible(&paths, plugin, command) {
        return Err("Enable the extension and review its command before assigning a shortcut.".into());
    }
    if connected {
        endpoint.send(Command::Status).map_err(|e| format!("Launcher not responsive; no settings changed: {e}"))?;
    }
    let mut next = expected.clone();
    edit.apply(&mut next);
    next.validate().map_err(|e| e.to_string())?;
    LauncherTheme::from_preference(&next.appearance.theme)?;
    transact(&paths, expected, &next, || {
        if connected { endpoint.send_reply(Command::ApplyPreferences).map(Some) }
        else {
            // Recheck in case the daemon started during the save.
            match endpoint.acquire(false)? {
                Instance::Existing => endpoint.send_reply(Command::ApplyPreferences).map(Some),
                Instance::Absent => Ok(None),
                Instance::Primary(_) => unreachable!("client-only endpoint"),
            }
        }
    })
}

/// These two fields are owned by Manager, and have no live daemon behaviour.
fn save_manager_preference(paths: &Paths, expected: &Preferences, edit: Edit) -> Result<String, String> {
    let current = Preferences::load(paths).map_err(|e| e.to_string())?;
    if &current != expected { return Err("Settings changed outside Manager. Review the refreshed values and try again.".into()); }
    let mut next = current.clone();
    let login = match &edit { Edit::Login(value) => Some(*value), _ => None };
    edit.apply(&mut next);
    next.validate().map_err(|e| e.to_string())?;
    if let Some(enabled) = login {
        let previous = crate::startup::registered().map_err(|e| e.to_string())?;
        crate::startup::set_registered(enabled).map_err(|e| e.to_string())?;
        if let Err(error) = next.save(paths) {
            // Revert our login entry if persistence fails. Never claim success on partial failure.
            if let Err(rollback) = crate::startup::set_registered(previous) {
                return Err(format!("Settings save failed: {error}; login entry rollback failed: {rollback}. Review startup settings."));
            }
            return Err(format!("Settings save failed: {error}. Previous login entry restored."));
        }
        return Ok(if enabled { "Login entry created. Applies at your next sign-in, subject to desktop permissions." } else { "Login entry removed. The current launcher keeps running." }.into());
    }
    next.save(paths).map_err(|e| e.to_string())?;
    Ok("Setup complete. You can replay it from General settings.".into())
}

fn transact(paths: &Paths, expected: &Preferences, next: &Preferences,
    reload: impl FnOnce() -> io::Result<Option<Reply>>) -> Result<String, String> {
    let current = Preferences::load(paths).map_err(|e| e.to_string())?;
    if &current != expected { return Err("Settings changed outside Manager. Review the refreshed values and try again.".into()); }
    if next == expected { return Ok("No changes needed.".into()); }
    let original = match read_private(&paths.preferences()) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    next.save(paths).map_err(|e| e.to_string())?;
    match reload() {
        Ok(Some(Reply::Accepted)) => Ok("Saved and applied to launcher.".into()),
        Ok(None) => Ok("Saved locally. Applies when launcher starts.".into()),
        Ok(Some(Reply::Rejected)) => {
            // Explicit rejection guarantees this request did not commit live state.
            // Don't overwrite a newer external edit.
            if Preferences::load(paths).as_ref().is_ok_and(|prefs| prefs == next) {
                let restore = match original {
                    Some(raw) => write_atomic(&paths.preferences(), &raw),
                    None => std::fs::remove_file(paths.preferences()),
                };
                restore.map_err(|e| format!("Launcher rejected change; restoring saved settings failed: {e}. Check config.ron."))?;
                Err("Launcher rejected the change (invalid or unavailable shortcut/tray, or busy). Previous settings restored. See launcher output for details.".into())
            } else {
                Err("Launcher rejected the change, but settings changed externally. Review config.ron; no rollback attempted.".into())
            }
        }
        Ok(Some(Reply::Unknown)) => Err("Saved locally, but launcher acknowledgement timed out. Live state is uncertain; reload configuration from the tray or restart. No automatic rollback.".into()),
        Err(e) => Err(format!("Saved locally, but live application could not be confirmed: {e}. Reload or restart to reconcile. No automatic rollback.")),
    }
}

pub fn reset_history() -> Result<String, String> {
    let endpoint = Endpoint::for_user().map_err(|e| e.to_string())?;
    if !matches!(endpoint.acquire(false).map_err(|e| e.to_string())?, Instance::Existing) {
        return Err("Start the launcher before clearing its history.".into());
    }
    endpoint.send(Command::ClearUsageHistory).map_err(|e| format!("History reset could not be confirmed: {e}"))?;
    Ok("Application usage history cleared.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Temp(Paths);
    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("oml-prefs-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            Self(Paths { config: dir.clone(), state: dir })
        }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0.config); } }

    #[test]
    fn custom_theme_field_accepts_only_absolute_paths() {
        assert_eq!(custom_theme_input("forgejo-dark"), "");
        assert_eq!(custom_theme_input("forgejo-light"), "");
        assert_eq!(custom_theme_input("/tmp/theme.ron"), "/tmp/theme.ron");
        for invalid in ["", "forgejo-dark", "theme.ron", "~/theme.ron", "/tmp/\0theme.ron"] {
            assert!(!custom_theme_valid(invalid));
        }
        assert!(custom_theme_valid(" /tmp/theme.ron "));
        assert!(custom_theme_valid("/tmp/legacy.toml"));
    }

    #[test]
    fn transport_failure_keeps_candidate_for_reconciliation() {
        let t = Temp::new();
        let old = Preferences::initialize(&t.0).unwrap();
        let mut next = old.clone();
        Edit::Tray(false).apply(&mut next);
        assert!(transact(&t.0, &old, &next, || Err(io::Error::other("disconnected"))).is_err());
        assert_eq!(Preferences::load(&t.0).unwrap(), next);
    }

    #[test]
    fn completing_onboarding_preserves_existing_preferences() {
        let t = Temp::new();
        let mut old = Preferences::initialize(&t.0).unwrap();
        old.appearance.theme = "forgejo-light".into();
        old.search.personalized_ranking = false;
        old.save(&t.0).unwrap();
        assert!(save_manager_preference(&t.0, &old, Edit::CompleteOnboarding).is_ok());
        let mut expected = old.clone();
        expected.general.onboarding_completed = true;
        assert_eq!(Preferences::load(&t.0).unwrap(), expected);
        assert!(save_manager_preference(&t.0, &old, Edit::CompleteOnboarding).is_err());
        assert!(save_manager_preference(&t.0, &expected, Edit::CompleteOnboarding).is_ok());
        assert_eq!(Preferences::load(&t.0).unwrap(), expected);
    }
    #[test]
    fn rejected_change_restores_previous_bytes() {
        let t = Temp::new();
        let old = Preferences::initialize(&t.0).unwrap();
        let raw = read_private(&t.0.preferences()).unwrap();
        let mut next = old.clone();
        Edit::Ranking(false).apply(&mut next);
        assert!(transact(&t.0, &old, &next, || Ok(Some(Reply::Rejected))).is_err());
        assert_eq!(read_private(&t.0.preferences()).unwrap(), raw);
    }
    #[test]
    fn accepted_and_offline_edits_persist() {
        let t = Temp::new();
        let old = Preferences::initialize(&t.0).unwrap();
        let mut next = old.clone();
        Edit::Dismiss(false).apply(&mut next);
        assert!(transact(&t.0, &old, &next, || Ok(Some(Reply::Accepted))).is_ok());
        let mut later = next.clone();
        Edit::Ranking(false).apply(&mut later);
        assert!(transact(&t.0, &next, &later, || Ok(None)).is_ok());
        assert_eq!(Preferences::load(&t.0).unwrap(), later);
    }
    #[test]
    fn ambiguous_ack_keeps_saved_candidate() {
        let t = Temp::new();
        let old = Preferences::initialize(&t.0).unwrap();
        let mut next = old.clone();
        Edit::Tray(false).apply(&mut next);
        assert!(transact(&t.0, &old, &next, || Ok(Some(Reply::Unknown))).is_err());
        assert_eq!(Preferences::load(&t.0).unwrap(), next);
    }
    #[test]
    fn stale_snapshot_does_not_overwrite_newer_settings() {
        let t = Temp::new();
        let old = Preferences::initialize(&t.0).unwrap();
        let mut next = old.clone();
        Edit::Tray(false).apply(&mut next);
        next.save(&t.0).unwrap();
        assert!(transact(&t.0, &old, &old, || panic!("must not reload")).is_err());
        assert_eq!(Preferences::load(&t.0).unwrap(), next);
    }
}
