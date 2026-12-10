//! Compact Manager controls, independent of the launcher styles.
use crate::app::Message;
use iced::{Border, Color, Element, Length};
use iced::widget::{button, container, row, text};
use oml_design_system::Palette;

pub const COMPACT: f32 = 28.0;
pub const STANDARD: f32 = 32.0;
pub const RADIUS: f32 = 6.0;
pub const FONT: f32 = 13.0;

#[derive(Clone, Copy)]
pub enum Variant { Primary, Secondary, Outline, Ghost, Destructive }

pub fn style(p: Palette, variant: Variant, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let disabled = status == button::Status::Disabled;
    let (mut background, mut color, mut border) = match variant {
        Variant::Primary => (Some(p.accent.into()), p.background, p.accent),
        Variant::Secondary => (Some(p.selection.into()), p.foreground, p.border),
        Variant::Outline => (None, p.foreground, p.border),
        Variant::Ghost => (None, p.muted, Color::TRANSPARENT),
        Variant::Destructive => (None, p.danger, p.danger),
    };
    if hovered {
        background = Some(match variant { Variant::Primary => p.accent_bright, _ => p.surface }.into());
        if matches!(variant, Variant::Ghost) { color = p.foreground; }
    }
    if disabled {
        color = p.muted;
        background = None;
        // Preserve the silhouette of a disabled control without advertising
        // it as an available primary or destructive action.
        border = if matches!(variant, Variant::Ghost) { Color::TRANSPARENT } else { p.border };
    }
    button::Style { background, text_color: color, border: Border { color: border, width: 1.0, radius: RADIUS.into() }, ..button::Style::default() }
}

pub fn control(label: &'static str, message: Message, enabled: bool, variant: Variant, height: f32, p: Palette) -> Element<'static, Message> {
    button(container(text(label).size(FONT)).center_y(Length::Fill)).height(Length::Fixed(height)).padding([0,10])
        .style(move |_, status| style(p, variant, status)).on_press_maybe(enabled.then_some(message)).into()
}

pub fn icon(label: &'static str, message: Message, enabled: bool, p: Palette) -> Element<'static, Message> {
    button(container(text(label).size(16)).center_x(Length::Fill).center_y(Length::Fill))
        .width(COMPACT).height(COMPACT).padding(0).style(move |_, status| style(p, Variant::Ghost, status))
        .on_press_maybe(enabled.then_some(message)).into()
}

/// The field and its popup use the same palette and radius as other controls.
pub fn select_style(p: Palette, status: iced::widget::pick_list::Status) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::Status;
    iced::widget::pick_list::Style {
        text_color: if status == Status::Disabled { p.muted } else { p.foreground },
        placeholder_color: p.muted,
        handle_color: p.muted,
        background: p.surface.into(),
        border: Border { color: if matches!(status, Status::Hovered | Status::Opened { .. }) { p.accent } else { p.border }, width: 1.0, radius: RADIUS.into() },
    }
}

pub fn select_menu_style(p: Palette) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: p.surface.into(),
        border: Border { color: p.border, width: 1.0, radius: RADIUS.into() },
        text_color: p.foreground,
        selected_text_color: p.selection_text,
        selected_background: p.selection.into(),
        shadow: Default::default(),
    }
}

/// Manager navigation is quieter than the launcher's keyboard selection.
pub fn tab_style(p: Palette, selected: bool, status: button::Status) -> button::Style {
    let mut style = style(p, Variant::Ghost, status);
    if selected {
        style.background = Some(p.selection.into());
        style.text_color = p.selection_text;
        style.border.color = p.border;
    }
    style
}

/// The parent item owns its hover background; the navigation hit target must not paint another one.
pub fn navigation_style(p: Palette, _: button::Status) -> button::Style {
    button::Style { background: None, text_color: p.foreground, border: Border::default(), ..button::Style::default() }
}

/// Theme-aware hover help, kept out of the layout until needed.
pub fn with_tooltip<'a>(content: Element<'a, Message>, label: &'static str, p: Palette) -> Element<'a, Message> {
    iced::widget::tooltip(content, text(label).size(FONT).color(p.foreground), iced::widget::tooltip::Position::Bottom)
        .padding(6).gap(4.0).delay(std::time::Duration::from_millis(450)).style(move |_| p.surface_panel()).into()
}

/// Shared bounded integer control. Bounds and persistence belong to the caller.
pub fn stepper(value: i64, decrement: Option<Message>, increment: Option<Message>, p: Palette) -> Element<'static, Message> {
    let step = |label: &'static str, action: Option<Message>| -> Element<'static, Message> {
        let allowed = action.is_some();
        button(text(label).size(17).color(if allowed { p.foreground } else { p.muted }))
            .padding([4,8]).style(move |_, status| p.result(false,status)).on_press_maybe(action).into()
    };
    container(row![step("−",decrement), text(value.to_string()).size(oml_design_system::metrics::BODY), step("+",increment)].spacing(6).align_y(iced::Alignment::Center))
        .padding(3).style(move |_| p.surface_panel()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_matches_shared_palette() {
        use iced::widget::pick_list::Status;
        for theme in [oml_design_system::LauncherTheme::dark().unwrap(), oml_design_system::LauncherTheme::light().unwrap()] {
            let p = theme.palette;
            let active = select_style(p, Status::Active);
            assert_eq!(active.border.radius, RADIUS.into());
            assert_eq!(active.text_color, p.foreground);
            assert_eq!(select_style(p, Status::Hovered).border.color, p.accent);
            assert_eq!(select_menu_style(p).selected_text_color, p.selection_text);
        }
    }

    #[test]
    fn navigation_and_disabled_controls_use_semantic_colors() {
        for theme in [oml_design_system::LauncherTheme::dark().unwrap(), oml_design_system::LauncherTheme::light().unwrap()] {
            let p = theme.palette;
            let selected = tab_style(p, true, button::Status::Active);
            assert_eq!(selected.background, Some(p.selection.into()));
            assert_eq!(selected.text_color, p.selection_text);
            let normal = tab_style(p, false, button::Status::Active);
            assert_eq!(normal.background, None);
            for variant in [Variant::Primary, Variant::Secondary, Variant::Outline, Variant::Destructive] {
                let disabled = style(p, variant, button::Status::Disabled);
                assert_eq!(disabled.border.color, p.border);
                assert_eq!(disabled.text_color, p.muted);
                assert_eq!(disabled.background, None);
            }
        }
    }
}
