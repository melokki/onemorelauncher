//! Layout only. All colors and reusable widget styles live in theme.rs and themes/*.toml.
use crate::app::{Message, SEARCH_ID};
use crate::theme::LauncherTheme;
use iced::widget::{Column, Id, button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};
use oml_core::Search;
use oml_platform::Command;

pub fn launcher<'a>(search: &'a Search, theme: &'a LauncherTheme) -> Element<'a, Message> {
    let p = theme.palette;
    let search_field = text_input("Search anything…", search.query())
        .id(Id::new(SEARCH_ID))
        .on_input(Message::QueryChanged)
        .size(22)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_, status| p.input(status));

    let heading = if search.query().trim().is_empty() { "Preview results" } else { "Search results" };
    let header = row![
        text(heading).size(12).color(p.muted).width(Length::Fill),
        text(format!("{} results", search.results().len())).size(12).color(p.muted),
    ].align_y(Alignment::Center);

    let mut results = Column::new().spacing(3).width(Length::Fill);
    if search.results().is_empty() {
        results = results.push(container(column![
            text("No matching results").size(17).color(p.foreground),
            text("Try another search.").size(13).color(p.muted),
        ].spacing(6)).padding([20, 12]));
    }
    for (index, entry) in search.results().iter().enumerate() {
        let selected = search.selected_index() == Some(index);
        let title_color = if selected { p.selection_text } else { p.foreground };
        let marker = if selected { "›" } else { " " };
        let content = row![
            text(marker).size(21).color(p.accent_bright).width(14),
            text(entry.name).size(16).color(title_color),
            text(entry.description).size(12).color(p.muted).width(Length::Fill),
            text(entry.kind.label()).size(12).color(p.secondary),
        ].align_y(Alignment::Center).spacing(10);
        results = results.push(button(content)
            .width(Length::Fill)
            .height(38)
            .padding([4, 9])
            .style(move |_, status| p.result(selected, status))
            .on_press(Message::ActivateRow(index)));
    }

    let divider = || container(text("")).width(Length::Fill).height(1).style(move |_| p.divider());
    let footer = row![
        text("One More Launcher").size(12).color(p.accent_bright),
        text("Prototype").size(11).color(p.muted).width(Length::Fill),
        text("↑ ↓ Navigate").size(12).color(p.muted),
        text("↵ Select").size(12).color(p.foreground),
        button(text("Esc Dismiss").size(12).color(p.muted))
            .padding([3, 5])
            .style(move |_, status| p.result(false, status))
            .on_press(Message::Command(Command::Close)),
    ].spacing(10).align_y(Alignment::Center);

    let layout = column![search_field, header, results.height(Length::Fill), divider(), footer]
        .spacing(9)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(14);
    container(layout).width(Length::Fill).height(Length::Fill).style(move |_| p.panel()).into()
}
