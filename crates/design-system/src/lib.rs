//! Single semantic palette and widget styling boundary. Views contain no RGB values.
use iced::widget::{button, container, text_input};
use iced::{Border, Color, Theme, theme};
use oml_config::theme::ThemeFile;
use std::path::Path;

pub mod keycap;

const DARK: &str = include_str!("../../../themes/forgejo-dark.ron");
const LIGHT: &str = include_str!("../../../themes/forgejo-light.ron");

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_bright: Color,
    pub selection: Color,
    pub selection_text: Color,
    pub border: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub secondary: Color,
}

#[derive(Debug, Clone)]
pub struct LauncherTheme {
    pub name: String,
    pub palette: Palette,
    iced: Theme,
}

fn color(key: &str, value: &str) -> Result<Color, String> {
    let hex = value.strip_prefix('#').filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("{key}: expected #RRGGBB, got {value:?}"))?;
    let rgb = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
    Ok(Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

impl LauncherTheme {
    pub fn dark() -> Result<Self, String> { Self::parse(DARK) }
    pub fn light() -> Result<Self, String> { Self::parse(LIGHT) }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = ThemeFile::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_file(file)
    }

    pub fn parse(content: &str) -> Result<Self, String> {
        Self::from_file(ThemeFile::parse(content).map_err(|e| e.to_string())?)
    }

    pub fn from_preference(value: &str) -> Result<Self, String> {
        match value {
            "forgejo-dark" => Self::dark(),
            "forgejo-light" => Self::light(),
            path => Self::load(Path::new(path)),
        }
    }

    fn from_file(file: ThemeFile) -> Result<Self, String> {
        let palette = Palette {
            background: color("background", &file.background)?,
            surface: color("surface", &file.surface)?,
            foreground: color("foreground", &file.foreground)?,
            muted: color("muted", &file.muted)?,
            accent: color("accent", &file.accent)?,
            accent_bright: color("accent_bright", &file.accent_bright)?,
            selection: color("selection", &file.selection)?,
            selection_text: color("selection_text", &file.selection_text)?,
            border: color("border", &file.border)?,
            success: color("success", &file.success)?,
            warning: color("warning", &file.warning)?,
            danger: color("danger", &file.danger)?,
            secondary: color("secondary", &file.secondary)?,
        };
        let iced = Theme::custom(file.name.clone(), theme::Palette {
            background: palette.background, text: palette.foreground, primary: palette.accent,
            success: palette.success, warning: palette.warning, danger: palette.danger,
        });
        Ok(Self { name: file.name, palette, iced })
    }

    pub fn iced(&self) -> Theme { self.iced.clone() }
}

impl Palette {
    pub fn panel(self) -> container::Style {
        container::Style::default().background(self.background).color(self.foreground)
            .border(Border { color: self.border, width: 1.0, radius: 0.0.into() })
    }

    pub fn icon_placeholder(self) -> container::Style {
        container::Style::default().background(self.surface)
            .border(Border { color: self.border, width: 1.0, radius: 5.0.into() })
    }

    pub fn divider(self) -> container::Style {
        container::Style::default().background(self.border)
    }

    pub fn input(self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: self.surface.into(),
            border: Border { color: if focused { self.accent } else { self.border }, width: 1.0, radius: 6.0.into() },
            icon: self.muted, placeholder: self.muted, value: self.foreground, selection: self.selection,
        }
    }

    pub fn result(self, selected: bool, status: button::Status) -> button::Style {
        let background = if selected { Some(self.selection.into()) }
            else if matches!(status, button::Status::Hovered | button::Status::Pressed) { Some(self.surface.into()) }
            else { None };
        button::Style {
            background,
            text_color: if selected { self.selection_text } else { self.foreground },
            border: Border { color: if selected { self.border } else { Color::TRANSPARENT }, width: 1.0, radius: 5.0.into() },
            ..button::Style::default()
        }
    }
}

/// Shared layout tokens; the palette still comes from the user's RON theme.
pub mod metrics {
    pub const SMALL: f32 = 8.0;
    pub const MEDIUM: f32 = 12.0;
    pub const LARGE: f32 = 24.0;
    pub const CAPTION: f32 = 12.0;
    pub const BODY: f32 = 14.0;
    pub const HEADING: f32 = 30.0;
    pub const RADIUS: f32 = 6.0;
}

impl Palette {
    pub fn surface_panel(self) -> container::Style {
        container::Style::default().background(self.surface).color(self.foreground)
            .border(Border { color: self.border, width: 1.0, radius: metrics::RADIUS.into() })
    }

    pub fn plain_surface(self) -> container::Style {
        container::Style::default().background(self.surface).color(self.foreground)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_builtin_themes_parse() {
        let dark = LauncherTheme::dark().unwrap();
        assert_eq!(dark.palette.background, Color::from_rgb8(0x17, 0x1b, 0x1e));
        assert!(LauncherTheme::light().is_ok());
    }

    #[test]
    fn invalid_hex_is_rejected_without_panicking() {
        for value in ["123456", "#abc", "#zzzzzz", "#ééé"] {
            assert!(color("test", value).is_err());
        }
    }

    #[test]
    fn missing_and_unknown_tokens_are_rejected() {
        assert!(LauncherTheme::parse(r#"(name: "Incomplete")"#).is_err());
        let invalid = DARK.trim_end().strip_suffix(')').unwrap();
        assert!(LauncherTheme::parse(&format!(r##"{invalid}extra: "#ffffff",)"##)).is_err());
    }
}
