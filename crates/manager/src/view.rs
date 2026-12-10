//! Manager layout. No colors are hardcoded here; all styles use the shared palette.
use crate::app::{App, Area, Connection, Message, Page};
use iced::widget::{Column, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, window};
use oml_design_system::{Palette, metrics as m};

pub fn manager(app: &App, _: window::Id) -> Element<'_, Message> {
    let p = app.theme.palette;
    let area = app.page.area();
    let mut tabs = row![].spacing(m::SMALL).align_y(Alignment::Center);
    for item in Area::ALL {
        tabs = tabs.push(nav(item.label(), area == item, Message::Navigate(item.pages()[0]), p));
    }
    let header = row![
        text("»").size(33).color(p.accent_bright),
        column![text("One More Launcher").size(17).color(p.foreground), text("Manager").size(m::CAPTION).color(p.muted)].width(Length::Fill),
        tabs,
    ].spacing(m::MEDIUM).align_y(Alignment::Center).padding([12, 20]);
    let mut sidebar = column![text(area.label()).size(m::CAPTION).color(p.muted)].spacing(m::SMALL);
    for &page in area.pages() {
        let selected = page == app.page;
        let content = row![text(page.icon()).size(17).width(23).color(if page == app.page { p.accent_bright } else { p.muted }), text(page.label()).size(m::BODY)].align_y(Alignment::Center).spacing(6);
        sidebar = sidebar.push(button(content).width(Length::Fill).padding([10, 9]).style(move |_, status| p.result(selected, status)).on_press(Message::Navigate(page)));
    }
    let sidebar = container(sidebar.padding(16).height(Length::Fill)).width(190).height(Length::Fill).style(move |_| p.plain_surface());
    let mut content = column![
        text(format!("{} / {}", area.label(), app.page.label())).size(m::CAPTION).color(p.muted),
        text(app.page.heading()).size(m::HEADING).color(p.foreground),
    ].spacing(m::MEDIUM).width(Length::Fill);
    if let Some(error) = &app.snapshot.config_error {
        content = content.push(text(format!("Configuration could not be fully loaded: {error}")).size(m::BODY).color(p.danger));
    }
    if let Some(error) = &app.ipc_error {
        content = content.push(text(format!("Manager activation unavailable: {error}")).size(m::BODY).color(p.danger));
    }
    content = content.push(page_content(app, p));
    let content = scrollable(content.padding(m::LARGE)).height(Length::Fill).width(Length::Fill);
    let status_color = match &app.snapshot.connection {
        Connection::Connected => p.success,
        Connection::Unavailable(_) => p.warning,
        _ => p.muted,
    };
    let footer = row![
        text("●").size(10).color(status_color),
        text(app.snapshot.connection.label()).size(m::CAPTION).color(p.muted),
        text("").width(Length::Fill),
        button(text(if app.refreshing { "Refreshing…" } else { "Refresh" }).size(m::CAPTION))
            .padding([5, 9]).style(move |_, status| p.result(false, status))
            .on_press_maybe((!app.refreshing).then_some(Message::Refresh)),
        text(format!("v{}", env!("CARGO_PKG_VERSION"))).size(m::CAPTION).color(p.muted),
    ].spacing(m::SMALL).align_y(Alignment::Center).padding([6, 20]);
    let layout = column![header, divider(p), row![sidebar, content].height(Length::Fill), divider(p), footer].height(Length::Fill).width(Length::Fill);
    container(layout).height(Length::Fill).width(Length::Fill).style(move |_| p.panel()).into()
}

fn page_content(app: &App, p: Palette) -> Element<'_, Message> {
    let prefs = app.snapshot.preferences.as_ref();
    let shortcut = prefs.map_or("Unavailable", |prefs| prefs.shortcuts.toggle_launcher.as_str());
    let flag = |value: Option<bool>| match value { Some(true) => "Enabled", Some(false) => "Disabled", None => "Unavailable" };
    let layout = match app.page {
        Page::General => column![
            description("A small utility that fits naturally into your workflow.", p),
            shortcut_panel(shortcut, p, true),
            section("Desktop integration", p),
            preference("Launch at login", "Start automatically when you sign in.", flag(prefs.map(|v| v.general.launch_at_login)), p),
            divider(p),
            preference("Menu bar / tray icon", "Quick access to the launcher and Manager.", flag(prefs.map(|v| v.general.show_tray_icon)), p),
            section("Behaviour", p),
            preference("Dismiss on focus loss", "Close search when switching applications.", flag(prefs.map(|v| v.general.dismiss_on_focus_loss)), p),
            description("These are saved preferences. Editing arrives in the next batch; automatic startup follows in onboarding.", p),
        ],
        Page::Appearance => {
            let selected = prefs.map_or("Unavailable", |v| v.appearance.theme.as_str());
            column![description("Choose how the launcher and Manager look. Try a temporary preview below.", p),
                preference("Saved theme", "Read from config.ron", selected, p),
                row![theme_card(false, app.dark.palette, p), theme_card(true, app.light.palette, p)].spacing(m::MEDIUM),
                if app.preview { nav("Restore saved theme", false, Message::RestoreTheme, p) } else { text("Previews are local to Manager and never modify your settings.").size(m::CAPTION).color(p.muted).into() },
                section("Custom themes", p), description("Custom RON theme paths already work through configuration. Editing and selection will arrive with functional preferences.", p),
            ]
        }
        Page::Shortcuts => column![description("Configure the way you activate your launcher.", p), shortcut_panel(shortcut, p, false),
            description(if cfg!(target_os = "macos") { "This is the saved macOS shortcut. Active registration can differ if a CLI override is in use." } else { "Linux activation uses the shortcut configured in your desktop environment." }, p),
            description("Shortcut editing and conflict validation are planned for functional preferences.", p)],
        Page::Search => column![description("Personalize the ordering of installed applications.", p),
            preference("Personalized ranking", "Use locally stored recent and frequent application launches.", flag(prefs.map(|v| v.search.personalized_ranking)), p), divider(p),
            description("Search queries are not included in the application usage history. Editing and reset controls arrive in the next batch.", p)],
        Page::Discover => empty_state("◇", "A smaller launcher. More possibilities.", "The official plugin catalogue is not connected yet. Optional Rust plugins will be available when the plugin SDK and distribution system are ready.", p),
        Page::Installed => empty_state("▤", "A clean slate.", "Plugin installation and management are not available in this foundation build.", p),
        Page::Installation => column![description("The future installer will support both verified binary packages and local source builds.", p),
            preference("Precompiled package", "Install without a compiler or external language runtime.", "Planned", p), divider(p),
            preference("Build from source", "Inspect a pinned Rust source revision, then compile locally.", "Planned", p), divider(p),
            description("No repository downloads or builds are performed by this version.", p)],
        Page::Diagnostics => {
            let mut rows = column![description("Inspect the local connection and saved configuration.", p),
                preference("Launcher IPC", "Snapshot from the most recent refresh.", app.snapshot.connection.label(), p), divider(p),
                preference("Renderer", "Shared software-rendered interface", "tiny-skia", p), divider(p),
                preference("Manager PID", "Separate on-demand process", std::process::id().to_string(), p), divider(p),
                section("Configuration", p), text(app.snapshot.config_path.as_deref().unwrap_or("Unavailable")).size(m::BODY).color(p.muted),
            ];
            if let Connection::Unavailable(error) = &app.snapshot.connection { rows = rows.push(description(error, p)); }
            rows.push(description("Live memory and search metrics are not collected in this build. Refresh is manual; no background polling is used.", p))
        }
        Page::Updates => empty_state("↻", "Updates, on your terms.", "Update checking and installation are not available yet. Manager makes no marketplace or update network requests.", p),
        Page::About => column![text("»").size(64).color(p.accent_bright), description("Local-first. Lightweight. Extensible.", p),
            preference("Version", "Manager and launcher workspace version", env!("CARGO_PKG_VERSION"), p), divider(p),
            preference("Interface", "Rust native desktop application", "Iced / tiny-skia", p), divider(p), description("The Manager is a separate executable and terminates when its window is closed.", p)],
    };
    layout.spacing(16).width(Length::Fill).into()
}

fn nav(label: &'static str, selected: bool, action: Message, p: Palette) -> Element<'static, Message> {
    button(text(label).size(m::BODY).color(if selected { p.accent_bright } else { p.foreground }))
        .padding([9, 12]).style(move |_, status| p.result(selected, status)).on_press(action).into()
}

fn divider(p: Palette) -> Element<'static, Message> {
    container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()).into()
}

fn description<'a>(value: &'a str, p: Palette) -> Element<'a, Message> {
    text(value).size(m::BODY).color(p.muted).into()
}

fn section(value: &'static str, p: Palette) -> Element<'static, Message> {
    text(value).size(15).color(p.accent_bright).into()
}

fn preference<'a>(title: &'static str, detail: &'static str, value: impl Into<String>, p: Palette) -> Element<'a, Message> {
    row![column![text(title).size(15).color(p.foreground), text(detail).size(m::CAPTION).color(p.muted)].spacing(4).width(Length::Fill),
        text(value.into()).size(m::BODY).color(p.secondary)].spacing(12).align_y(Alignment::Center).into()
}

fn shortcut_panel<'a>(shortcut: &str, p: Palette, link: bool) -> Element<'a, Message> {
    let mut keys = row![].spacing(m::SMALL).align_y(Alignment::Center);
    for key in shortcut.split('+').take(6) {
        keys = keys.push(container(text(key.trim().to_uppercase()).size(18).color(p.foreground)).padding([10, 14]).style(move |_| p.surface_panel()));
    }
    let mut content = column![text("Your shortcut").size(17).color(p.accent_bright), description("Always within reach.", p), keys].spacing(m::MEDIUM);
    if link { content = content.push(nav("View shortcuts", false, Message::Navigate(Page::Shortcuts), p)); }
    container(content).width(Length::Fill).padding(18).style(move |_| p.surface_panel()).into()
}

fn theme_card(light: bool, sample: Palette, p: Palette) -> Element<'static, Message> {
    let preview = container(column![
        container(text("Search applications…").size(m::CAPTION).color(sample.muted)).padding(8).width(Length::Fill).style(move |_| sample.surface_panel()),
        container(text("»  Ghostty").size(m::BODY).color(sample.selection_text)).padding(8).width(Length::Fill).style(move |_| iced::widget::container::Style::default().background(sample.selection)),
        text("    Firefox").size(m::BODY).color(sample.foreground),
    ].spacing(6)).padding(10).width(Length::Fill).style(move |_| sample.panel());
    button(column![preview, text(if light { "Preview Forgejo Light" } else { "Preview Forgejo Dark" }).size(m::CAPTION).color(p.foreground)].spacing(10))
        .padding(10).width(Length::Fill).style(move |_, status| p.result(false, status)).on_press(Message::PreviewTheme(light)).into()
}

fn empty_state(icon: &'static str, title: &'static str, detail: &'static str, p: Palette) -> Column<'static, Message> {
    column![container(column![text(icon).size(48).color(p.accent_bright), text(title).size(22).color(p.foreground), description(detail, p)].spacing(m::MEDIUM)).width(Length::Fill).padding(m::LARGE).style(move |_| p.surface_panel())]
}
