//! Layout only. All colors and reusable widget styles live in theme.rs and themes/*.toml.
use crate::app::{Message, SEARCH_ID};
use crate::{icons::IconCache, theme::LauncherTheme, window_layout};
use iced::widget::{Column, Id, button, column, container, image, rich_text, row, span, text, text_input};
use iced::{Alignment, Border, Element, Length};
use oml_core::{Search, VISIBLE_RESULTS, highlighted_name};
use oml_platform::Command;
use oml_design_system::{Palette, keycap};

pub fn launcher<'a>(search: &'a Search, icons: &'a IconCache, theme: &'a LauncherTheme, scanning: bool, launching: bool, notice: Option<&'a str>, id: iced::window::Id) -> Element<'a, Message> {
    let p = theme.palette;
    let search_field = text_input("Search applications…", search.query())
        .id(Id::new(SEARCH_ID))
        .on_input(Message::QueryChanged)
        .size(22)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_, status| p.input(status));

    let range = search.visible_range(VISIBLE_RESULTS);
    let heading = if launching { "Launching application…" }
        else if scanning && search.catalogue_count() == 0 { "Discovering applications…" }
        else if scanning { "Refreshing applications…" }
        else if search.query().trim().is_empty() && !search.usage().is_empty() { "Suggested applications" }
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
        let icon: Element<'a, Message> = match icons.get(&entry.path) {
            Some(handle) => image(handle.clone()).width(30).height(30).into(),
            None => {
                let initial = entry.name.chars().next().unwrap_or('?').to_uppercase().collect::<String>();
                container(text(initial).size(15).color(p.muted))
                    .width(30).height(30).align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center)
                    .style(move |_| p.icon_placeholder()).into()
            }
        };
        let spans = highlighted_name(&entry.name, search.match_indices(index), 54)
            .into_iter().map(|(value, matched)| span::<(), _>(value).color(if matched { p.accent_bright } else { title_color }))
            .collect::<Vec<_>>();
        let name = rich_text(spans).size(16);
        let mut labels = column![name].width(Length::Fill);
        if !entry.description.trim().is_empty() {
            labels = labels.push(text(shorten(&entry.description, 65)).size(11).color(p.muted));
        }
        let content = row![
            icon,
            labels,
            container(if selected { keycap::key("enter", true, p) } else { text("").into() }).width(25),
        ].align_y(Alignment::Center).spacing(10);
        results = results.push(button(content)
            .width(Length::Fill)
            .height(u32::from(window_layout::APP_ROW_HEIGHT))
            .padding([3, 9])
            .style(move |_, status| p.result(selected, status))
            .on_press_maybe((!launching).then_some(Message::ActivateRow(entry.path.clone()))));
    }

    let divider = || container(text("")).width(Length::Fill).height(1).style(move |_| p.divider());
    let footer = footer(p, "", "Open", !launching && search.selected().is_some(), search.result_count() > 1, id, Message::Command(Command::Close));

    let layout = column![search_field, header, results.height(Length::Fill), divider(), footer]
        .spacing(9)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(14);
    container(layout).width(Length::Fill).height(Length::Fill).style(move |_| rounded_panel(p)).into()
}

fn shorten(value: &str, limit: usize) -> String {
    let normalized = value.replace(['\n', '\r', '\t'], " ");
    let mut chars = normalized.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { format!("{prefix}…") } else { prefix }
}

pub fn plugin_search<'a>(query: &'a str, state: &'a crate::plugins::PluginSearch, theme: &'a LauncherTheme, id: iced::window::Id, name_hint: Option<&'a str>) -> Element<'a, Message> {
    let p = theme.palette;
    let field = text_input("Search extension…", query).id(Id::new(SEARCH_ID))
        .on_input(Message::QueryChanged).size(22).padding([12, 14]).width(Length::Fill)
        .style(move |_, status| p.input(status));
    let name = state.presentation.as_ref().map_or(name_hint.unwrap_or("Extension"), |value| value.name.as_str());
    let heading = state.active.as_ref().map_or_else(|| name.to_owned(), |value| {
        let mut heading = shorten(name, 44);
        if let Some(mode) = &value.mode { heading.push_str(&format!(" · {}", shorten(mode, 24))); }
        if let Some(cwd) = &value.cwd { heading.push_str(&format!(" · {}", shorten(cwd, 40))); }
        heading
    });
    let artwork: Element<'a, Message> = state.presentation.as_ref().and_then(|value| value.icon.as_ref())
        .map_or_else(|| text("◇").size(14).color(p.accent_bright).into(), |handle| image(handle.clone()).width(18).height(18).into());
    let header = row![artwork, text(heading).size(12).color(p.muted)].spacing(6).align_y(Alignment::Center);
    let mut results = Column::new().spacing(3).width(Length::Fill);
    if state.busy {
        results = results.push(text("Waiting for plugin…").size(14).color(p.muted));
    } else if let Some(reply) = &state.reply {
        if reply.items.is_empty() { results = results.push(text("No matching results").size(14).color(p.muted)); }
        for (index, item) in reply.items.iter().enumerate() {
            let selected = state.selected == index;
            let mut labels = column![text(shorten(&item.title, 64)).size(if reply.items.len() == 1 { 20 } else { 16 }).color(if selected { p.selection_text } else { p.foreground })].width(Length::Fill);
            if let Some(subtitle) = &item.subtitle { labels = labels.push(text(shorten(subtitle, 70)).size(11).color(p.muted)); }
            let action = item.actions.first().map_or("", |action| action.label.as_str());
            let content = row![labels, text(if selected { shorten(action, 24) } else { String::new() }).size(12).color(p.accent_bright)].spacing(8).align_y(Alignment::Center);
            results = results.push(button(content).width(Length::Fill).height(u32::from(window_layout::PLUGIN_ROW_HEIGHT)).padding([4, 9])
                .style(move |_, status| p.result(selected, status))
                .on_press(Message::PluginInvokeRow(state.generation(), item.id.clone())));
        }
    } else if let Some(notice) = &state.notice {
        results = results.push(text(shorten(notice, 240)).size(14).color(p.foreground));
    }
    let action = state.reply.as_ref().and_then(|r| r.items.get(state.selected)).and_then(|i| i.actions.first()).map(|a| shorten(&a.label, 24));
    let footer = footer(p, "", action.as_deref().unwrap_or("Action"), !state.busy && action.is_some(), state.reply.as_ref().is_some_and(|r| r.items.len() > 1), id, Message::Command(Command::Close));
    let layout = column![field, header, results.height(Length::Fill),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer]
        .spacing(9).width(Length::Fill).height(Length::Fill).padding(14);
    container(layout).width(Length::Fill).height(Length::Fill).style(move |_| rounded_panel(p)).into()
}

pub fn actions<'a>(state: &'a crate::actions::Palette, theme: &'a LauncherTheme, id: iced::window::Id) -> Element<'a, Message> {
    let p = theme.palette;
    let mut header = column![text("Actions").size(22).color(p.accent_bright), text(shorten(&state.title, 80)).size(16).color(p.foreground)].spacing(4);
    if let Some(preview) = &state.preview { header = header.push(text(shorten(preview, 110)).size(12).color(p.muted)); }
    let start = state.selected.saturating_sub(5);
    let end = (start + 6).min(state.choices.len());
    let mut rows = Column::new().spacing(3).width(Length::Fill);
    for index in start..end {
        let selected = state.selected == index;
        let content = row![text(shorten(&state.choices[index].0, 85)).size(16).width(Length::Fill), container(if selected { keycap::key("enter", true, p) } else { text("").into() }).width(25)].align_y(Alignment::Center);
        rows = rows.push(button(content).width(Length::Fill).height(u32::from(window_layout::ACTION_ROW_HEIGHT)).padding([4,9]).style(move |_, status| p.result(selected, status)).on_press(Message::ChooseAction(state.token, index)));
    }
    let footer = footer(p, "Actions", "Run", false, state.choices.len() > 1, id, Message::Escape(id));
    container(column![header, container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), rows.height(Length::Fill), footer].spacing(9).padding(14).width(Length::Fill).height(Length::Fill)).width(Length::Fill).height(Length::Fill).style(move |_| rounded_panel(p)).into()
}

fn hint<'a>(keys: &str, label: &str, p: Palette) -> Element<'a, Message> {
    row![keycap::keys(keys, true, p), text(label.to_owned()).size(11).color(p.muted)]
        .spacing(4).align_y(Alignment::Center).into()
}

fn footer<'a>(p: Palette, context: &str, primary: &str, actions: bool, navigate: bool, id: iced::window::Id, dismiss: Message) -> Element<'a, Message> {
    let is_palette = matches!(&dismiss, Message::Escape(_));
    let mut footer = row![text("»").size(18).color(p.accent_bright), text(shorten(context, 22)).size(11).color(p.muted).width(Length::Fill)]
        .spacing(8).align_y(Alignment::Center);
    if navigate { footer = footer.push(hint("up+down", "Navigate", p)); }
    if actions || is_palette { footer = footer.push(hint("enter", primary, p)); }
    if !is_palette {
        footer = footer.push(button(hint("alt+enter", "Actions", p)).padding(2)
            .style(move |_, status| p.result(false, status)).on_press_maybe(actions.then_some(Message::ToggleActions(id))));
    }
    footer.push(button(hint("esc", if is_palette { "Back" } else { "Dismiss" }, p)).padding(2)
        .style(move |_, status| p.result(false, status)).on_press(dismiss)).into()
}

// Transparent outer surface is configured only for the launcher daemon.
// Manager and shared keycaps retain their existing styles.
fn rounded_panel(p: Palette) -> container::Style {
    p.panel().border(Border { color: p.border, width: 1.0, radius: window_layout::RADIUS.into() })
}
