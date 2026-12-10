//! Layout only. All colors and reusable widget styles live in theme.rs and themes/*.toml.
use crate::app::{Message, Notice, SEARCH_ID};
use crate::{icons::IconCache, theme::LauncherTheme, window_layout};
use iced::widget::{Column, Id, button, column, container, image, rich_text, row, span, text, text_input};
use iced::{Alignment, Border, Color, Element, Length};
use oml_core::{Search, VISIBLE_RESULTS, highlighted_name};
use oml_platform::Command;
use oml_plugin_sdk::presentation::{Icon, ListPresentation, StatusKind, Tone};
use oml_design_system::{Palette, keycap};

pub fn launcher<'a>(search: &'a Search, icons: &'a IconCache, theme: &'a LauncherTheme, scanning: bool, launching: bool, notice: Option<&'a Notice>, id: iced::window::Id) -> Element<'a, Message> {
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
        text(notice.map_or(heading, Notice::text)).size(12).color(if notice.is_some_and(Notice::is_error) { p.danger } else { p.muted }).width(Length::Fill),
        text(count).size(12).color(p.muted),
    ].align_y(Alignment::Center);

    let mut results = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
    if search.result_count() == 0 {
        let (title, detail) = if scanning && search.catalogue_count() == 0 {
            ("Discovering applications", "Reading installed application metadata…")
        } else if search.catalogue_count() == 0 && notice.is_some_and(Notice::is_error) {
            ("Application discovery unavailable", "Reopen the launcher to retry.")
        } else if search.catalogue_count() == 0 {
            ("No applications found", "Reopen the launcher to refresh the catalogue.")
        } else {
            ("No matching applications", "Try another search.")
        };
        results = results.push(status(title, detail, false, p));
    }
    for index in range.clone() {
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

    let results = result_viewport(results, search.result_count(), range, window_layout::APP_ROW_HEIGHT, p);
    panel(column![search_field, header, results, divider(), footer], p)
}

fn shorten(value: &str, limit: usize) -> String {
    let normalized = value.replace(['\n', '\r', '\t'], " ");
    let mut chars = normalized.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { format!("{prefix}…") } else { prefix }
}

/// A direct command starts with a neutral opening state, not the app list.
pub fn opening_command(theme: &LauncherTheme, id: iced::window::Id) -> Element<'_, Message> {
    let p = theme.palette;
    panel(column![status("Opening extension…", "Preparing the requested command.", false, p),
        container(text("")).height(Length::Fill),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()),
        footer(p, "", "Open", false, false, id, Message::Command(Command::Close))], p)
}

pub fn plugin_search<'a>(query: &'a str, state: &'a crate::plugins::PluginSearch, theme: &'a LauncherTheme, id: iced::window::Id, name_hint: Option<&'a str>) -> Element<'a, Message> {
    let p = theme.palette;
    if state.rich_view { return presented_search(query, state, p, id); }
    let field = text_input("Search extension…", query).id(Id::new(SEARCH_ID))
        .on_input(Message::QueryChanged).size(22).padding([12, 14]).width(Length::Fill)
        .style(move |_, status| p.input(status));
    let name = state.presentation.as_ref().map_or(name_hint.unwrap_or("Extension"), |value| value.name.as_str());
    let heading = state.active.as_ref().map_or_else(|| name.to_owned(), |value| {
        let mut heading = shorten(name, 44);
        if let Some(command) = &value.command { heading.push_str(&format!(" · {}", shorten(command, 24))); }
        if let Some(mode) = &value.mode { heading.push_str(&format!(" · {}", shorten(mode, 24))); }
        if let Some(cwd) = &value.cwd { heading.push_str(&format!(" · {}", shorten(cwd, 40))); }
        heading
    });
    let artwork: Element<'a, Message> = state.presentation.as_ref().and_then(|value| value.icon.as_ref())
        .map_or_else(|| text("◇").size(14).color(p.accent_bright).into(), |handle| image(handle.clone()).width(18).height(18).into());
    let mut header = row![artwork, text(heading).size(12).color(p.muted).width(Length::Fill)].spacing(6).align_y(Alignment::Center);
    if let Some(reply) = &state.reply && reply.items.len() > VISIBLE_RESULTS {
        let range = window_layout::action_range(reply.items.len(), state.selected);
        header = header.push(text(format!("{}–{} of {}", range.start + 1, range.end, reply.items.len())).size(12).color(p.muted));
    }
    let mut results = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
    if state.busy {
        results = results.push(status("Working…", "Waiting for the extension.", false, p));
    } else if let Some(reply) = &state.reply {
        if reply.items.is_empty() {
            results = results.push(status("No matching results", "Try another query.", false, p));
        }
        for index in window_layout::action_range(reply.items.len(), state.selected) {
            let item = &reply.items[index];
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
        let heading = if notice.is_error() { "Extension error" } else { "Extension status" };
        results = results.push(status(heading, shorten(notice.text(), 240), notice.is_error(), p));
    }
    let action = state.reply.as_ref().and_then(|r| r.items.get(state.selected)).and_then(|i| i.actions.first()).map(|a| shorten(&a.label, 24));
    let footer = footer(p, "", action.as_deref().unwrap_or("Action"), !state.busy && action.is_some(), state.reply.as_ref().is_some_and(|r| r.items.len() > 1), id, Message::Command(Command::Close));
    panel(column![field, header, results.height(Length::Fill),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
}

// Host-owned semantic glyphs. No plugin-supplied paths or markup.
fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Circle => "○", Icon::CheckCircle => "✓", Icon::Clock => "◷",
        Icon::Calendar => "▦", Icon::People => "♙", Icon::Repeat => "↻",
        Icon::Video => "▣", Icon::Link => "↗", Icon::Copy => "⧉", Icon::Info => "ⓘ", Icon::Warning => "!",
    }
}

fn tone_color(tone: Tone, selected: bool, p: Palette) -> Color {
    match tone {
        Tone::Normal if selected => p.selection_text,
        Tone::Normal => p.foreground,
        Tone::Muted => p.muted,
        Tone::Accent => p.accent_bright,
    }
}

/// A group header is repeated at the start of a page when its group spans
/// multiple pages. All selectable rows still refer to the flat result list.
fn visible_group_headers(list: &ListPresentation, range: std::ops::Range<usize>) -> Vec<(usize, &oml_plugin_sdk::presentation::Group)> {
    let mut offset = 0;
    let mut headers = Vec::new();
    if range.is_empty() { return headers; }
    for group in &list.groups {
        let end = offset + group.result_ids.len();
        if offset < range.end && end > range.start {
            headers.push((offset.max(range.start), group));
        }
        offset = end;
    }
    headers
}

// Group headings consume viewport space too. Choose the largest range that
// fits the fixed window, including a repeated heading on a continued group.
fn rich_range(list: &ListPresentation, count: usize, selected: usize) -> std::ops::Range<usize> {
    // One filter shares the compact search header. Multiple filters retain
    // their own row; budget for the three-line summary conservatively.
    let budget = if list.filters.len() <= 1 { 350 } else { 316 };
    for capacity in (1..=window_layout::RICH_VISIBLE_ROWS).rev() {
        let range = window_layout::viewport_range(count, selected, capacity);
        let headers = visible_group_headers(list, range.clone()).len();
        let height = range.len() * usize::from(window_layout::RICH_ROW_HEIGHT + window_layout::ROW_GAP)
            + headers * usize::from(20 + window_layout::ROW_GAP);
        if height <= budget { return range; }
    }
    window_layout::viewport_range(count, selected, 1)
}

fn presented_status<'a>(reply: &'a crate::plugins::PluginReply, list: &'a ListPresentation, kind: StatusKind, generation: u64, p: Palette) -> Element<'a, Message> {
    let summary = list.summary.as_ref().expect("validated status summary");
    let error = kind == StatusKind::Error;
    let mut content = column![
        text(glyph(if error { Icon::Warning } else { Icon::Info })).size(28).color(if error { p.danger } else { p.accent_bright }),
        text(summary.title.as_str()).size(22).color(p.foreground),
        text(summary.subtitle.as_deref().unwrap_or("")).size(14).color(p.muted),
    ].spacing(10).align_x(Alignment::Center).width(Length::Fill);
    let mut footer = row![text("»").size(18).color(p.accent_bright), text("Extension status").size(11).color(p.muted).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
    if let Some(item) = reply.items.first() && let Some(action) = item.actions.first() {
        content = content.push(button(row![text(action.label.as_str()).size(14), keycap::key("enter", true, p)].spacing(12).align_y(Alignment::Center))
            .padding([9, 14]).style(move |_, status| p.result(true, status))
            .on_press(Message::PluginInvokeRow(generation, item.id.clone())));
        footer = footer.push(hint("enter", &action.label, p));
    }
    footer = footer.push(button(hint("esc", "Dismiss", p)).padding(2)
        .style(move |_, status| p.result(false, status)).on_press(Message::Command(Command::Close)));
    panel(column![container(content).width(Length::Fill).height(Length::Fill).align_y(iced::alignment::Vertical::Center),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
}

fn filter_control<'a>(filter: &oml_plugin_sdk::presentation::Filter, state: &crate::plugins::PluginSearch, p: Palette, inline: bool) -> Option<Element<'a, Message>> {
    let option = filter.options.iter().find(|option| option.id == filter.selected)?;
    let label = if inline { shorten(&option.label, 22) } else { format!("{}: {}", shorten(&filter.label, 10), shorten(&option.label, 12)) };
    Some(button(row![text(label).size(12).color(p.foreground), text("▾").size(14).color(p.muted)]
        .spacing(8).align_y(Alignment::Center))
        .padding([8, 10]).style(move |_, status| p.filter_control(status))
        .on_press_maybe((state.filters_interactive() && state.reply.is_some()).then(|| Message::OpenFilter(state.generation(), filter.id.clone()))).into())
}

fn leading_marker<'a>(icon: Icon, marker_rgb: Option<[u8; 3]>, tone: Tone, selected: bool, p: Palette) -> Element<'a, Message> {
    let color = p.identity_marker(marker_rgb, selected, tone == Tone::Muted);
    if matches!(icon, Icon::Circle | Icon::CheckCircle) {
        let mark = if icon == Icon::CheckCircle { "✓" } else { "" };
        container(text(mark).size(11).color(color)).width(18).height(18)
            .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center)
            .style(move |_| container::Style::default().border(Border { color, width: 1.5, radius: 9.0.into() })).into()
    } else {
        text(glyph(icon)).size(18).color(if marker_rgb.is_some() { color } else { tone_color(tone, selected, p) }).into()
    }
}

fn presented_search<'a>(query: &'a str, state: &'a crate::plugins::PluginSearch, p: Palette, id: iced::window::Id) -> Element<'a, Message> {
    if !state.busy && let Some(reply) = &state.reply && let Some(list) = &reply.list && let Some(kind) = list.status {
        return presented_status(reply, list, kind, state.generation(), p);
    }
    let field = text_input(state.search_placeholder.as_deref().unwrap_or("Search extension…"), query)
        .id(Id::new(SEARCH_ID)).on_input(Message::QueryChanged).size(18).padding([8, 12])
        .width(Length::Fill).style(move |_, status| p.input(status));
    let mut search_header = row![field].spacing(8).align_y(Alignment::Center);
    if let Some(filter) = &state.header_filter && let Some(control) = filter_control(filter, state, p, true) {
        search_header = search_header.push(control).push(keycap::keys("alt+down", true, p));
    }
    let mut body = Column::new().spacing(6).width(Length::Fill);
    let mut count = String::new();
    if state.busy && !state.retained_list() {
        body = body.push(status("Working…", "Waiting for the extension.", false, p));
    } else if let Some(reply) = &state.reply && let Some(list) = &reply.list {
        if let Some(summary) = &list.summary {
            let mut primary = column![text(shorten(&summary.title, 38)).size(20).color(p.foreground)].spacing(3).width(Length::Fill);
            if let Some(subtitle) = &summary.subtitle { primary = primary.push(text(shorten(subtitle, 52)).size(12).color(p.muted)); }
            let mut heading = row![primary].spacing(16).align_y(Alignment::Center);
            if let Some(secondary) = &summary.secondary {
                let mut next = column![text(shorten(&secondary.label, 25)).size(11).color(p.muted),
                    text(shorten(&secondary.value, 34)).size(14).color(p.foreground)].spacing(3).width(Length::Fill);
                if let Some(detail) = &secondary.detail {
                    next = next.push(text(shorten(detail, 44)).size(12).color(p.accent_bright));
                }
                heading = heading.push(next);
            }
            body = body.push(container(heading).height(64).align_y(iced::alignment::Vertical::Center));
        }
        if list.filters.len() > 1 {
            let mut controls = iced::widget::Row::new().spacing(6).align_y(Alignment::Center);
            for filter in &list.filters {
                if let Some(control) = filter_control(filter, state, p, false) { controls = controls.push(control); }
            }
            if state.filters_interactive() { controls = controls.push(hint("alt+down", "Filter", p)); }
            body = body.push(controls);
        }
        let range = rich_range(list, reply.items.len(), state.selected);
        count = if range.is_empty() { "0 results".into() } else { format!("{}–{} of {}", range.start + 1, range.end, reply.items.len()) };
        let headers = visible_group_headers(list, range.clone());
        if range.is_empty() { body = body.push(status("No matching results", "Try another query.", false, p)); }
        let mut rows = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
        for index in range.clone() {
            if let Some((_, group)) = headers.iter().find(|(start, _)| *start == index) {
                let mut heading = row![text(shorten(&group.title, 42)).size(12).color(p.foreground)].spacing(8).align_y(Alignment::Center);
                if let Some(subtitle) = &group.subtitle { heading = heading.push(text(shorten(subtitle, 36)).size(11).color(p.muted)); }
                rows = rows.push(container(heading).padding([0, 8]).height(20).align_y(iced::alignment::Vertical::Center));
            }
            let item = &reply.items[index];
            let selected = state.selected == index;
            let decoration = list.rows.iter().find(|row| row.result_id == item.id);
            let tone = decoration.map_or(Tone::Normal, |row| row.tone);
            let color = tone_color(tone, selected, p);
            let mut content = iced::widget::Row::new().spacing(8).align_y(Alignment::Center);
            if let Some(icon) = decoration.and_then(|row| row.leading_icon) {
                content = content.push(container(leading_marker(icon, decoration.and_then(|row| row.marker_rgb), tone, selected, p)).width(22).align_x(iced::alignment::Horizontal::Center));
            } else if list.rows.iter().any(|row| row.leading_icon.is_some()) {
                content = content.push(container(text("")).width(22));
            }
            if list.rows.iter().any(|row| row.leading_text.is_some()) {
                content = content.push(container(text(shorten(decoration.and_then(|row| row.leading_text.as_deref()).unwrap_or(""), 22)).size(12).color(color)).width(108));
            }
            let mut labels = column![text(shorten(&item.title, 64)).size(15).color(color)].width(Length::Fill);
            if let Some(subtitle) = &item.subtitle { labels = labels.push(text(shorten(subtitle, 50)).size(11).color(p.muted)); }
            content = content.push(labels);
            if let Some(decoration) = decoration {
                for accessory in &decoration.accessories {
                    let color = tone_color(accessory.tone, selected, p);
                    let mut entry = iced::widget::Row::new().spacing(3).align_y(Alignment::Center);
                    if let Some(icon) = accessory.icon { entry = entry.push(text(glyph(icon)).size(14).color(color)); }
                    if let Some(value) = &accessory.text { entry = entry.push(text(shorten(value, 8)).size(11).color(color)); }
                    content = content.push(entry);
                }
            }
            rows = rows.push(button(content).width(Length::Fill).height(u32::from(window_layout::RICH_ROW_HEIGHT)).padding([3, 8])
                .style(move |_, status| p.result(selected, status))
                .on_press_maybe((!state.busy).then(|| Message::PluginInvokeRow(state.generation(), item.id.clone()))));
        }
        body = body.push(result_viewport(rows, reply.items.len(), range, window_layout::RICH_ROW_HEIGHT, p));
    } else if let Some(notice) = &state.notice {
        body = body.push(status(if notice.is_error() { "Extension error" } else { "Extension status" }, shorten(notice.text(), 240), notice.is_error(), p));
    }
    let action = state.reply.as_ref().and_then(|reply| reply.items.get(state.selected).and_then(|item| {
        if reply.list.as_ref().is_some_and(|list| list.details_on_activate.contains(&item.id)) { Some("View details".to_owned()) }
        else { item.actions.first().map(|action| shorten(&action.label, 24)) }
    }));
    let name = state.presentation.as_ref().map_or("Extension", |value| value.name.as_str());
    let context = if state.retained_list() && let Some(notice) = &state.notice { notice.text().to_owned() }
        else if count.is_empty() { shorten(name, 22) } else { count };
    let footer = footer(p, &context, action.as_deref().unwrap_or("Action"), !state.busy && action.is_some(), state.reply.as_ref().is_some_and(|reply| reply.items.len() > 1), id, Message::Command(Command::Close));
    panel(column![search_header, body.height(Length::Fill), container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
}

pub fn actions<'a>(state: &'a crate::actions::Palette, theme: &'a LauncherTheme, id: iced::window::Id) -> Element<'a, Message> {
    let p = theme.palette;
    use crate::actions::PaletteKind;
    let heading = match state.kind { PaletteKind::Actions => "Actions", PaletteKind::Filter => "Choose filter", PaletteKind::Details => "Details" };
    let detail_mode = state.kind == PaletteKind::Details && !state.fields.is_empty();
    let mut header = column![text(heading).size(if detail_mode { 14 } else { 22 }).color(p.accent_bright), text(shorten(&state.title, 120)).size(if detail_mode { 23 } else { 16 }).color(p.foreground)].spacing(5);
    if state.kind == PaletteKind::Details && !state.fields.is_empty() {
        let mut fields = Column::new().spacing(5).width(Length::Fill);
        for field in &state.fields {
            let icon = field.icon.map_or("", glyph);
            fields = fields.push(row![text(icon).size(16).color(p.muted).width(22),
                text(field.label.as_str()).size(13).color(p.muted).width(110),
                text(field.value.as_str()).size(14).color(p.foreground).width(Length::Fill)]
                .spacing(8).align_y(Alignment::Center));
        }
        let height = (state.fields.len() as u16 * 28 + 12).min(220);
        header = header.push(iced::widget::scrollable(fields).height(u32::from(height)));
    } else if let Some(preview) = &state.preview {
        if state.kind == PaletteKind::Details {
            header = header.push(iced::widget::scrollable(text(preview.as_str()).size(14).color(p.foreground)).height(170));
        } else {
            let context = if state.fields.is_empty() {
                preview.lines().filter(|line| !line.trim().is_empty()).take(2).collect::<Vec<_>>().join("  ·  ")
            } else { state.fields.iter().take(2).map(|field| field.value.as_str()).collect::<Vec<_>>().join("  ·  ") };
            header = header.push(text(shorten(&context, 100)).size(12).color(p.muted));
        }
    }
    let range = if detail_mode { window_layout::viewport_range(state.choices.len(), state.selected, 4) } else { window_layout::action_range(state.choices.len(), state.selected) };
    let mut rows = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
    for index in range.clone() {
        let selected = state.selected == index;
        let color = if selected { p.selection_text } else { p.foreground };
        let mut content = iced::widget::Row::new().spacing(8).align_y(Alignment::Center);
        if !state.fields.is_empty() {
            content = content.push(text(state.action_icon(index).map_or("", glyph)).size(16).color(if selected { p.selection_text } else { p.muted }).width(22));
        }
        content = content.push(text(shorten(&state.choices[index].0, 85)).size(16).color(color).width(Length::Fill))
            .push(container(if selected { keycap::key("enter", true, p) } else { text("").into() }).width(25));
        rows = rows.push(button(content).width(Length::Fill).height(u32::from(window_layout::ACTION_ROW_HEIGHT)).padding([4,9]).style(move |_, status| p.result(selected, status)).on_press(Message::ChooseAction(state.token, index)));
    }
    let primary = if state.kind == PaletteKind::Filter { "Select" } else if detail_mode {
        state.choices.get(state.selected).map_or("Run", |choice| choice.0.as_str())
    } else { "Run" };
    let footer = footer(p, heading, primary, false, state.choices.len() > 1, id, Message::Escape(id));
    let rows = result_viewport(rows, state.choices.len(), range, window_layout::ACTION_ROW_HEIGHT, p);
    panel(column![header, rows, container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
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

// One shell for every view. The macOS native mask clips the actual surface;
// the inset on other platforms remains independent of the compositor.
fn panel<'a>(content: Column<'a, Message>, p: Palette) -> Element<'a, Message> {
    let content = content
        .spacing(9)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(f32::from(window_layout::CONTENT_PADDING));
    let surface = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| rounded_panel(p));
    container(surface)
        .padding(f32::from(window_layout::PANEL_INSET))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn status<'a>(title: &str, detail: impl Into<String>, error: bool, p: Palette) -> Element<'a, Message> {
    container(column![
        text(title.to_owned()).size(17).color(if error { p.danger } else { p.foreground }),
        text(detail.into()).size(13).color(p.muted),
    ].spacing(6))
        .padding([8, 12])
        .width(Length::Fill)
        .into()
}

// Always reserve the narrow gutter to keep rows stable as the result count
// changes. The indicator is passive: existing wheel and keyboard routing own
// all navigation, and the thumb follows the actual visible range.
fn result_viewport<'a>(rows: Column<'a, Message>, total: usize, range: std::ops::Range<usize>, row_height: u16, p: Palette) -> Element<'a, Message> {
    let indicator: Element<'a, Message> = if let Some((track, top, thumb)) = window_layout::scroll_thumb(total, range, row_height) {
        let marker = container(text(""))
            .width(3)
            .height(thumb)
            .style(move |_| indicator_style(Color { a: 0.65, ..p.muted }));
        let position = column![container(text("")).height(top), marker]
            .width(3)
            .height(track);
        container(position).width(3).height(track)
            .style(move |_| indicator_style(p.border)).into()
    } else {
        container(text("")).width(3).into()
    };
    row![rows.height(Length::Fill), indicator]
        .spacing(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Start)
        .into()
}

fn indicator_style(color: Color) -> container::Style {
    container::Style::default().background(color).border(Border {
        radius: 2.0.into(),
        ..Border::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oml_plugin_sdk::presentation::Group;

    #[test]
    fn group_headers_follow_visible_range_and_repeat_for_continuations() {
        let list = ListPresentation { groups: vec![
            Group { id: "first".into(), title: "First".into(), subtitle: None, result_ids: (0..4).map(|i| format!("row-{i}")).collect() },
            Group { id: "second".into(), title: "Second".into(), subtitle: None, result_ids: (4..9).map(|i| format!("row-{i}")).collect() },
        ], ..Default::default() };
        let headers = visible_group_headers(&list, 2..7);
        assert_eq!(headers.iter().map(|(index, group)| (*index, group.id.as_str())).collect::<Vec<_>>(), vec![(2, "first"), (4, "second")]);
        assert_eq!(visible_group_headers(&list, 4..9)[0].0, 4);
        assert!(visible_group_headers(&list, 9..9).is_empty());
        assert!(visible_group_headers(&list, 3..3).is_empty());
    }

    #[test]
    fn rich_range_accounts_for_group_headers() {
        let groups = (0..15).map(|i| Group { id: format!("group-{i}"), title: format!("Group {i}"), subtitle: None, result_ids: vec![format!("row-{i}")] }).collect();
        let list = ListPresentation { groups, ..Default::default() };
        for selected in 0..15 {
            let range = rich_range(&list, 15, selected);
            assert!(range.contains(&selected));
            assert_eq!(range.len(), 5);
        }
        assert_eq!(rich_range(&ListPresentation::default(), 15, 0), 0..8);
    }

}
