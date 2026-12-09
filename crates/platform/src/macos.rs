use crate::Command;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::atomic::{AtomicBool, Ordering};

/// Must be constructed and retained on the GUI thread. No polling worker.
pub struct Hotkey {
    _manager: GlobalHotKeyManager,
}

impl Hotkey {
    pub fn register(
        shortcut: &str,
        dispatch: impl Fn(Command) + Send + Sync + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let key: HotKey = shortcut.parse()?;
        let manager = GlobalHotKeyManager::new()?;
        let id = key.id();
        manager.register(key)?;
        let down = AtomicBool::new(false);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id != id {
                return;
            }
            match event.state {
                HotKeyState::Pressed if !down.swap(true, Ordering::Relaxed) => dispatch(Command::Toggle),
                HotKeyState::Released => down.store(false, Ordering::Relaxed),
                _ => {}
            }
        }));
        Ok(Self { _manager: manager })
    }
}
