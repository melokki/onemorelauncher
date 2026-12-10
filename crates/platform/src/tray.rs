//! Native menu bar on macOS and StatusNotifierItem on Linux. All tray objects
//! live on the GUI thread; callbacks only send small, typed events to Iced.
use crate::{Command, manager::{self, Page}};
use std::sync::Arc;
pub use tray_icon::TrayIcon;
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent, menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Launcher(Command),
    Manager(Page),
    Reload,
}

fn action_for_id(id: &str) -> Option<Action> {
    match id {
        "oml.open" => Some(Action::Launcher(Command::Open)),
        "oml.settings" => Some(Action::Manager(Page::Settings)),
        "oml.marketplace" => Some(Action::Manager(Page::Marketplace)),
        "oml.reload" => Some(Action::Reload),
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

/// A tiny procedurally drawn double-chevron logo. No font, SVG or image asset.
fn pixels() -> Vec<u8> {
    const SIZE: usize = 32;
    let mut rgba = vec![0; SIZE * SIZE * 4];
    for y in 7..25 {
        for x in 3..29 {
            let offset = 8_i32 - (y as i32 - 15).abs();
            if [6_i32, 17].into_iter().any(|base| (x as i32 - base - offset).abs() <= 1) {
                let i = (y * SIZE + x) * 4;
                #[cfg(target_os = "macos")]
                rgba[i..i+4].copy_from_slice(&[0, 0, 0, 255]);
                #[cfg(target_os = "linux")]
                rgba[i..i+4].copy_from_slice(&[255, 154, 102, 255]);
            }
        }
    }
    rgba
}

/// Call only after Iced's event loop has started. Dropping removes the icon.
pub fn create() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let header = MenuItem::new(format!("One More Launcher {}", env!("CARGO_PKG_VERSION")), false, None);
    let open = MenuItem::with_id("oml.open", "Open Launcher", true, None);
    let manager_available = manager::executable().is_ok();
    let settings = MenuItem::with_id("oml.settings", if manager_available { "Settings…" } else { "Settings (Manager not installed)" }, manager_available, None);
    let marketplace = MenuItem::with_id("oml.marketplace", if manager_available { "Marketplace…" } else { "Marketplace (Manager not installed)" }, manager_available, None);
    let reload = MenuItem::with_id("oml.reload", "Reload Configuration", true, None);
    let quit = MenuItem::with_id("oml.quit", "Quit One More Launcher", true, None);
    menu.append_items(&[&header, &PredefinedMenuItem::separator(), &open, &settings, &marketplace, &PredefinedMenuItem::separator(), &reload, &quit])?;
    let icon = Icon::from_rgba(pixels(), 32, 32)?;
    let builder = TrayIconBuilder::new().with_tooltip("One More Launcher").with_menu(Box::new(menu));
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon).with_autosave_name("one-more-launcher");
    #[cfg(target_os = "linux")]
    let builder = builder.with_icon(icon);
    Ok(builder.build()?)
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
        assert_eq!(action_for_id("oml.reload"), Some(Action::Reload));
        assert_eq!(action_for_id("oml.quit"), Some(Action::Launcher(Command::Quit)));
        assert_eq!(action_for_id("unknown"), None);
    }

    #[test]
    fn icon_has_transparent_and_visible_pixels() {
        let rgba = pixels();
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 255));
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 0));
    }
}
