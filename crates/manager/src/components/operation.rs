//! Operation feedback: stage progress is not a time or byte estimate.
use crate::app::Message;
use iced::{Alignment, Color, Element, Event, Font, Length, Rectangle, Renderer, Size, Theme, mouse};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer, widget::Tree};
use iced::widget::{column, container, row, scrollable, text};
use oml_design_system::Palette;
use std::time::{Duration, Instant};
use super::controls::{self, Variant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage { Preparing, Source, Build, Validate, Install }
impl Stage {
    pub fn from_phase(phase: &str) -> Self {
        if phase.starts_with("Installing validated") { Self::Install }
        else if phase.starts_with("Validating built") { Self::Validate }
        else if phase.starts_with("Compiling selected") { Self::Build }
        else if phase.starts_with("Preparing") { Self::Preparing }
        else { Self::Source }
    }
    pub fn index(self) -> usize { self as usize }
    pub fn label(self) -> &'static str {
        match self { Self::Preparing => "Preparing source…", Self::Source => "Retrieving and checking source…", Self::Build => "Compiling from source…", Self::Validate => "Validating package…", Self::Install => "Installing new version…" }
    }
}

/// The widget only requests frames while it exists and is visible in the viewport.
/// No global timer, subscription or extra thread is needed.
pub fn indicator(stage: Stage, catalogue: bool, p: Palette) -> Element<'static, Message> {
    Element::new(Indicator { active: if catalogue { 0 } else { stage.index() }, count: if catalogue { 1 } else { 5 }, p })
}
struct Indicator { active: usize, count: usize, p: Palette }
impl Widget<Message, Theme, Renderer> for Indicator {
    fn size(&self) -> Size<Length> { Size::new(Length::Fill, Length::Fixed(4.0)) }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(4.0), Size::new(0.0, 4.0)))
    }
    fn draw(&self, _: &Tree, renderer: &mut Renderer, _: &Theme, _: &renderer::Style, layout: Layout<'_>, _: mouse::Cursor, viewport: &Rectangle) {
        let bounds = layout.bounds();
        if bounds.intersection(viewport).is_none() { return; }
        let gap = 4.0;
        let width = ((bounds.width - gap * (self.count - 1) as f32) / self.count as f32).max(0.0);
        if width <= 0.0 { return; }
        // A traveling highlight, not a percent-complete indicator.
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let t = (START.get_or_init(Instant::now).elapsed().as_millis() % 1400) as f32 / 1400.0;
        for i in 0..self.count {
            let segment = Rectangle { x: bounds.x + i as f32 * (width + gap), width, ..bounds };
            paint(renderer, segment, viewport, if i < self.active { self.p.accent } else { self.p.border });
            if i == self.active {
                let highlight = width * 0.32;
                let x = segment.x + (width - highlight) * (1.0 - (2.0 * t - 1.0).abs());
                paint(renderer, Rectangle { x, width: highlight, ..segment }, viewport, self.p.accent_bright);
            }
        }
    }
    fn update(&mut self, _: &mut Tree, event: &Event, layout: Layout<'_>, _: mouse::Cursor, _: &Renderer, _: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        if matches!(event, Event::Window(iced::window::Event::RedrawRequested(_))) && layout.bounds().intersection(viewport).is_some() {
            shell.request_redraw_at(Instant::now() + Duration::from_millis(50));
        }
    }
}
fn paint(renderer: &mut Renderer, bounds: Rectangle, viewport: &Rectangle, color: Color) {
    if let Some(bounds) = bounds.intersection(viewport) {
        renderer.fill_quad(renderer::Quad { bounds, border: iced::Border { radius: 2.0.into(), ..Default::default() }, ..Default::default() }, color);
    }
}

pub const LOG_SCROLL: &str = "manager-operation-log";
/// Current bounded command output, not an unbounded terminal transcript.
pub fn console<'a>(output: &'a str, follow: bool, p: Palette) -> Element<'a, Message> {
    console_for(output,follow,LOG_SCROLL,Message::BuildLogScrolled,Message::FollowBuildLog,p)
}

pub fn console_for<'a>(output: &'a str, follow: bool, id: &'static str, on_scroll: fn(f32) -> Message, follow_message: Message, p: Palette) -> Element<'a, Message> {
    let mut lines = column![].spacing(3).width(Length::Fill);
    for line in output.lines() {
        let trimmed = line.trim_start();
        let color = if trimmed.starts_with("error") { p.danger } else if trimmed.starts_with("warning") { p.warning }
            else if trimmed.starts_with("Finished") { p.success } else { p.foreground };
        lines = lines.push(text(line).font(Font::MONOSPACE).size(12).color(color).width(Length::Fill));
    }
    if output.is_empty() { lines = lines.push(text("Waiting for command output…").font(Font::MONOSPACE).size(12).color(p.muted)); }
    let log = scrollable(lines).width(Length::Fill).height(150).spacing(6)
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::default().width(8.0).scroller_width(5.0).margin(2.0)))
        // An end anchor follows appended text by default. Scrolling away from the
        // end leaves the user at their chosen distance from the latest output.
        .anchor_bottom().id(iced::widget::Id::new(id))
        .on_scroll(move |viewport| on_scroll(viewport.absolute_offset().y));
    let toolbar = row![text("Command output · latest tail").size(12).color(p.muted).width(Length::Fill),
        controls::control(if follow { "Following" } else { "Follow output" }, follow_message, !follow, Variant::Ghost, controls::COMPACT, p),
        controls::control("Copy", Message::CopyBuildLog(output.to_owned()), !output.is_empty(), Variant::Outline, controls::COMPACT, p)]
        .spacing(4).align_y(Alignment::Center);
    container(column![toolbar, container(log).padding(8).width(Length::Fill).style(move |_| p.panel())].spacing(5).width(Length::Fill))
        .width(Length::Fill).padding(8).style(move |_| p.surface_panel()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_commands_do_not_move_progress_backwards() {
        for phase in ["Fetching repository", "Resolving Git commit", "Checking out pinned source", "Checking reviewed source"] {
            assert_eq!(Stage::from_phase(phase), Stage::Source);
        }
        assert_eq!(Stage::from_phase("Preparing source build…"), Stage::Preparing);
        assert_eq!(Stage::from_phase("Compiling selected plugin (release)"), Stage::Build);
        assert_eq!(Stage::from_phase("Validating built package…"), Stage::Validate);
        assert_eq!(Stage::from_phase("Installing validated package…"), Stage::Install);
    }
}
