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
    if disabled { background = None; color = p.muted; border = Color::TRANSPARENT; }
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
