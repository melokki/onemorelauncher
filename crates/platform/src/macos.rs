use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::{collections::HashMap, sync::{Arc, Mutex}};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyTarget {
    Launcher,
    Plugin { plugin: String, command: String },
}

type Routes = HashMap<u32, (HotkeyTarget, bool)>;

/// GUI-thread owner of the native registrations. Callback never holds the
/// route lock while dispatching, and repeated press events are suppressed.
pub struct Hotkey {
    manager: GlobalHotKeyManager,
    keys: Vec<HotKey>,
    shortcut: Option<String>,
    routes: Arc<Mutex<Routes>>,
}

impl Hotkey {
    pub fn new(dispatch: impl Fn(HotkeyTarget) + Send + Sync + 'static) -> Result<Self, Box<dyn std::error::Error>> {
        let manager = GlobalHotKeyManager::new()?;
        let routes: Arc<Mutex<Routes>> = Arc::new(Mutex::new(HashMap::new()));
        let event_routes = Arc::clone(&routes);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let target = event_routes.lock().ok().and_then(|mut routes| {
                let (target, down) = routes.get_mut(&event.id)?;
                match event.state {
                    HotKeyState::Pressed if !*down => { *down = true; Some(target.clone()) }
                    HotKeyState::Released => { *down = false; None }
                    _ => None,
                }
            });
            if let Some(target) = target { dispatch(target); }
        }));
        Ok(Self { manager, keys: Vec::new(), shortcut: None, routes })
    }

    pub fn shortcut(&self) -> Option<&str> { self.shortcut.as_deref() }

    /// Validate the complete set and reserve new combinations before releasing
    /// old ones. Reassigning an already registered combination needs no OS call.
    pub fn replace_all(&mut self, launcher: &str, plugins: &[(String, HotkeyTarget)]) -> Result<(), Box<dyn std::error::Error>> {
        let mut next = vec![(parse(launcher)?, HotkeyTarget::Launcher)];
        for (shortcut, target) in plugins { next.push((parse(shortcut)?, target.clone())); }
        let mut ids = std::collections::HashSet::new();
        if next.iter().any(|(key, _)| !ids.insert(key.id())) { return Err("Duplicate global shortcut combination".into()); }
        let mut added = Vec::new();
        for (key, _) in &next {
            if self.keys.contains(key) { continue; }
            if let Err(error) = self.manager.register(*key) {
                for added_key in added { if let Err(e) = self.manager.unregister(added_key) { eprintln!("Shortcut rollback failed: {e}"); } }
                return Err(error.into());
            }
            added.push(*key);
        }
        let mut removed = Vec::new();
        for key in &self.keys {
            if ids.contains(&key.id()) { continue; }
            if let Err(error) = self.manager.unregister(*key) {
                for removed_key in removed { if let Err(e) = self.manager.register(removed_key) { eprintln!("Shortcut rollback failed: {e}"); } }
                for added_key in added { if let Err(e) = self.manager.unregister(added_key) { eprintln!("Shortcut rollback failed: {e}"); } }
                return Err(error.into());
            }
            removed.push(*key);
        }
        // Only publish routes after the native operations succeed.
        let mut routes = self.routes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let new_routes = next.iter().map(|(key, target)| {
            let down = routes.get(&key.id()).is_some_and(|(_, down)| *down);
            (key.id(), (target.clone(), down))
        }).collect();
        *routes = new_routes;
        self.keys = next.into_iter().map(|(key, _)| key).collect();
        self.shortcut = Some(launcher.to_owned());
        Ok(())
    }
}

fn parse(shortcut: &str) -> Result<HotKey, Box<dyn std::error::Error>> {
    // Avoid hijacking an unmodified letter or space globally.
    let modified = shortcut.split('+').any(|part| matches!(part.trim().to_ascii_lowercase().as_str(), "ctrl" | "control" | "alt" | "option" | "super" | "cmd" | "command" | "meta"));
    if !modified { return Err("shortcut must contain Control, Alt or Command".into()); }
    Ok(shortcut.parse()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_require_a_non_shift_modifier_and_valid_key() {
        assert!(parse("ctrl+shift+space").is_ok());
        assert!(parse("ctrl+super+c").is_ok());
        assert!(parse("space").is_err());
        assert!(parse("shift+a").is_err());
        assert!(parse("ctrl+not-a-key").is_err());
    }
}
