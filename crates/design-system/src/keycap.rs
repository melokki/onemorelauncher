//! Shared keyboard hint presentation for the launcher and Manager.
use crate::Palette;
use iced::{Alignment, Element};
use iced::widget::{Row, container, text};

pub fn label(key: &str) -> String {
    let normalized = key.trim().to_ascii_lowercase();
    let display = match normalized.as_str() {
        "ctrl" | "control" => if cfg!(target_os = "macos") { "⌃" } else { "Ctrl" },
        "alt" | "option" => if cfg!(target_os = "macos") { "⌥" } else { "Alt" },
        "super" | "cmd" | "command" | "meta" => if cfg!(target_os = "macos") { "⌘" } else { "Super" },
        "shift" => if cfg!(target_os = "macos") { "⇧" } else { "Shift" },
        "space" => "Space",
        "enter" | "return" => "↵",
        "escape" | "esc" => "Esc",
        "up" | "arrowup" => "↑",
        "down" | "arrowdown" => "↓",
        "left" | "arrowleft" => "←",
        "right" | "arrowright" => "→",
        "tab" => "Tab",
        "backspace" => "⌫",
        "delete" => "Del",
        _ => return if key.len() == 1 { key.to_uppercase() } else { key.to_owned() },
    };
    display.to_owned()
}

pub fn key<'a, Message: 'a>(value: &str, compact: bool, p: Palette) -> Element<'a, Message> {
    container(text(label(value)).size(if compact { 11.0 } else { 14.0 }).color(p.foreground))
        .padding(if compact { [2.0_f32, 5.0] } else { [5.0, 9.0] })
        .align_x(iced::alignment::Horizontal::Center)
        .style(move |_| p.surface_panel()).into()
}

pub fn keys<'a, Message: 'a>(shortcut: &str, compact: bool, p: Palette) -> Element<'a, Message> {
    let mut row = Row::new().spacing(3).align_y(Alignment::Center);
    for value in shortcut.split('+').filter(|v| !v.trim().is_empty()).take(6) {
        row = row.push(key(value, compact, p));
    }
    row.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn displays_platform_keys() {
        assert_eq!(label("enter"), "↵");
        assert_eq!(label("space"), "Space");
        assert_eq!(label("ctrl"), if cfg!(target_os = "macos") { "⌃" } else { "Ctrl" });
        assert_eq!(label("k"), "K");
    }
}
