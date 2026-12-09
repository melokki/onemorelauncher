//! Layout only. All colors and reusable widget styles live in theme.rs and themes/*.toml.
use crate::app::{Message, SEARCH_ID};
use crate::theme::LauncherTheme;
use iced::widget::{Column, Id, button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};
use oml_core::Search;
use oml_platform::Command;

pub fn launcher<'a>(search: &'a Search, theme: &'a LauncherTheme, scanning: bool, launching: bool, notice: Option<&'a str>) -> Element<'a, Message> {
    let p = theme.palette;
    let search_field = text_input("Search applications…", search.query())
        .id(Id::new(SEARCH_ID))
        .on_input(Message::QueryChanged)
        .size(22)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_, status| p.input(status));

    let range = search.visible_range(6);
    let heading = if launching { "Launching application…" }
        else if scanning && search.catalogue_count() == 0 { "Discovering applications…" }
        else if scanning { "Refreshing applications…" }
        else if search.query().trim().is_empty() { "Applications" }
        else { "Search results" };
    let count = if search.result_count() == 0 { String::from("0 results") }
        else { format!("{}–{} of {}", range.start + 1, range.end, search.result_count()) };
    let header = row![
        text(notice.unwrap_or(heading)).size(12).color(if notice.is_some() { p.danger } else { p.muted }).width(Length::Fill),
        text(count).size(12).color(p.muted),
    ].align_y(Alignment::Center);

    let mut results = Column::new().spacing(3).width(Length::Fill);
    if search.result_count() == 0 {
        let (title, detail) = if scanning && search.catalogue_count() == 0 {
            ("Discovering applications", "Reading installed application metadata…")
        } else if search.catalogue_count() == 0 {
            ("No applications found", "Reopen the launcher to refresh the catalogue.")
        } else {
            ("No matching applications", "Try another search.")
        };
        results = results.push(container(column![
            text(title).size(17).color(p.foreground),
            text(detail).size(13).color(p.muted),
        ].spacing(6)).padding([20, 12]));
    }
    for index in range {
        let Some(entry) = search.result(index) else { continue };
        let selected = search.selected_index() == Some(index);
        let title_color = if selected { p.selection_text } else { p.foreground };
        let marker = if selected { "›" } else { " " };
        let content = row![
            text(marker).size(21).color(p.accent_bright).width(14),
            text(shorten(&entry.name, 34)).size(16).color(title_color),
            text(shorten(&entry.description, 38)).size(12).color(p.muted).width(Length::Fill),
            text("Application").size(12).color(p.secondary),
        ].align_y(Alignment::Center).spacing(10);
        results = results.push(button(content)
            .width(Length::Fill)
            .height(38)
            .padding([4, 9])
            .style(move |_, status| p.result(selected, status))
            .on_press_maybe((!launching).then_some(Message::ActivateRow(entry.path.clone()))));
    }

    let divider = || container(text("")).width(Length::Fill).height(1).style(move |_| p.divider());
    let footer = row![
        text("One More Launcher").size(12).color(p.accent_bright),
        text(env!("CARGO_PKG_VERSION")).size(11).color(p.muted).width(Length::Fill),
        text("↑ ↓ Navigate").size(12).color(p.muted),
        text("↵ Open").size(12).color(p.foreground),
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

fn shorten(value: &str, limit: usize) -> String {
    let normalized = value.replace(['\n', '\r', '\t'], " ");
    let mut chars = normalized.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { format!("{prefix}…") } else { prefix }
}
