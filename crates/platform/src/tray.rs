//! Native menu bar on macOS and StatusNotifierItem on Linux. All tray objects
//! live on the GUI thread; callbacks only send small, typed events to Iced.
use crate::{Command, manager::{self, Page}};
use std::sync::Arc;
pub struct TrayIcon {
    _native: tray_icon::TrayIcon,
    #[cfg(target_os = "macos")]
    open: MenuItem,
}

#[cfg(target_os = "macos")]
impl TrayIcon {
    pub fn set_shortcut(&self, shortcut: Option<&str>) {
        self.open.set_text(open_label(shortcut));
    }
}

// A label only, not a second accelerator registration.
fn open_label(shortcut: Option<&str>) -> String {
    shortcut.map_or_else(|| "Open Launcher".into(), |key| {
        #[cfg(target_os = "macos")]
        let key = macos_shortcut(key);
        format!("Open Launcher ({key})")
    })
}

// Display only: the existing global-hotkey registration remains the single owner.
#[cfg(any(target_os = "macos", test))]
fn macos_shortcut(shortcut: &str) -> String {
    let mut modifiers = [false; 4];
    let mut key = None;
    for part in shortcut.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers[0] = true,
            "alt" | "option" => modifiers[1] = true,
            "shift" => modifiers[2] = true,
            "super" | "cmd" | "command" | "meta" => modifiers[3] = true,
            _ if key.is_none() && !part.is_empty() => key = Some(part),
            _ => return shortcut.to_owned(),
        }
    }
    let Some(key) = key else { return shortcut.to_owned(); };
    let mut label = String::new();
    for (enabled, glyph) in modifiers.into_iter().zip(['⌃','⌥','⇧','⌘']) {
        if enabled { label.push(glyph); }
    }
    match key.to_ascii_lowercase().as_str() {
        "space" => label.push_str("Space"),
        "enter" | "return" => label.push('↩'),
        "escape" | "esc" => label.push('⎋'),
        "tab" => label.push('⇥'),
        "backspace" => label.push('⌫'),
        "delete" => label.push('⌦'),
        "arrowup" | "up" => label.push('↑'),
        "arrowdown" | "down" => label.push('↓'),
        "arrowleft" | "left" => label.push('←'),
        "arrowright" | "right" => label.push('→'),
        _ => label.push_str(&key.to_uppercase()),
    }
    label
}
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent, menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Launcher(Command),
    Manager(Page),
}

fn action_for_id(id: &str) -> Option<Action> {
    match id {
        "oml.open" => Some(Action::Launcher(Command::Open)),
        "oml.settings" => Some(Action::Manager(Page::Settings)),
        "oml.marketplace" => Some(Action::Manager(Page::Marketplace)),
        "oml.about" => Some(Action::Manager(Page::About)),
        "oml.quit" => Some(Action::Launcher(Command::Quit)),
        _ => None,
    }
}

/// Set once for the lifetime of the daemon, including when its tray is hidden.
pub fn install_handlers(dispatch: impl Fn(Action) + Send + Sync + 'static) {
    let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Some(action) = action_for_id(event.id().as_ref()) {
            dispatch(action);
        }
    })));
    // Do not accumulate unused mouse-move and click events in a global channel.
    TrayIconEvent::set_event_handler(Some(|_: TrayIconEvent| {}));
}

/// SVG-authored monochrome artwork. macOS treats it as a template;
/// Linux uses the same alpha mask with the branding accent.
fn pixels() -> Result<Vec<u8>, image::ImageError> {
    let mut rgba = image::load_from_memory_with_format(
        include_bytes!("../../../assets/branding/generated/tray-icon.png"),
        image::ImageFormat::Png,
    )?.into_rgba8().into_raw();
    #[cfg(target_os = "macos")]
    let color = [0, 0, 0];
    #[cfg(target_os = "linux")]
    let color = [255, 154, 102];
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[..3].copy_from_slice(&color);
    }
    Ok(rgba)
}

/// Call only after Iced's event loop has started. Dropping removes the icon.
pub fn create(shortcut: Option<&str>) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let header = MenuItem::new("One More Launcher", false, None);
    let open = MenuItem::with_id("oml.open", open_label(shortcut), true, None);
    let manager_available = manager::executable().is_ok();
    let settings = MenuItem::with_id("oml.settings", if manager_available { "Preferences…" } else { "Preferences (Manager not installed)" }, manager_available, None);
    let marketplace = MenuItem::with_id("oml.marketplace", if manager_available { "Extensions…" } else { "Extensions (Manager not installed)" }, manager_available, None);
    let about = MenuItem::with_id("oml.about", "About One More Launcher", manager_available, None);
    let quit = MenuItem::with_id("oml.quit", "Quit One More Launcher", true, None);
    menu.append_items(&[&header, &PredefinedMenuItem::separator(), &open, &settings, &marketplace, &PredefinedMenuItem::separator(), &about, &PredefinedMenuItem::separator(), &quit])?;
    let icon = Icon::from_rgba(pixels()?, 32, 32)?;
    let builder = TrayIconBuilder::new().with_tooltip("One More Launcher").with_menu(Box::new(menu));
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon).with_autosave_name("one-more-launcher");
    #[cfg(target_os = "linux")]
    let builder = builder.with_icon(icon);
    Ok(TrayIcon { _native: builder.build()?, #[cfg(target_os = "macos")] open })
}

#[cfg(target_os = "macos")]
pub fn accessory_mode() -> Result<(), &'static str> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let mtm = MainThreadMarker::new().ok_or("desktop setup must run on the main thread")?;
    if NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
        Ok(())
    } else {
        Err("macOS rejected accessory activation policy")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_menu_ids_are_ignored() {
        assert_eq!(action_for_id("oml.open"), Some(Action::Launcher(Command::Open)));
        assert_eq!(action_for_id("oml.settings"), Some(Action::Manager(Page::Settings)));
        assert_eq!(action_for_id("oml.marketplace"), Some(Action::Manager(Page::Marketplace)));
        assert_eq!(action_for_id("oml.about"), Some(Action::Manager(Page::About)));
        assert_eq!(action_for_id("oml.reload"), None);
        assert_eq!(open_label(None), "Open Launcher");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(open_label(Some("ctrl+shift+space")), "Open Launcher (ctrl+shift+space)");
        #[cfg(target_os = "macos")]
        assert_eq!(open_label(Some("ctrl+shift+space")), "Open Launcher (⌃⇧Space)");
        assert_eq!(action_for_id("oml.quit"), Some(Action::Launcher(Command::Quit)));
        assert_eq!(action_for_id("unknown"), None);
    }

    #[test]
    fn macos_shortcut_uses_standard_modifier_order() {
        assert_eq!(macos_shortcut("ctrl+space"), "⌃Space");
        assert_eq!(macos_shortcut("cmd+shift+ctrl+alt+a"), "⌃⌥⇧⌘A");
        assert_eq!(macos_shortcut("ctrl+arrowleft"), "⌃←");
        assert_eq!(macos_shortcut("ctrl+"), "ctrl+");
    }

    #[test]
    fn icon_has_transparent_and_visible_pixels() {
        let rgba = pixels().unwrap();
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 255));
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 0));
        // The frame and the center opening remain legible as a template mask.
        let alpha = |x: usize, y: usize| rgba[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(16, 3), 255);
        assert_eq!(alpha(16, 28), 255);
        assert_eq!(alpha(16, 16), 0);
        assert_eq!(alpha(0, 0), 0);
        let visible: Vec<_> = rgba.chunks_exact(4).enumerate().filter(|(_, p)| p[3] != 0).map(|(i, _)| (i % 32, i / 32)).collect();
        assert_eq!(visible.iter().map(|(x, _)| *x).min().unwrap() + visible.iter().map(|(x, _)| *x).max().unwrap(), 31);
        assert_eq!(visible.iter().map(|(_, y)| *y).min().unwrap() + visible.iter().map(|(_, y)| *y).max().unwrap(), 31);
    }
}
