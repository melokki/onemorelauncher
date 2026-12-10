//! Manager layout. No colors are hardcoded here; all styles use the shared palette.
use crate::app::{App, Area, Connection, Message, Page};
use crate::preferences::Edit;
use iced::widget::{Column, button, column, container, row, scrollable, text, text_input, toggler};
use iced::{Alignment, Element, Length, window};
use oml_design_system::{Palette, metrics as m};

pub fn manager(app: &App, _: window::Id) -> Element<'_, Message> {
    let p = app.theme.palette;
    if let Some(step) = app.onboarding { return onboarding(app, step, p); }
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
    if let Some(result) = &app.notice {
        let (message, color) = match result {
            Ok(message) => (message, p.success),
            Err(message) => (message, p.danger),
        };
        content = content.push(text(message.as_str()).size(m::BODY).color(color));
    }
    if app.page != Page::Discover && app.marketplace_cancel.is_some() {
        content = content.push(description("Marketplace operation running.", p))
            .push(action("View progress", Message::Navigate(Page::Discover), true, p))
            .push(action("Cancel marketplace operation", Message::MarketplaceCancel, true, p));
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
        button(text(if app.marketplace_cancel.is_some() { "Marketplace busy…" } else if app.saving { "Saving…" } else if app.refreshing { "Refreshing…" } else { "Refresh" }).size(m::CAPTION))
            .padding([5, 9]).style(move |_, status| p.result(false, status))
            .on_press_maybe((!app.refreshing && !app.saving).then_some(Message::Refresh)),
        text(format!("v{}", env!("CARGO_PKG_VERSION"))).size(m::CAPTION).color(p.muted),
    ].spacing(m::SMALL).align_y(Alignment::Center).padding([6, 20]);
    let layout = column![header, divider(p), row![sidebar, content].height(Length::Fill), divider(p), footer].height(Length::Fill).width(Length::Fill);
    container(layout).height(Length::Fill).width(Length::Fill).style(move |_| p.panel()).into()
}

fn page_content(app: &App, p: Palette) -> Element<'_, Message> {
    let prefs = app.snapshot.preferences.as_ref();
    let shortcut = prefs.map_or("Unavailable", |prefs| prefs.shortcuts.toggle_launcher.as_str());
    let editable = app.editable();
    let connected = matches!(&app.snapshot.connection, Connection::Connected);
    let layout = match app.page {
        Page::General => column![
            description("A small utility that fits naturally into your workflow.", p),
            shortcut_panel(shortcut, p, true),
            section("Desktop integration", p),
            login_controls(app, p),
            if matches!(&app.snapshot.connection, Connection::Offline) { action("Start launcher", Message::StartLauncher, editable, p) } else { description(app.snapshot.connection.label(), p) },
            divider(p),
            switch("Menu bar / tray icon", "Quick access to the launcher and Manager. You can reopen Manager from the CLI when hidden.", prefs.is_some_and(|v| v.general.show_tray_icon), editable, Edit::Tray, p),
            section("Behaviour", p),
            switch("Dismiss on focus loss", "Close search when switching applications.", prefs.is_some_and(|v| v.general.dismiss_on_focus_loss), editable, Edit::Dismiss, p),
            description("Changes are saved automatically and applied to the running launcher.", p),
            divider(p),
            action("Replay setup", Message::StartOnboarding, editable, p),
        ],
        Page::Appearance => {
            let selected = prefs.map_or("Unavailable", |v| v.appearance.theme.as_str());
            let mut input = text_input("Absolute path to a theme file", &app.theme_input).padding(10).style(move |_, status| p.input(status));
            if editable { input = input.on_input(Message::ThemeInput); }
            column![description("Choose how the launcher and Manager look. Selecting a theme saves it immediately.", p),
                preference("Saved theme", "Read from config.ron", selected, p),
                row![theme_card(false, app.dark.palette, p, selected == "forgejo-dark", editable), theme_card(true, app.light.palette, p, selected == "forgejo-light", editable)].spacing(m::MEDIUM),
                section("Custom themes", p),
                description("Enter an absolute path to a RON theme (legacy TOML themes also work).", p),
                row![input, action("Apply theme", Message::SaveTheme, editable && app.theme_input.as_str() != selected, p)].spacing(8).align_y(Alignment::Center),
            ]
        }
        Page::Shortcuts => {
            let mut content = column![description("Configure the way you activate your launcher.", p), shortcut_panel(shortcut, p, false)];
            if cfg!(target_os = "macos") {
                let enabled = editable && connected;
                let mut input = text_input("ctrl+shift+space", &app.shortcut_input).padding(10).style(move |_, status| p.input(status));
                if enabled { input = input.on_input(Message::ShortcutInput); }
                content = content.push(row![input, action("Apply shortcut", Message::SaveShortcut, enabled && app.shortcut_input.as_str() != shortcut, p)].spacing(8).align_y(Alignment::Center))
                    .push(description("Use a combination such as ctrl+shift+space or alt+shift+k. The launcher registers the replacement before releasing the previous shortcut. A CLI override must be removed before editing.", p));
                if !connected { content = content.push(description("Start the launcher to validate and apply a shortcut.", p)); }
            } else {
                content = content.push(description("Linux shortcuts are managed by your desktop environment. Bind your preferred shortcut to:", p))
                    .push(text("one-more-launcher toggle").color(p.accent_bright));
            }
            content
        }
        Page::Search => {
            let mut content = column![description("Personalize the ordering of installed applications.", p),
                switch("Personalized ranking", "Use locally stored recent and frequent application launches.", prefs.is_some_and(|v| v.search.personalized_ranking), editable, Edit::Ranking, p), divider(p),
                description("Disabling ranking stops new usage recording without deleting existing history. Search queries are not stored in usage history.", p),
                section("Application usage history", p)];
            if app.confirm_reset {
                content = content.push(description("Permanently clear usage history, including the legacy migration backup?", p))
                    .push(row![action("Cancel", Message::CancelReset, !app.saving, p), action("Clear history", Message::ResetHistory, editable && connected, p)].spacing(8));
            } else {
                content = content.push(action("Clear usage history…", Message::ConfirmReset, editable && connected, p));
            }
            if !connected { content = content.push(description("Start the launcher to clear history safely.", p)); }
            content
        }
        Page::Discover => marketplace(app, p),
        Page::Installed => plugin_settings(app, p),
        Page::Installation => local_installation(app, p),
        Page::Diagnostics => {
            let mut rows = column![description("Inspect the local connection and saved configuration.", p),
                preference("Launcher IPC", "Snapshot from the most recent refresh.", app.snapshot.connection.label(), p), divider(p),
                preference("Renderer", "Shared software-rendered interface", "tiny-skia", p), divider(p),
                preference("Manager PID", "Separate on-demand process", std::process::id().to_string(), p), divider(p),
                section("Configuration", p), text(app.snapshot.config_path.as_deref().unwrap_or("Unavailable")).size(m::BODY).color(p.muted),
            ];
            if let Connection::Unavailable(error) = &app.snapshot.connection { rows = rows.push(description(error, p)); }
            #[cfg(feature = "dev-tools")]
            { rows = rows.push(action("Open performance lab", Message::Navigate(Page::Developer), true, p)); }
            rows.push(description("Refresh is manual; no background polling is used.", p))
        }
        #[cfg(feature = "dev-tools")]
        Page::Developer => {
            let state = &app.developer;
            column![description("Developer builds only. On-demand measurements; no polling or telemetry.", p),
                section("Process resources", p),
                row![action("Sample resources", Message::SampleResources, !state.busy, p), action("Copy sample", Message::DeveloperCopy(false), !state.resources.is_empty(), p)].spacing(8),
                text(state.resources.as_str()).size(m::BODY).color(p.foreground), divider(p),
                section("Synthetic search benchmark", p),
                description("256 applications, 128 usage entries, 900 samples. Measures filtering, not first paint.", p),
                row![action("Run benchmark", Message::RunBenchmark, !state.busy, p), action("Copy benchmark", Message::DeveloperCopy(true), !state.benchmark.is_empty(), p)].spacing(8),
                text(state.benchmark.as_str()).size(m::BODY).color(p.foreground),
                description(if state.busy { "Measurement in progress…" } else { "Sample with the launcher hidden, then after opening and closing it. The Manager itself is included separately." }, p)]
        }
        Page::Updates => empty_state("↻", "Updates, on your terms.", "Update checking and installation are not available yet. Marketplace refresh is explicit; automatic update checking is not implemented.", p),
        Page::About => column![text("»").size(64).color(p.accent_bright), description("Local-first. Lightweight. Extensible.", p),
            preference("Version", "Manager and launcher workspace version", env!("CARGO_PKG_VERSION"), p), divider(p),
            preference("Interface", "Rust native desktop application", "Iced / tiny-skia", p), divider(p), description("The Manager is a separate executable and terminates when its window is closed.", p)],
    };
    layout.spacing(16).width(Length::Fill).into()
}

fn marketplace(app: &App, p: Palette) -> Column<'_, Message> {
    let idle = !app.saving && !app.refreshing;
    let mut content = column![description("Official Rust plugins · compiled locally from the public source repository.", p),
        row![action("Refresh official catalogue", Message::MarketplaceRefresh, idle, p),
            action("Clear build cache…", Message::MarketplaceClearCache, idle, p)].spacing(m::SMALL),
        description("Git and Cargo are required only to install from source. Nothing is downloaded or compiled automatically.", p)];
    if let Some(cancel) = &app.marketplace_cancel {
        content = content.push(section("Marketplace operation", p))
            .push(action("Cancel", Message::MarketplaceCancel, !cancel.load(std::sync::atomic::Ordering::Acquire), p))
            .push(text(app.marketplace_progress.as_str()).size(m::CAPTION).color(p.muted));
    }
    if app.marketplace_clear_confirm {
        content = content.push(description("Remove Manager's shared compilation cache? Installed plugins, settings and Cargo's global cache are retained.", p))
            .push(row![action("Cancel", Message::MarketplaceCancelClearCache, idle, p), action("Clear cache", Message::MarketplaceConfirmClearCache, idle, p)].spacing(m::SMALL));
    }
    let Some(catalogue) = &app.marketplace else {
        return content.push(divider(p)).push(description("Refresh the official catalogue to discover extensions.", p));
    };
    content = content.push(divider(p)).push(text(format!("Source commit: {}", catalogue.revision)).size(m::CAPTION).color(p.muted))
        .push(text(format!("Pinned SDK commit: {}", catalogue.core_revision)).size(m::CAPTION).color(p.muted));
    if catalogue.offers.is_empty() { return content.push(description("No plugins in this catalogue.", p)); }
    for offer in &catalogue.offers {
        let manifest = &offer.manifest;
        let installed = app.snapshot.plugins.as_ref().ok().is_some_and(|entries| entries.iter().any(|entry| entry.id == manifest.id));
        content = content.push(divider(p)).push(text(manifest.name.as_str()).size(m::BODY).color(p.foreground))
            .push(text(format!("{} · v{} · {:?}", manifest.publisher, manifest.version, manifest.lifecycle)).size(m::CAPTION).color(p.muted))
            .push(description(manifest.description.as_str(), p));
        if installed {
            content = content.push(description("Installed. Manage it under Installed.", p));
        } else if app.marketplace_review.as_ref() == Some(&manifest.id) {
            content = content.push(text(format!("Requested capabilities: {:?}", manifest.capabilities)).size(m::CAPTION).color(p.muted))
                .push(text(format!("cargo build --release --locked -p {} --bin {}", offer.package, manifest.executable)).size(m::CAPTION).color(p.muted))
                .push(description("Building source can execute build scripts and procedural macros with your user permissions. Proceed only if you trust the official repository and its dependencies. The installed plugin remains disabled until you approve it.", p))
                .push(row![action("Cancel", Message::MarketplaceCancelReview, idle, p), action("Build & install disabled", Message::MarketplaceInstall(manifest.id.clone()), idle, p)].spacing(m::SMALL));
        } else {
            content = content.push(action("Review & install…", Message::MarketplaceSelect(manifest.id.clone()), idle && app.snapshot.plugins.is_ok(), p));
        }
    }
    content
}

fn local_installation(app: &App, p: Palette) -> Column<'_, Message> {
    let editable = !app.saving && !app.refreshing;
    let mut input = text_input("Absolute path to the staged package folder", &app.package_path).padding(10).style(move |_, status| p.input(status));
    if editable { input = input.on_input(Message::PackagePath); }
    let mut content = column![description("Install a local package containing plugin.ron and its executable. Installation never executes the plugin.", p),
        section("Local package", p), input,
        action("Inspect package", Message::InspectPackage, editable && !app.package_path.trim().is_empty(), p)];
    if let Some(preview) = &app.package_preview {
        let manifest = &preview.manifest;
        content = content.push(divider(p)).push(text(manifest.name.as_str()).size(20).color(p.foreground))
            .push(description(manifest.description.as_str(), p))
            .push(text(format!("{} · {} · {} bytes", manifest.id, manifest.version, preview.bytes)).size(m::BODY))
            .push(text(format!("Publisher (self-declared): {}", manifest.publisher)).size(m::BODY))
            .push(text(format!("Requested capabilities: {:?}", manifest.capabilities)).size(m::BODY))
            .push(description("Local, unverified package. Native plugins run with your account permissions. Install disabled, then explicitly enable only code you trust.", p))
            .push(action("Install disabled", Message::InstallPackage, editable, p));
    }
    content.push(divider(p)).push(description("Remote downloads, signed packages and source compilation are not available yet.", p))
}

fn plugin_settings(app: &App, p: Palette) -> Column<'_, Message> {
    use oml_plugin_sdk::settings::Kind;
    use crate::local_plugins::Change;
    let mut content = column![description("Manage local plugins without starting them. Installation and enablement are separate.", p)];
    let entries = match &app.snapshot.plugins {
        Ok(entries) => entries,
        Err(error) => return content.push(text(error.as_str()).color(p.danger)),
    };
    if entries.is_empty() {
        return empty_state("▤", "A clean slate.", "No local plugin packages found. Open Installation to add one.", p).push(action("Install local package", Message::Navigate(Page::Installation), !app.saving && !app.refreshing, p));
    }
    let editable = !app.saving && !app.refreshing;
    for entry in entries {
        let label = match &entry.manifest {
            Ok(manifest) => format!("{} · {} · {}", manifest.name, manifest.version, match &entry.enabled { Ok(true) => "Enabled", Ok(false) => "Disabled", Err(_) => "Approval unavailable" }),
            Err(_) => format!("{} · Invalid package", entry.id),
        };
        let selected = app.selected_plugin.as_ref() == Some(&entry.id);
        content = content.push(button(text(label).size(m::BODY)).width(Length::Fill).padding(10)
            .style(move |_, status| p.result(selected, status))
            .on_press_maybe(editable.then(|| Message::SelectPlugin(entry.id.clone()))));
    }
    let Some(entry) = app.plugin_entry() else { return content.push(description("Select a plugin to view its settings.", p)); };
    let manifest = match &entry.manifest {
        Ok(manifest) => manifest,
        Err(error) => return content.push(text(error.as_str()).color(p.danger)),
    };
    content = content.push(divider(p)).push(text(manifest.name.as_str()).size(20).color(p.foreground))
        .push(description(manifest.description.as_str(), p))
        .push(text(format!("Publisher (self-declared): {} · {:?}", manifest.publisher, manifest.lifecycle)).size(m::BODY))
        .push(text(format!("Requested capabilities: {:?}", manifest.capabilities)).size(m::BODY));
    if let Err(error) = &entry.enabled { content = content.push(text(error.as_str()).color(p.danger)); }
    if let Some((id, change)) = app.pending_plugin_change.as_ref().filter(|(id, _)| id == &entry.id) {
            let warning = match change {
                Change::Enable => "Allow this native executable to run with your user permissions and grant all listed host capabilities? This is not a sandbox.",
                Change::Disable => "Revoke approval for new queries and host actions? Dismiss an existing plugin view to cancel its work.",
                Change::Uninstall => "Remove this local executable and manifest? Settings are retained.",
            };
            content = content.push(description(warning, p)).push(row![action("Cancel", Message::CancelPluginChange, editable, p), action("Confirm", Message::ConfirmPluginChange(id.clone(), *change), editable, p)].spacing(8));
    } else {
        let enabled = matches!(&entry.enabled, Ok(true));
        let (label, change) = if enabled { ("Disable", Change::Disable) } else { ("Enable…", Change::Enable) };
        content = content.push(row![action(label, Message::RequestPluginChange(entry.id.clone(), change), editable && entry.enabled.is_ok(), p),
            action("Uninstall…", Message::RequestPluginChange(entry.id.clone(), Change::Uninstall), editable && entry.enabled.is_ok(), p)].spacing(8));
    }
    let values = match &entry.values {
        Ok(values) => values,
        Err(error) => return content.push(text(error.as_str()).color(p.danger)).push(description("Existing settings were not overwritten. Review the file and manifest before retrying.", p)),
    };
    if manifest.settings.is_empty() { return content.push(description("This plugin declares no settings.", p)); }
    for field in &manifest.settings {
        let raw = app.plugin_draft.get(&field.id).map(String::as_str).unwrap_or_default();
        let mut block = column![text(field.label.as_str()).size(15).color(p.foreground)];
        if !field.description.is_empty() { block = block.push(description(field.description.as_str(), p)); }
        match &field.kind {
            Kind::Boolean => {
                let mut control = toggler(raw == "true");
                if editable {
                    let id = field.id.clone();
                    let plugin = entry.id.clone();
                    control = control.on_toggle(move |value| Message::PluginSetting(plugin.clone(), id.clone(), value.to_string()));
                }
                block = block.push(control);
            }
            Kind::Select { options } => {
                for option in options {
                    let selected = option == raw;
                    block = block.push(button(text(option.as_str()).size(m::BODY)).padding(8)
                        .style(move |_, status| p.result(selected, status))
                        .on_press_maybe((editable && !selected).then(|| Message::PluginSetting(entry.id.clone(), field.id.clone(), option.clone()))));
                }
            }
            Kind::Integer { .. } | Kind::Text { .. } => {
                let mut input = text_input("Value", raw).padding(8).style(move |_, status| p.input(status));
                if editable {
                    let id = field.id.clone();
                    let plugin = entry.id.clone();
                    input = input.on_input(move |value| Message::PluginSetting(plugin.clone(), id.clone(), value));
                }
                block = block.push(input);
                let bounds = match &field.kind {
                    Kind::Integer { min, max } => format!("Allowed: {min} to {max}"),
                    Kind::Text { max_bytes } => format!("Maximum {max_bytes} UTF-8 bytes. Do not enter secrets."),
                    _ => unreachable!(),
                };
                block = block.push(text(bounds).size(m::CAPTION).color(p.muted));
            }
        }
        content = content.push(block.spacing(5)).push(divider(p));
    }
    let dirty = crate::plugin_settings::draft(values) != app.plugin_draft;
    content.push(row![action("Restore defaults", Message::PluginDefaults, editable, p),
        action("Save plugin settings", Message::SavePluginSettings, editable && dirty, p)].spacing(8))
        .push(description("Changes apply to the next query. Selecting another plugin or refreshing discards unsaved edits.", p))
}

fn login_controls(app: &App, p: Palette) -> Element<'_, Message> {
    let saved = app.snapshot.preferences.as_ref().is_some_and(|v| v.general.launch_at_login);
    let mut content = column![switch("Launch at login", "Start only the launcher, hidden, at your next desktop sign-in.", saved,
        app.editable() && app.snapshot.login_entry.is_ok() && (saved || app.snapshot.installed), Edit::Login, p)];
    if !app.snapshot.installed { content = content.push(description("For login startup, install both binaries with just install-local first.", p)); }
    match &app.snapshot.login_entry {
        Ok(actual) if *actual != saved => {
            content = content.push(description("Saved preference and login entry differ. Review or repair the entry.", p))
                .push(action("Repair login entry", Message::Edit(Edit::Login(saved)), app.editable() && (!saved || app.snapshot.installed), p));
        }
        Ok(true) => { content = content.push(description("Login entry present. OS permission and next-login execution are not verified.", p)); }
        Ok(false) => {}
        Err(error) => { content = content.push(text(error.as_str()).size(m::CAPTION).color(p.warning)); }
    }
    content.spacing(8).into()
}

fn onboarding(app: &App, step: usize, p: Palette) -> Element<'_, Message> {
    let ready = app.editable();
    let connected = matches!(&app.snapshot.connection, Connection::Connected);
    let shortcut = app.snapshot.preferences.as_ref().map_or("Unavailable", |v| v.shortcuts.toggle_launcher.as_str());
    let header = row![text("»").size(30).color(p.accent_bright), text("One More Launcher").size(17), text("").width(Length::Fill),
        action("Refresh", Message::Refresh, !app.saving && !app.refreshing, p),
        action("Skip setup", Message::FinishOnboarding, ready, p)].spacing(12).align_y(Alignment::Center).padding([12, 24]);
    let body = match step {
        0 => column![text("Everything starts here.").size(32).color(p.foreground),
            description("A fast, quiet launcher for the things you do every day.", p),
            container(column![text("»").size(64).color(p.accent_bright), text("Lightweight · Local-first · Extensible").size(18),
                description("No account. No mandatory plugins. Your preferences stay on your computer.", p)].spacing(12)).padding(24).width(Length::Fill).style(move |_| p.surface_panel()),
            description("Choose a shortcut, a theme and whether to start at login. You can skip or replay setup at any time. Changes are saved as you make them.", p)],
        1 => {
            let mut body = column![text("One shortcut away.").size(32), description("Choose how to summon your launcher.", p), shortcut_panel(shortcut, p, false)];
            if cfg!(target_os = "macos") {
                let mut input = text_input("ctrl+shift+space", &app.shortcut_input).padding(10).style(move |_, status| p.input(status));
                if ready && connected { input = input.on_input(Message::ShortcutInput); }
                body = body.push(row![input, action("Apply shortcut", Message::SaveShortcut, ready && connected && app.shortcut_input.as_str() != shortcut, p)].spacing(8));
            } else {
                body = body.push(description("On Linux, set your global shortcut in desktop settings to ~/.local/bin/one-more-launcher toggle (use the absolute path).", p));
            }
            if matches!(&app.snapshot.connection, Connection::Offline) {
                body = body.push(action("Start launcher", Message::StartLauncher, ready, p));
            }
            body.push(description(app.snapshot.connection.label(), p))
        }
        2 => {
            let selected = app.snapshot.preferences.as_ref().map_or("", |v| v.appearance.theme.as_str());
            column![text("Make yourself at home.").size(32), description("Choose a look that fits your desktop.", p),
                row![theme_card(false, app.dark.palette, p, selected == "forgejo-dark", ready), theme_card(true, app.light.palette, p, selected == "forgejo-light", ready)].spacing(12),
                description("You can add custom themes in Appearance settings later.", p)]
        }
        _ => column![text("Ready when you are.").size(32), description("Keep the launcher ready, without keeping Manager open.", p), login_controls(app, p), divider(p),
            description("Extensions are optional. The marketplace will be available in a later release.", p),
            if matches!(&app.snapshot.connection, Connection::Offline) { action("Start launcher", Message::StartLauncher, ready, p) } else { description(app.snapshot.connection.label(), p) }],
    };
    let mut body = body.spacing(20).padding(28).width(Length::Fill);
    if let Some(result) = &app.notice {
        let (message, color) = match result { Ok(message) => (message, p.success), Err(message) => (message, p.danger) };
        body = body.push(text(message.as_str()).size(m::BODY).color(color));
    }
    if let Some(error) = &app.snapshot.config_error { body = body.push(text(error.as_str()).color(p.danger)); }
    let footer = row![action("Back", Message::OnboardingBack, ready && step > 0, p), text("").width(Length::Fill),
        text(format!("{} / 4", step + 1)).color(p.muted), text("").width(Length::Fill),
        if step == 3 { action("Finish setup", Message::FinishOnboarding, ready, p) } else { action("Continue", Message::OnboardingNext, ready, p) }].spacing(12).align_y(Alignment::Center).padding([12, 24]);
    container(column![header, divider(p), scrollable(body).height(Length::Fill), divider(p), footer].height(Length::Fill))
        .height(Length::Fill).width(Length::Fill).style(move |_| p.panel()).into()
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

fn action(label: &'static str, message: Message, enabled: bool, p: Palette) -> Element<'static, Message> {
    button(text(label).size(m::BODY).color(if enabled { p.accent_bright } else { p.muted }))
        .padding([9, 12]).style(move |_, status| p.result(false, status))
        .on_press_maybe(enabled.then_some(message)).into()
}

fn switch(title: &'static str, detail: &'static str, value: bool, enabled: bool,
    edit: fn(bool) -> Edit, p: Palette) -> Element<'static, Message> {
    let mut control = toggler(value);
    if enabled { control = control.on_toggle(move |value| Message::Edit(edit(value))); }
    row![column![text(title).size(15).color(p.foreground), text(detail).size(m::CAPTION).color(p.muted)].spacing(4).width(Length::Fill), control]
        .spacing(12).align_y(Alignment::Center).into()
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

fn theme_card(light: bool, sample: Palette, p: Palette, selected: bool, enabled: bool) -> Element<'static, Message> {
    let preview = container(column![
        container(text("Search applications…").size(m::CAPTION).color(sample.muted)).padding(8).width(Length::Fill).style(move |_| sample.surface_panel()),
        container(text("»  Ghostty").size(m::BODY).color(sample.selection_text)).padding(8).width(Length::Fill).style(move |_| iced::widget::container::Style::default().background(sample.selection)),
        text("    Firefox").size(m::BODY).color(sample.foreground),
    ].spacing(6)).padding(10).width(Length::Fill).style(move |_| sample.panel());
    button(column![preview, text(match (light, selected) { (true, true) => "Forgejo Light · Active", (false, true) => "Forgejo Dark · Active", (true, false) => "Forgejo Light", (false, false) => "Forgejo Dark" }).size(m::CAPTION).color(p.foreground)].spacing(10))
        .padding(10).width(Length::Fill).style(move |_, status| p.result(selected, status)).on_press_maybe((enabled && !selected).then(|| Message::Edit(Edit::Theme(if light { "forgejo-light" } else { "forgejo-dark" }.into())))).into()
}

fn empty_state(icon: &'static str, title: &'static str, detail: &'static str, p: Palette) -> Column<'static, Message> {
    column![container(column![text(icon).size(48).color(p.accent_bright), text(title).size(22).color(p.foreground), description(detail, p)].spacing(m::MEDIUM)).width(Length::Fill).padding(m::LARGE).style(move |_| p.surface_panel())]
}
