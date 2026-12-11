//! Layout only. All colors and reusable widget styles live in theme.rs and themes/*.toml.
use crate::actions::{Palette as ActionPalette, PaletteKind};
use crate::semantic_icons::{chevron_down, semantic_icon};
use crate::app::{Message, Notice, GRID_JUMP_ID, GRID_PREVIEW_SCROLL_ID, RICH_SCROLL_ID, SEARCH_ID};
use crate::{icons::IconCache, theme::LauncherTheme, window_layout};
use iced::widget::{Column, Id, button, column, container, image, rich_text, row, span, text, text_input};
use iced::{Alignment, Border, Color, Element, Length};
use oml_core::{Search, VISIBLE_RESULTS, highlighted_name};
use oml_platform::Command;
use oml_plugin_sdk::presentation::{GridControlKind, Icon, ListPresentation, StatusKind, Tone};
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

pub fn plugin_search<'a>(query: &'a str, state: &'a crate::plugins::PluginSearch, theme: &'a LauncherTheme, id: iced::window::Id, name_hint: Option<&'a str>, overlay: Option<&'a ActionPalette>) -> Element<'a, Message> {
    let p = theme.palette;
    if state.grid_view { return presented_grid(state, p, id); }
    if state.rich_view {
        let base = presented_search(query, state, p, id, overlay.map(|menu| menu.kind));
        // Always retain the same base widget tree, even when the popup closes.
        let mut layers = iced::widget::stack([base]);
        if let Some(overlay) = overlay { layers = layers.push(palette_overlay(overlay, p)); }
        return layers.into();
    }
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

fn tone_color(tone: Tone, selected: bool, p: Palette) -> Color {
    match tone {
        Tone::Normal if selected => p.selection_text,
        Tone::Normal => p.foreground,
        Tone::Muted => p.muted,
        Tone::Accent => p.accent_bright,
    }
}

fn presented_status<'a>(reply: &'a crate::plugins::PluginReply, list: &'a ListPresentation, kind: StatusKind, generation: u64, p: Palette, id: iced::window::Id, nested: bool) -> Element<'a, Message> {
    let summary = list.summary.as_ref().expect("validated status summary");
    let error = kind == StatusKind::Error;
    let mut content = column![
        semantic_icon(if error { Icon::Warning } else { Icon::Info }, if error { p.danger } else { p.accent_bright }, 28),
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
    footer = footer.push(button(hint("esc", if nested { "Back" } else { "Dismiss" }, p)).padding(2)
        .style(move |_, status| p.result(false, status)).on_press(if nested { Message::PluginBack(id) } else { Message::Command(Command::Close) }));
    panel(column![container(content).width(Length::Fill).height(Length::Fill).align_y(iced::alignment::Vertical::Center),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
}

fn menu_icon<'a>(icon: Option<Icon>, color: Color, width: u32) -> Element<'a, Message> {
    let content: Element<'a, Message> = icon.map_or_else(|| text("").into(), |icon| semantic_icon(icon, color, 16));
    container(content).width(width).align_x(iced::alignment::Horizontal::Center).into()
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
    semantic_icon(icon, if marker_rgb.is_some() || matches!(icon, Icon::Circle | Icon::CheckCircle) { color } else { tone_color(tone, selected, p) }, 20)
}

// Only split a conventional time range; arbitrary plugin labels remain intact.
fn leading_label<'a>(value: &str, color: Color, muted: Color) -> Element<'a, Message> {
    let is_time = |s: &str| s.len() == 5 && s.as_bytes()[2] == b':' && s.bytes().enumerate().all(|(i, b)| i == 2 || b.is_ascii_digit());
    if let Some((start, end)) = value.split_once(" – ") && is_time(start) && is_time(end) {
        rich_text(vec![span::<(), _>(start.to_owned()).color(color), span::<(), _>(format!(" – {end}")).color(muted)]).size(12).line_height(iced::Pixels(16.0)).into()
    } else {
        text(shorten(value, 22)).size(12).line_height(iced::Pixels(16.0)).color(color).into()
    }
}

/// Host-rendered grid in the shared dedicated workspace. Cell labels and markers are presentation only;
/// both mouse and keyboard invoke the same validated result lease.
fn presented_grid<'a>(state: &'a crate::plugins::PluginSearch, p: Palette, id: iced::window::Id) -> Element<'a, Message> {
    let Some((reply, list, grid)) = state.reply.as_ref().and_then(|reply| {
        let list = reply.list.as_ref()?;
        Some((reply, list, list.grid.as_ref()?))
    }) else {
        let body = if let Some(notice) = &state.notice {
            status("Extension error", shorten(notice.text(), 180), notice.is_error(), p)
        } else { status("Working…", "Waiting for the extension.", false, p) };
        return panel(column![body, container(text("")).height(Length::Fill),
            button(hint("esc", "Dismiss", p)).style(move |_, status| p.result(false, status)).on_press(Message::Escape(id))], p);
    };
    let summary = list.summary.as_ref().expect("validated grid summary");
    let control = |kind, glyph: &'static str| -> Option<Element<'a, Message>> {
        let entry = grid.controls.iter().find(|entry| entry.kind == kind)?;
        let item = reply.items.iter().find(|item| item.id == entry.result_id)?;
        let label = if glyph.is_empty() { shorten(&item.title, 10) } else { glyph.to_owned() };
        Some(button(container(text(label).size(14).color(p.foreground)).width(Length::Fill).height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center))
            .width(if glyph.is_empty() { Length::Fixed(84.0) } else { Length::Fixed(28.0) }).height(28).padding([2, 6])
            .style(move |_, status| p.filter_control(status))
            .on_press_maybe((!state.busy).then_some(Message::GridControl(state.generation(), kind))).into())
    };
    let jump = state.date_jump();
    let title: Element<'a, Message> = if jump.is_some() {
        button(row![text(shorten(&summary.title, 24)).size(20).color(p.foreground),
            chevron_down(p.muted, 16)].spacing(8).align_y(Alignment::Center))
            .padding([3, 5]).style(move |_, status| p.result(false, status))
            .on_press(Message::GridJumpOpen(state.generation())).into()
    } else { text(shorten(&summary.title, 24)).size(20).color(p.foreground).into() };
    let mut header = row![container(title).width(Length::Fill)]
        .spacing(4).align_y(Alignment::Center);
    for (kind, glyph) in [(GridControlKind::PreviousLarge, "«"), (GridControlKind::Previous, "‹"),
        (GridControlKind::Next, "›"), (GridControlKind::NextLarge, "»")] {
        if grid.date_jump.is_some() && matches!(kind, GridControlKind::PreviousLarge | GridControlKind::NextLarge) { continue; }
        if let Some(button) = control(kind, glyph) { header = header.push(button); }
    }
    if grid.date_jump.is_some() && let Some(button) = control(GridControlKind::Reset, "") { header = header.push(button); }
    let mut body = Column::new().spacing(3).width(Length::Fill);
    if !grid.headings.is_empty() {
        let mut headings = iced::widget::Row::new().spacing(3).width(Length::Fill);
        if !grid.row_headings.is_empty() {
            headings = headings.push(container(text(if grid.date_jump.is_some() { "Wk" } else { "" }).size(11).color(p.muted)).width(28).height(20)
                .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center));
        }
        for label in &grid.headings {
            headings = headings.push(container(text(shorten(label, 6)).size(12).color(p.muted))
                .width(Length::Fill).height(20).align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center));
        }
        body = body.push(headings);
    }
    let selected_id = reply.items.get(state.selected).map(|item| item.id.as_str());
    for (index, cells) in grid.cells.chunks(usize::from(grid.columns)).enumerate() {
        let mut lane = iced::widget::Row::new().spacing(3).width(Length::Fill);
        if let Some(label) = grid.row_headings.get(index) {
            lane = lane.push(container(text(shorten(label, 6)).size(11).color(p.muted)).width(28)
                .height(u32::from(window_layout::GRID_CELL_HEIGHT))
                .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center));
        }
        for cell in cells {
            let selected = cell.result_id.as_deref().is_some_and(|id| Some(id) == selected_id);
            let color = if cell.highlighted { p.accent_bright }
                else if selected && grid.date_jump.is_some() { p.selection_text }
                else if cell.result_id.is_none() && grid.date_jump.is_some() { p.calendar_adjacent_date() }
                else { tone_color(cell.tone, selected, p) };
            let mut markers = iced::widget::Row::new().spacing(3).align_y(Alignment::Center);
            for rgb in &cell.markers {
                let color = p.identity_marker(Some(*rgb), selected, cell.tone == Tone::Muted && grid.date_jump.is_none());
                markers = markers.push(container(text("")).width(4).height(4).style(move |_| container::Style::default()
                    .background(color).border(Border { radius: 2.0.into(), ..Border::default() })));
            }
            let label = column![container(text(shorten(&cell.label, 8)).size(16).line_height(iced::Pixels(22.0)).color(color))
                    .height(22).align_y(iced::alignment::Vertical::Center),
                container(markers).height(6).align_y(iced::alignment::Vertical::Center)]
                .spacing(2).align_x(Alignment::Center);
            let content = container(label).width(Length::Fill).height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center);
            let cell_view: Element<'a, Message> = if let Some(result_id) = &cell.result_id {
                button(content).width(Length::Fill).height(u32::from(window_layout::GRID_CELL_HEIGHT)).padding(2)
                    .style(move |_, status| {
                        let mut style = p.result(selected, status);
                        if cell.highlighted { style.border.color = p.accent; style.border.width = 1.0; }
                        style
                    }).on_press_maybe((!state.busy).then(|| if grid.split_preview {
                        Message::GridSelect(state.generation(), result_id.clone())
                    } else { Message::PluginInvokeRow(state.generation(), result_id.clone()) })).into()
            } else { container(content).width(Length::Fill).height(u32::from(window_layout::GRID_CELL_HEIGHT)).into() };
            lane = lane.push(cell_view);
        }
        body = body.push(lane);
    }
    let context = state.notice.as_ref().map(|notice| notice.text()).or(summary.subtitle.as_deref()).unwrap_or("");
    let mut detail = row![text(shorten(context, 42)).size(12).color(p.muted).width(Length::Fill)].spacing(4).align_y(Alignment::Center);
    if grid.date_jump.is_none() && let Some(button) = control(GridControlKind::Reset, "") { detail = detail.push(button); }
    let body: Element<'a, Message> = if grid.split_preview {
        let preview_height = window_layout::grid_body_height(grid.cells.len() / usize::from(grid.columns), !grid.headings.is_empty()).max(280);
        let selected_cell = grid.cells.iter().find(|cell| cell.result_id.as_deref().is_some_and(|id| Some(id) == selected_id));
        let mut preview = Column::new().spacing(10).width(Length::Fill).height(Length::Fill);
        if let Some(item) = reply.items.get(state.selected) {
            preview = preview.push(text(shorten(&item.title, 36)).size(18).color(p.foreground));
            if let Some(data) = selected_cell.and_then(|cell| cell.preview.as_ref()) {
                if data.total == 0 {
                    preview = preview.push(container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()));
                    preview = preview.push(container(column![semantic_icon(Icon::Calendar, p.muted, 32),
                        text(shorten(&data.summary, 48)).size(15).color(p.foreground)]
                        .spacing(10).align_x(Alignment::Center))
                        .width(Length::Fill).height(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center));
                } else {
                    preview = preview.push(text(shorten(&data.summary, 48)).size(12).color(p.muted));
                    preview = preview.push(container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()));
                    let mut events = Column::new().spacing(10).width(Length::Fill);
                    for entry in &data.rows {
                        let color = p.identity_marker(Some(entry.marker_rgb), false, false);
                        let stripe = container(text("")).width(3).height(36).style(move |_| container::Style::default()
                            .background(color).border(Border { radius: 1.5.into(), ..Border::default() }));
                        let labels = column![text(shorten(&entry.subtitle, 48)).size(12).color(p.muted),
                            text(shorten(&entry.title, 64)).size(14).color(p.foreground)].spacing(2).width(Length::Fill);
                        events = events.push(row![stripe, labels].spacing(8).align_y(Alignment::Center));
                    }
                    if data.total as usize > data.rows.len() {
                        events = events.push(text(format!("+{} more", data.total as usize - data.rows.len())).size(12).color(p.muted));
                    }
                    // Only the event list scrolls. Keep the date, count and action
                    // visible even when long event names require extra space.
                    preview = preview.push(grid_preview_scroll(events));
                    if let Some(action) = item.actions.first() {
                        preview = preview.push(button(container(text(shorten(&action.label, 32)).size(13).color(p.foreground))
                            .width(Length::Fill).align_x(iced::alignment::Horizontal::Center))
                            .width(Length::Fill).padding(8).style(move |_, status| p.filter_control(status))
                            .on_press_maybe((!state.busy).then(|| Message::PluginInvokeRow(state.generation(), item.id.clone()))));
                    }
                }
            } else if let Some(recovery) = &grid.recovery {
                preview = preview.push(container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()));
                let mut recovery_content = column![semantic_icon(Icon::Info, p.accent_bright, 28),
                    text(recovery.title.as_str()).size(17).color(p.foreground),
                    text(recovery.message.as_str()).size(14).color(p.muted).width(Length::Fill)].spacing(10);
                if let Some(action) = recovery.result_id.as_ref().and_then(|id| reply.items.iter().find(|item| &item.id == id))
                    .and_then(|item| item.actions.first()) {
                    recovery_content = recovery_content.push(button(container(hint("a", &action.label, p)).width(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Center)).width(Length::Fill).padding(8)
                        .style(move |_, status| p.filter_control(status))
                        .on_press_maybe((!state.busy && !state.recovery_waiting()).then_some(Message::GridRecoveryInvoke(state.generation()))));
                }
                if state.recovery_waiting() {
                    recovery_content = recovery_content.push(text("Waiting for access…").size(12).color(p.muted));
                }
                recovery_content = recovery_content.push(button(container(hint("r", "Refresh", p)).width(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center)).width(Length::Fill).padding(8)
                    .style(move |_, status| p.filter_control(status))
                    .on_press_maybe((!state.busy).then_some(Message::GridRecoveryRefresh(state.generation()))));
                preview = preview.push(grid_preview_scroll(recovery_content));
            } else {
                preview = preview.push(text("Preview unavailable").size(14).color(p.muted));
            }
        }
        row![container(body).width(Length::FillPortion(3)),
            container(text("")).width(1).height(u32::from(preview_height)).style(move |_| p.divider()),
            container(preview).height(u32::from(preview_height)).width(Length::FillPortion(2))]
            .spacing(14).into()
    } else { body.into() };
    let primary = reply.items.get(state.selected).and_then(|item| item.actions.first()).map_or("Open", |action| action.label.as_str());
    let mut footer = row![text("»").size(18).color(p.accent_bright), hint("left+right+up+down", "Move", p)];
    if grid.date_jump.is_some() { footer = footer.push(button(hint("g", "Go to", p)).padding(2)
        .style(move |_, status| p.result(false, status)).on_press_maybe(jump.map(|_| Message::GridJumpOpen(state.generation())))); }
    let footer = footer.push(container(text("")).width(Length::Fill)).push(hint("enter", &shorten(primary, 14), p)).push(
        button(hint("esc", "Dismiss", p)).padding(2).style(move |_, status| p.result(false, status)).on_press(Message::Escape(id)))
        .spacing(6).align_y(Alignment::Center);
    let base = panel(column![header, body, detail, container(text("")).height(Length::Fill),
        container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p);
    let mut layers = iced::widget::stack([base]);
    if let (Some(current), Some(draft)) = (jump, state.grid_jump.as_deref()) {
        layers = layers.push(grid_jump_overlay(current, draft, state.generation(), p));
    }
    layers.into()
}

fn grid_preview_scroll<'a>(content: Column<'a, Message>) -> Element<'a, Message> {
    iced::widget::scrollable(content).id(Id::new(GRID_PREVIEW_SCROLL_ID)).width(Length::Fill).height(Length::Fill)
        .direction(iced::widget::scrollable::Direction::Vertical(
            iced::widget::scrollable::Scrollbar::default().width(6.0).scroller_width(4.0).margin(2.0).spacing(6.0)))
        .into()
}

fn grid_jump_overlay<'a>(current: oml_plugin_sdk::presentation::GridDateJump, draft: &'a str,
    generation: u64, p: Palette) -> Element<'a, Message> {
    use iced::widget::{mouse_area, opaque, stack};
    let year = crate::grid_jump::picker_year(draft, current);
    let destination = crate::grid_jump::parse(draft);
    let field = text_input("Year, month or date…", draft).id(Id::new(GRID_JUMP_ID))
        .size(16).padding([8, 10]).width(Length::Fill).style(move |_, status| p.input(status))
        .on_input(move |value| Message::GridJumpInput(generation, value));
    let heading = row![text("Go to date").size(18).color(p.foreground).width(Length::Fill),
        button(text("×").size(18).color(p.muted)).padding([2, 8]).style(move |_, status| p.result(false, status))
            .on_press(Message::GridJumpClose(generation))].align_y(Alignment::Center);
    let year_header = row![
        button(text("‹").size(18).color(p.foreground)).padding([3, 10]).style(move |_, status| p.filter_control(status))
            .on_press_maybe(year.filter(|year| *year > 1).map(|_| Message::GridJumpYear(generation, -1))),
        container(text(year.map_or_else(|| "Invalid year".into(), |y| format!("{y:04}"))).size(15).color(p.foreground))
            .width(Length::Fill).align_x(iced::alignment::Horizontal::Center),
        button(text("›").size(18).color(p.foreground)).padding([3, 10]).style(move |_, status| p.filter_control(status))
            .on_press_maybe(year.filter(|year| *year < 9999).map(|_| Message::GridJumpYear(generation, 1)))
    ].spacing(6).align_y(Alignment::Center);
    let mut months = Column::new().spacing(5).width(Length::Fill);
    for (week, names) in crate::grid_jump::MONTHS.chunks(3).enumerate() {
        let mut lane = iced::widget::Row::new().spacing(5).width(Length::Fill);
        for (index, name) in names.iter().enumerate() {
            let month = (week * 3 + index + 1) as u32;
            let selected = year == Some(current.year) && month == current.month;
            lane = lane.push(button(container(text(*name).size(14).color(if selected { p.accent_bright } else { p.foreground }))
                .width(Length::Fill).align_x(iced::alignment::Horizontal::Center))
                .width(Length::Fill).height(32).padding(5).style(move |_, status| p.result(selected, status))
                .on_press_maybe(year.map(|_| Message::GridJumpMonth(generation, month))));
        }
        months = months.push(lane);
    }
    let help = match &destination {
        Some(date) => format!("Go to {date}"),
        None if year.is_some() => "Choose a month or enter a full date".into(),
        None => "Enter a valid year, month or date".into(),
    };
    let submit = row![text(help).size(12).color(p.muted).width(Length::Fill),
        button(hint("enter", "Go", p)).padding(4).style(move |_, status| p.filter_control(status))
            .on_press_maybe(destination.map(|_| Message::GridJumpSubmit(generation)))].spacing(6).align_y(Alignment::Center);
    let popup = opaque(mouse_area(container(column![heading, field,
        text("Examples: aug 2028 · 2020-09 · 15 sep 2020").size(11).color(p.muted),
        year_header, months, submit].spacing(9)).width(350).padding(12).style(move |_| p.surface_panel()))
        .on_scroll(|_| Message::OverlayScrollCaptured));
    let scrim = opaque(mouse_area(container(text("")).width(Length::Fill).height(Length::Fill)
        .style(|_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.16))))
        .on_press(Message::GridJumpClose(generation)).on_scroll(|_| Message::OverlayScrollCaptured));
    let positioned = container(popup).width(Length::Fill).height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Left).align_y(iced::alignment::Vertical::Top)
        .padding(iced::Padding { top: 52.0, right: 16.0, bottom: 16.0, left: 16.0 });
    stack([scrim, positioned.into()]).width(Length::Fill).height(Length::Fill).into()
}

fn presented_search<'a>(query: &'a str, state: &'a crate::plugins::PluginSearch, p: Palette, id: iced::window::Id, menu_kind: Option<PaletteKind>) -> Element<'a, Message> {
    if !state.busy && let Some(reply) = &state.reply && let Some(list) = &reply.list && let Some(kind) = list.status {
        return presented_status(reply, list, kind, state.generation(), p, id, state.navigation.is_some());
    }
    let field = text_input(state.search_placeholder.as_deref().unwrap_or("Search extension…"), query)
        .id(Id::new(SEARCH_ID)).size(18).padding([8, 12])
        .width(Length::Fill).style(move |_, status| p.input(status));
    let field = if menu_kind.is_some() { field } else { field.on_input(Message::QueryChanged) };
    let mut search_header = iced::widget::Row::new().spacing(8).align_y(Alignment::Center);
    if state.navigation.is_some() {
        search_header = search_header.push(button(text("‹").size(22).color(p.foreground)).padding([6, 12])
            .style(move |_, status| p.filter_control(status)).on_press(Message::PluginBack(id)));
    }
    search_header = search_header.push(field);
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
            if let Some(subtitle) = &summary.subtitle { primary = primary.push(text(shorten(subtitle, 72)).size(12).color(p.muted)); }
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
        count = if reply.items.is_empty() { "0 results".into() } else { format!("Selected {} of {}", state.selected + 1, reply.items.len()) };
        let headers = window_layout::rich_group_headers(list).collect::<Vec<_>>();
        if reply.items.is_empty() { body = body.push(status("No matching results", "Try another query.", false, p)); }
        let mut rows = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
        for (index, item) in reply.items.iter().enumerate() {
            if let Some((_, group)) = headers.iter().find(|(start, _)| *start == index) {
                let mut heading = row![text(shorten(&group.title, 42)).size(13).line_height(iced::Pixels(16.0)).color(p.foreground)]
                    .height(u32::from(window_layout::RICH_GROUP_HEIGHT)).spacing(8).align_y(Alignment::Center);
                if let Some(subtitle) = &group.subtitle { heading = heading.push(text(shorten(subtitle, 36)).size(11).line_height(iced::Pixels(16.0)).color(p.muted)); }
                let n = group.result_ids.len();
                heading = heading.push(container(text(if n == 1 { "1 result".to_owned() } else { format!("{n} results") }).size(11).line_height(iced::Pixels(16.0)).color(p.muted)).width(Length::Fill).align_x(iced::alignment::Horizontal::Right));
                rows = rows.push(container(heading).width(Length::Fill).padding([0, 8]).height(u32::from(window_layout::RICH_GROUP_HEIGHT)).align_y(iced::alignment::Vertical::Center));
            }
            let selected = state.selected == index;
            let decoration = list.rows.iter().find(|row| row.result_id == item.id);
            let tone = decoration.map_or(Tone::Normal, |row| row.tone);
            let color = tone_color(tone, selected, p);
            // Button padding does not center shrink-height content within the
            // fixed row. Fill its padded interior so every lane shares the
            // selection background's vertical center, even on one-line rows.
            let mut content = iced::widget::Row::new().width(Length::Fill)
                .height(Length::Fill).spacing(8).align_y(Alignment::Center);
            if let Some(icon) = decoration.and_then(|row| row.leading_icon) {
                content = content.push(container(leading_marker(icon, decoration.and_then(|row| row.marker_rgb), tone, selected, p)).width(22).align_x(iced::alignment::Horizontal::Center));
            } else if list.rows.iter().any(|row| row.leading_icon.is_some()) {
                content = content.push(container(text("")).width(22));
            }
            if list.rows.iter().any(|row| row.leading_text.is_some()) {
                let leading = decoration.and_then(|row| row.leading_text.as_deref()).unwrap_or("");
                content = content.push(container(leading_label(leading, color, p.muted)).width(108));
            }
            let mut labels = column![text(shorten(&item.title, 64)).size(15).line_height(iced::Pixels(17.0)).color(color)].width(Length::Fill);
            if let Some(subtitle) = &item.subtitle { labels = labels.push(text(shorten(subtitle, 50)).size(11).line_height(iced::Pixels(12.0)).color(p.muted)); }
            content = content.push(labels);
            if let Some(decoration) = decoration && !decoration.accessories.is_empty() {
                let mut rail = iced::widget::Row::new().height(20).spacing(6).align_y(Alignment::Center);
                for accessory in &decoration.accessories {
                    let color = tone_color(accessory.tone, selected, p);
                    let mut entry = iced::widget::Row::new().height(20).spacing(3).align_y(Alignment::Center);
                    if let Some(icon) = accessory.icon {
                        entry = entry.push(container(semantic_icon(icon, color, 14))
                            .width(20).height(20)
                            .align_x(iced::alignment::Horizontal::Center)
                            .align_y(iced::alignment::Vertical::Center));
                    }
                    if let Some(value) = &accessory.text {
                        entry = entry.push(text(shorten(value, 8)).size(11).line_height(iced::Pixels(16.0)).color(color));
                    }
                    rail = rail.push(entry);
                }
                content = content.push(rail);
            }
            rows = rows.push(button(content).width(Length::Fill).height(u32::from(window_layout::RICH_ROW_HEIGHT)).padding([3, 8])
                .style(move |_, status| p.result(selected, status))
                .on_press_maybe((!state.busy).then(|| Message::PluginInvokeRow(state.generation(), item.id.clone()))));
        }
        if !reply.items.is_empty() {
            let generation = state.generation();
            // Reserve a gutter; the default floating rail obscures row accessories.
            body = body.push(iced::widget::scrollable(rows)
                .id(Id::new(RICH_SCROLL_ID))
                .direction(iced::widget::scrollable::Direction::Vertical(
                    iced::widget::scrollable::Scrollbar::default().width(6.0).scroller_width(4.0).margin(2.0).spacing(6.0)))
                .width(Length::Fill).height(Length::Fill)
                .on_scroll(move |viewport| Message::RichScrolled(id, generation, viewport.absolute_offset().y, viewport.bounds().height)));
        }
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
    let footer = if let Some(kind) = menu_kind {
        footer(p, &context, if kind == PaletteKind::Filter { "Select" } else { "Run" }, false, true, id, Message::Escape(id))
    } else {
        footer(p, &context, action.as_deref().unwrap_or("Action"), !state.busy && action.is_some(), state.reply.as_ref().is_some_and(|reply| reply.items.len() > 1), id, if state.navigation.is_some() { Message::PluginBack(id) } else { Message::Command(Command::Close) })
    };
    panel(column![search_header, body.height(Length::Fill), container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), footer], p)
}

/// Keyboard-controlled menu over a still-mounted rich result list. The scrim
/// blocks pointer and wheel events from reaching meeting rows; the reducer
/// also rejects underlying row invocations and query edits while a menu is open.
fn palette_overlay(state: &ActionPalette, p: Palette) -> Element<'_, Message> {
    use iced::widget::{mouse_area, opaque, stack};
    let filter = state.kind == PaletteKind::Filter;
    let mut header = column![text(if filter { format!("Choose {}", state.title.to_lowercase()) } else { "Actions".into() }).size(12).color(p.accent_bright)].spacing(4);
    if !filter {
        header = header.push(text(shorten(&state.title, 64)).size(16).color(p.foreground));
        let context = if !state.fields.is_empty() {
            state.fields.iter().take(2).map(|field| field.value.as_str()).collect::<Vec<_>>().join("  ·  ")
        } else {
            state.preview.as_deref().unwrap_or("").lines().take(2).collect::<Vec<_>>().join("  ·  ")
        };
        if !context.is_empty() { header = header.push(text(shorten(&context, 100)).size(11).color(p.muted)); }
    }
    let range = window_layout::action_range(state.choices.len(), state.selected);
    let mut rows = Column::new().spacing(f32::from(window_layout::ROW_GAP)).width(Length::Fill);
    for index in range.clone() {
        let selected = index == state.selected;
        let color = if selected { p.selection_text } else { p.foreground };
        let mut content = iced::widget::Row::new().spacing(8).align_y(Alignment::Center);
        if !filter {
            content = content.push(menu_icon(state.action_icon(index), p.muted, 18));
        }
        content = content.push(text(shorten(&state.choices[index].0, 64)).size(13).color(color).width(Length::Fill));
        if filter {
            content = content.push(text(if state.applied_filter == Some(index) { "✓" } else { "" }).size(14).color(p.accent_bright).width(16));
        }
        content = content.push(container(if selected { keycap::key("enter", true, p) } else { text("").into() }).width(25));
        rows = rows.push(button(content).width(Length::Fill).height(u32::from(window_layout::MENU_ROW_HEIGHT))
            .padding([3, 7]).style(move |_, status| p.result(selected, status)).on_press(Message::ChooseAction(state.token, index)));
    }
    let height = window_layout::menu_rows_height(range.len());
    let choices = container(result_viewport(rows, state.choices.len(), range, window_layout::MENU_ROW_HEIGHT, p)).height(u32::from(height));
    let popup = opaque(mouse_area(container(column![header, container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()), choices]
        .spacing(7)).width(if filter { 360 } else { 350 }).padding(10).style(move |_| p.surface_panel())).on_scroll(|_| Message::OverlayScrollCaptured));
    let positioned = container(popup).width(Length::Fill).height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(if filter { iced::alignment::Vertical::Top } else { iced::alignment::Vertical::Bottom })
        .padding(iced::Padding { top: 62.0, right: if filter { 56.0 } else { 16.0 }, bottom: 49.0, left: 16.0 });
    let scrim = opaque(mouse_area(container(text("")).width(Length::Fill).height(Length::Fill)
        .style(|_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.16))))
        .on_press(Message::ClosePalette(state.token)).on_scroll(|_| Message::OverlayScrollCaptured));
    stack([scrim, positioned.into()]).width(Length::Fill).height(Length::Fill).into()
}

pub fn actions<'a>(state: &'a crate::actions::Palette, theme: &'a LauncherTheme, id: iced::window::Id) -> Element<'a, Message> {
    let p = theme.palette;
    let heading = match state.kind { PaletteKind::Actions => "Actions", PaletteKind::Filter => "Choose filter", PaletteKind::Details => "Details" };
    let detail_mode = state.kind == PaletteKind::Details && !state.fields.is_empty();
    let mut header = column![text(heading).size(if detail_mode { 14 } else { 22 }).color(p.accent_bright), text(shorten(&state.title, 120)).size(if detail_mode { 23 } else { 16 }).color(p.foreground)].spacing(5);
    if state.kind == PaletteKind::Details && !state.fields.is_empty() {
        let mut fields = Column::new().spacing(5).width(Length::Fill);
        for field in &state.fields {
            fields = fields.push(row![menu_icon(field.icon, p.muted, 22),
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
            content = content.push(menu_icon(state.action_icon(index), if selected { p.selection_text } else { p.muted }, 22));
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
    footer.push(button(hint("esc", if is_palette || matches!(&dismiss, Message::PluginBack(_)) { "Back" } else { "Dismiss" }, p)).padding(2)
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
