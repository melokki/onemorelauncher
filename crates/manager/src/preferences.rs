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
}

impl Edit {
    fn apply(self, prefs: &mut Preferences) {
        match self {
            Self::Tray(value) => prefs.general.show_tray_icon = value,
            Self::Dismiss(value) => prefs.general.dismiss_on_focus_loss = value,
            Self::Ranking(value) => prefs.search.personalized_ranking = value,
            Self::Theme(value) => prefs.appearance.theme = value.trim().to_owned(),
            Self::Shortcut(value) => prefs.shortcuts.toggle_launcher = value.trim().to_owned(),
        }
    }
}

pub fn save(expected: &Preferences, edit: Edit) -> Result<String, String> {
    let paths = Paths::for_user().map_err(|e| e.to_string())?;
    let endpoint = Endpoint::for_user().map_err(|e| e.to_string())?;
    let connected = match endpoint.acquire(false).map_err(|e| e.to_string())? {
        Instance::Existing => true,
        Instance::Absent => false,
        Instance::Primary(_) => unreachable!("client-only endpoint"),
    };
    if matches!(&edit, Edit::Shortcut(_)) && (!cfg!(target_os = "macos") || !connected) {
        return Err("Start the launcher on macOS to validate a new shortcut. Linux shortcuts are managed by your desktop.".into());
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
