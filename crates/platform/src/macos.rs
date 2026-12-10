use crate::Command;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering}};

/// Must be constructed and retained on the GUI thread. No polling worker.
pub struct Hotkey {
    manager: GlobalHotKeyManager,
    key: Option<HotKey>,
    shortcut: Option<String>,
    registered: Arc<AtomicBool>,
    active: Arc<AtomicU32>,
    down: Arc<AtomicBool>,
}

impl Hotkey {
    pub fn new(
        dispatch: impl Fn(Command) + Send + Sync + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let manager = GlobalHotKeyManager::new()?;
        let active = Arc::new(AtomicU32::new(0));
        let registered = Arc::new(AtomicBool::new(false));
        let event_registered = Arc::clone(&registered);
        let down = Arc::new(AtomicBool::new(false));
        let event_id = Arc::clone(&active);
        let event_down = Arc::clone(&down);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if !event_registered.load(Ordering::Acquire) || event.id != event_id.load(Ordering::Acquire) { return; }
            match event.state {
                HotKeyState::Pressed if !event_down.swap(true, Ordering::Relaxed) => dispatch(Command::Toggle),
                HotKeyState::Released => event_down.store(false, Ordering::Relaxed),
                _ => {}
            }
        }));
        Ok(Self { manager, key: None, shortcut: None, active, down, registered })
    }

    pub fn shortcut(&self) -> Option<&str> { self.shortcut.as_deref() }

    /// Register the replacement before releasing the working shortcut.
    pub fn replace(&mut self, shortcut: &str) -> Result<(), Box<dyn std::error::Error>> {
        let next = parse(shortcut)?;
        if Some(next) == self.key { self.shortcut = Some(shortcut.to_owned()); return Ok(()); }
        self.manager.register(next)?;
        if let Some(previous) = self.key
            && let Err(error) = self.manager.unregister(previous) {
            if let Err(cleanup) = self.manager.unregister(next) {
                eprintln!("Could not release unused replacement shortcut: {cleanup}");
            }
            return Err(error.into());
        }
        self.down.store(false, Ordering::Relaxed);
        self.active.store(next.id(), Ordering::Release);
        self.registered.store(true, Ordering::Release);
        self.key = Some(next);
        self.shortcut = Some(shortcut.to_owned());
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
        assert!(parse("space").is_err());
        assert!(parse("shift+a").is_err());
        assert!(parse("ctrl+not-a-key").is_err());
    }
}
