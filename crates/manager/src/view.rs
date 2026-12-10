//! Manager layout. No colors are hardcoded here; all styles use the shared palette.
use oml_design_system::keycap;
use crate::app::{App, Area, Connection, Message, Page};
use crate::components::{self, Art, controls::{self, Variant}, dropdown_menu::{self, Action}, list_item, operation::{self, Stage}};
use crate::preferences::Edit;
use iced::widget::{Column, button, column, container, row, scrollable, text, text_input, toggler, pick_list, stack, opaque, bottom_right, center};
use iced::{Alignment, Element, Length, window};
use oml_design_system::{Palette, metrics as m};

pub fn manager(app: &App, _: window::Id) -> Element<'_, Message> {
    let p = app.theme.palette;
    if let Some(step) = app.onboarding { return onboarding(app, step, p); }
    let area = app.page.area();
    let mut tabs = row![].spacing(4).align_y(Alignment::Center);
    for item in Area::ALL {
        tabs = tabs.push(nav(item.label(), area == item, Message::Navigate(item.pages()[0]), p));
    }
    let header = row![
        text("»").size(33).color(p.accent_bright),
        column![text("One More Launcher").size(17).color(p.foreground), text("Manager").size(m::CAPTION).color(p.muted)].width(Length::Fill),
        tabs,
    ].spacing(m::MEDIUM).align_y(Alignment::Center).padding([10, 20]);
    let mut sidebar = column![container(text(area.label()).size(m::CAPTION).color(p.muted)).padding([4,9])].spacing(4);
    for &page in area.pages() {
        let selected = page == app.page;
        let content = row![text(page.icon()).size(17).width(23).color(if page == app.page { p.accent_bright } else { p.muted }), text(page.label()).size(m::BODY).color(if selected { p.selection_text } else { p.foreground }).width(Length::Fill)].align_y(Alignment::Center).spacing(6);
        sidebar = sidebar.push(button(content).width(Length::Fill).padding([9, 9]).style(move |_, status| controls::tab_style(p, selected, status)).on_press(Message::Navigate(page)));
    }
    let sidebar = container(scrollable(sidebar.padding([12,10])).height(Length::Fill).width(Length::Fill))
        .width(190).height(Length::Fill).style(move |_| p.plain_surface());
    let mut content = column![].spacing(m::MEDIUM).width(Length::Fill);
    if area != Area::Extensions || app.page == Page::Installation {
        content = content.push(components::heading(app.page.heading(), p));
    }
    if let Some(error) = &app.snapshot.config_error {
        content = content.push(components::feedback("Configuration could not be fully loaded", error, p.danger, p));
    }
    if let Some(error) = &app.ipc_error {
        content = content.push(components::feedback("Manager activation unavailable", error, p.danger, p));
    }
    if !matches!(app.page, Page::Discover | Page::Installed | Page::ExtensionUpdates)
        && app.marketplace_cancel.is_some() && !detail_building(app) {
        content = content.push(container(column![description("Marketplace operation running.", p),
            row![controls::control("View progress", Message::Navigate(Page::Discover), true, Variant::Secondary, controls::STANDARD, p),
                controls::control("Cancel operation", Message::MarketplaceCancel, true, Variant::Outline, controls::STANDARD, p)].spacing(8)].spacing(8))
            .padding(12).width(Length::Fill).style(move |_| p.surface_panel()));
    }
    if let Some((id,_)) = &app.build_failure {
        let visible_in_page = matches!(app.page, Page::Discover | Page::Installed | Page::ExtensionUpdates)
            || (app.page == Page::PluginDetail && app.plugin_entry().is_some_and(|entry| id.as_ref().is_none_or(|id| id == &entry.id)));
        if !visible_in_page { content = content.push(build_failure(app,p)); }
    }
    content = content.push(page_content(app, p));
    let list_page = matches!(app.page, Page::Discover | Page::Installed | Page::ExtensionUpdates);
    let padding = if list_page { iced::Padding { top: 8.0, right: m::LARGE, bottom: m::LARGE, left: m::LARGE } } else { m::LARGE.into() };
    let content = scrollable(content.padding(padding))
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::default().width(8.0).scroller_width(5.0).margin(2.0)))
        .id(iced::widget::Id::new(crate::app::CONTENT_SCROLL)).height(Length::Fill).width(Length::Fill);
    let content: Element<'_, Message> = if list_page {
        column![marketplace_toolbar(app,p).padding(iced::Padding { top: m::LARGE, right: m::LARGE, bottom: 0.0, left: m::LARGE }), content].height(Length::Fill).width(Length::Fill).into()
    } else { content.into() };
    let status_color = match &app.snapshot.connection {
        Connection::Connected => p.success,
        Connection::Unavailable(_) => p.warning,
        _ => p.muted,
    };
    let mut footer = row![
        text("●").size(10).color(status_color),
        text(app.snapshot.connection.label()).size(m::CAPTION).color(p.muted),
        text("").width(Length::Fill),
    ].spacing(m::SMALL).align_y(Alignment::Center).padding([6, 20]);
    let activity = if app.marketplace_loading { Some("Checking catalogue…") } else if app.marketplace_cancel.is_some() { Some("Building extension…") } else if app.saving { Some("Saving…") } else if app.refreshing { Some("Refreshing…") } else { None };
    if let Some(activity) = activity {
        footer = footer.push(text(activity).size(m::CAPTION).color(p.muted));
    } else if list_page {
        let (label,color) = if app.catalogue_error.is_some() {
            (if app.marketplace.is_some() { "Using cached catalogue" } else { "Catalogue unavailable" }.to_owned(), p.warning)
        } else { (app.marketplace.as_ref().map_or_else(|| "Catalogue not checked".into(), |catalogue| catalogue.status_label()), p.muted) };
        footer = footer.push(text(label).size(m::CAPTION).color(color));
    } else if app.page == Page::Diagnostics && let Some(checked) = app.last_snapshot_at {
        let minutes = checked.elapsed().as_secs() / 60;
        footer = footer.push(text(if minutes == 0 { "Snapshot checked just now".into() } else { format!("Snapshot checked {minutes} min ago") }).size(m::CAPTION).color(p.muted));
    }
    #[cfg(feature = "dev-tools")]
    if activity.is_none() && app.page == Page::Developer && app.developer.busy {
        footer = footer.push(text("Measuring…").size(m::CAPTION).color(p.muted));
    }
    if activity.is_none() && !matches!(&app.snapshot.connection, Connection::Connected) {
        footer = footer.push(controls::control("Reconnect", Message::Refresh, true, Variant::Ghost, controls::COMPACT, p));
    }
    let footer = footer.push(text(format!("v{}", env!("CARGO_PKG_VERSION"))).size(m::CAPTION).color(p.muted));
    let body: Element<'_, Message> = if area == Area::Extensions { content } else { row![sidebar, content].height(Length::Fill).into() };
    let layout = column![header, divider(p), body, divider(p), footer].height(Length::Fill).width(Length::Fill);
    let base: Element<'_, Message> = container(layout).height(Length::Fill).width(Length::Fill).style(move |_| p.panel()).into();
    let mut layers = stack([base]);
    if let Some(result) = &app.notice { layers = layers.push(notice_overlay(result,Message::DismissCurrentNotice,p)); }
    #[cfg(feature = "dev-tools")]
    if app.page == Page::Gallery && app.notice.is_none() && let Some(result) = &app.gallery.notice {
        layers = layers.push(notice_overlay(result,Message::Gallery(crate::gallery::Interaction::Dismiss),p));
    }
    if let Some(dialog) = plugin_dialog(app,p).or_else(|| marketplace_dialog(app,p)).or_else(|| maintenance_dialog(app,p)) { layers = layers.push(dialog); }
    #[cfg(feature = "dev-tools")]
    if app.page == Page::Gallery && app.gallery.dialog {
        layers = layers.push(confirmation_overlay(column![text("Example confirmation").size(20).color(p.foreground), description("This is a preview. No preferences or plugins will be changed.",p), divider(p), row![text("").width(Length::Fill), controls::control("Cancel",Message::CancelDialog,true,Variant::Outline,controls::STANDARD,p), controls::control("Confirm",Message::Gallery(crate::gallery::Interaction::Confirm),true,Variant::Primary,controls::STANDARD,p)].spacing(8)].spacing(12),p));
    }
    layers.into()
}

fn notice_overlay(result: &Result<String,String>, dismiss: Message, p: Palette) -> Element<'_, Message> {
    let (message, symbol, color) = match result {
        Ok(message) if crate::app::transient_notice(message) => (message,"✓",p.success),
        Ok(message) => (message,"!",p.warning),
        Err(message) => (message,"!",p.danger),
    };
    let body = row![text(symbol).size(18).color(color).width(18),
        scrollable(text(message.as_str()).size(m::BODY).color(p.foreground)).height(Length::Shrink).width(Length::Fill),
        controls::icon("×",dismiss,true,p)].spacing(8).align_y(Alignment::Start).width(Length::Fill);
    bottom_right(opaque(container(body).width(360).max_height(160).padding([8,12]).style(move |_| p.surface_panel())))
        .padding(iced::Padding { top: 0.0, right: 20.0, bottom: 48.0, left: 20.0 }).into()
}

fn plugin_dialog(app: &App, p: Palette) -> Option<Element<'_, Message>> {
    use crate::local_plugins::Change;
    if app.page != Page::PluginDetail { return None; }
    let entry = app.plugin_entry()?;
    let manifest = entry.manifest.as_ref().ok()?;
    let (title, warning, label, confirm, danger) = if app.confirm_plugin_defaults {
        ("Restore defaults?", "Reset this extension's preferences to their default values.", "Restore defaults", Message::PluginDefaults, false)
    } else {
        let (id, change) = app.pending_plugin_change.as_ref()?;
        if id != &entry.id { return None; }
        let (title, warning, label, danger) = match change {
            Change::Enable => ("Enable extension?", "Native code runs with your user permissions. Review requested host permissions below.", "Enable", false),
            Change::Disable => ("Disable extension?", "New queries and host actions will be blocked. Dismiss an active plugin view to cancel its work.", "Disable", false),
            Change::Uninstall => ("Uninstall extension?", "Remove the extension and its rollback package? Your preferences will be retained.", "Uninstall", true),
            Change::Rollback => ("Restore previous package?", "Current settings must be compatible. Same-version replacements and additional permissions require approval.", "Rollback", false),
        };
        (title, warning, label, Message::ConfirmPluginChange(id.clone(),*change), danger)
    };
    let mut details = column![text(title).size(20).color(p.foreground), text(manifest.name.as_str()).size(m::BODY).color(p.accent_bright), description(warning,p)].spacing(12);
    if matches!(app.pending_plugin_change.as_ref(), Some((_,Change::Enable))) {
        details = details.push(text(components::permissions(&manifest.capabilities)).size(m::CAPTION).color(p.muted));
    }
    let confirm_button = controls::control(label, confirm, true, if danger { Variant::Destructive } else { Variant::Primary }, controls::STANDARD, p);
    details = details.push(divider(p)).push(row![text("").width(Length::Fill),controls::control("Cancel",Message::CancelDialog,true,Variant::Outline,controls::STANDARD,p),confirm_button].spacing(8).align_y(Alignment::Center));
    Some(confirmation_overlay(details, p))
}

fn maintenance_dialog(app: &App, p: Palette) -> Option<Element<'_, Message>> {
    let (title, detail, label, confirm, cancel, enabled) = if app.confirm_reset && app.page == Page::Search {
        ("Clear usage history?", "Permanently clear usage history, including the legacy migration backup.", "Clear history", Message::ResetHistory, Message::CancelReset, app.editable() && matches!(&app.snapshot.connection, Connection::Connected))
    } else if app.marketplace_clear_confirm && app.page == Page::Storage {
        ("Clear compilation cache?", "Remove Manager's shared compilation cache. Installed extensions and Cargo's global cache are retained.", "Clear cache", Message::MarketplaceConfirmClearCache, Message::MarketplaceCancelClearCache, !app.saving && !app.refreshing)
    } else { return None; };
    Some(confirmation_overlay(column![text(title).size(20).color(p.foreground), description(detail,p), divider(p),
        row![text("").width(Length::Fill), controls::control("Cancel",cancel,true,Variant::Outline,controls::STANDARD,p), controls::control(label,confirm,enabled,Variant::Destructive,controls::STANDARD,p)].spacing(8).align_y(Alignment::Center)].spacing(12),p))
}

fn confirmation_overlay(details: Column<'_, Message>, p: Palette) -> Element<'_, Message> {
    // Keep long permission reviews and error details accessible at the minimum
    // window height. Short confirmations retain their natural height.
    let panel = opaque(container(scrollable(details.width(Length::Fill)).height(Length::Shrink))
        .width(440).max_height(440).padding(20).style(move |_| p.surface_panel()));
    let scrim = iced::widget::mouse_area(container(text("")).width(Length::Fill).height(Length::Fill)
        .style(|_| iced::widget::container::Style::default().background(iced::Color::from_rgba(0.0,0.0,0.0,0.40))))
        .on_press(Message::CancelDialog);
    stack([Element::from(scrim),center(panel).into()]).width(Length::Fill).height(Length::Fill).into()
}

fn marketplace_dialog(app: &App, p: Palette) -> Option<Element<'_, Message>> {
    let idle = !app.saving && !app.refreshing;
    if app.marketplace_review_all {
        let details = column![text("Update all extensions?").size(20).color(p.foreground),
            description("Build updates from trusted source. Additional permissions require approval. Completed updates are retained if a later build fails.", p),
            row![text("").width(Length::Fill), controls::control("Cancel", Message::MarketplaceCancelReview, idle, Variant::Outline, controls::STANDARD, p),
                controls::control("Build & update all", Message::MarketplaceConfirmAll, idle, Variant::Primary, controls::STANDARD, p)].spacing(8).align_y(Alignment::Center)].spacing(12);
        return Some(confirmation_overlay(details, p));
    }
    let id = app.marketplace_review.as_ref()?;
    let manifest = &app.marketplace.as_ref()?.offers.iter().find(|offer| &offer.manifest.id == id)?.manifest;
    let installed = app.snapshot.plugins.as_ref().ok()?.iter().find(|entry| &entry.id == id);
    let update = installed.is_some();
    let title = if update { format!("Update {}?", manifest.name) } else { format!("Install {}?", manifest.name) };
    let version = installed.and_then(|entry| entry.manifest.as_ref().ok()).map_or_else(|| format!("Version {}", manifest.version), |old| format!("Version {} → {}", old.version, manifest.version));
    let warning = if update { "Your current extension stays available until the new build succeeds." } else { "Build and install this extension from the official source repository." };
    let mut actions = row![text("").width(Length::Fill), controls::control("Cancel", Message::MarketplaceCancelReview, idle, Variant::Outline, controls::STANDARD, p)].spacing(8).align_y(Alignment::Center);
    if update {
        actions = actions.push(controls::control("Update", Message::MarketplaceInstall(id.clone(), false), idle, Variant::Primary, controls::STANDARD, p));
    } else {
        actions = actions.push(controls::control("Install disabled", Message::MarketplaceInstall(id.clone(), false), idle, Variant::Outline, controls::STANDARD, p))
            .push(controls::control("Build & enable", Message::MarketplaceInstall(id.clone(), true), idle && manifest.lifecycle != oml_plugin_sdk::manifest::Lifecycle::Background, Variant::Primary, controls::STANDARD, p));
    }
    let mut details = column![text(title).size(20).color(p.foreground), text(version).size(m::CAPTION).color(p.muted), description(warning, p), divider(p)].spacing(10);
    let no_new_grants = update && manifest.capabilities.iter().all(|capability| installed.and_then(|entry| entry.granted.as_ref()).is_some_and(|granted| granted.contains(capability)));
    if no_new_grants {
        details = details.push(text("No additional host permissions requested").size(m::BODY).color(p.foreground));
    } else {
        details = details.push(text("Requested permissions").size(m::BODY).color(p.foreground));
        if manifest.capabilities.is_empty() {
            details = details.push(description("No host permissions requested.", p));
        } else {
            for capability in &manifest.capabilities {
                let existing = installed.and_then(|entry| entry.granted.as_ref()).is_some_and(|granted| granted.contains(capability));
                details = details.push(row![text(components::permissions(std::slice::from_ref(capability))).size(m::BODY).color(p.foreground).width(Length::Fill), text(if existing { "Existing" } else { "Approval required" }).size(m::CAPTION).color(p.muted)].align_y(Alignment::Center));
            }
        }
        if update { details = details.push(description("Additional permissions require approval before enabling the new version.", p)); }
    }
    details = details.push(description("Source builds run with your user permissions.", p)).push(divider(p)).push(actions);
    Some(confirmation_overlay(details, p))
}

fn detail_building(app: &App) -> bool {
    app.page == Page::PluginDetail && app.marketplace_cancel.is_some() && !app.marketplace_loading
        && app.building_plugin.as_deref().is_some_and(|id| app.selected_plugin.as_deref() == Some(id))
}

fn page_content(app: &App, p: Palette) -> Element<'_, Message> {
    let prefs = app.snapshot.preferences.as_ref();
    let shortcut = prefs.map_or("Unavailable", |prefs| prefs.shortcuts.toggle_launcher.as_str());
    let editable = app.editable();
    let connected = matches!(&app.snapshot.connection, Connection::Connected);
    let layout = match app.page {
        Page::General => {
            let shortcut_control: Element<'_, Message> = if cfg!(target_os = "macos") {
                button(row![keycap::keys(shortcut,false,p), text("›").color(p.muted)].spacing(8).align_y(Alignment::Center))
                    .padding(3).style(move |_,status| controls::style(p,Variant::Ghost,status)).on_press(Message::Navigate(Page::Shortcuts)).into()
            } else { controls::control("Desktop settings", Message::Navigate(Page::Shortcuts),true,Variant::Outline,controls::STANDARD,p) };
            let mut rows = vec![
                login_controls(app, p),
                switch("Menu bar / tray icon", "Quick access to the launcher and Manager. You can reopen Manager from the CLI when hidden.", prefs.is_some_and(|v| v.general.show_tray_icon), editable, Edit::Tray, p),
                switch("Dismiss on focus loss", "Close search when switching applications.", prefs.is_some_and(|v| v.general.dismiss_on_focus_loss), editable, Edit::Dismiss, p),
            ];
            if matches!(&app.snapshot.connection, Connection::Offline) {
                rows.push(components::preference("Launcher", "The background search process is not running.", controls::control("Start launcher",Message::StartLauncher,editable,Variant::Primary,controls::STANDARD,p),p));
            }
            column![
            description("Configure startup and everyday launcher behaviour.", p),
            section("Desktop integration", p),
            components::group(rows,p),
            section("Activation",p),
            components::group([components::preference("Global shortcut", "Open the launcher from anywhere.",shortcut_control,p)],p),
            section("Setup",p),
            components::group([components::preference("Welcome setup", "Review the shortcut, theme and startup settings.", controls::control("Replay setup", Message::StartOnboarding, editable, Variant::Outline, controls::STANDARD,p),p)],p),
            description(if connected { "Changes are saved automatically. Live preferences apply to the running launcher." } else { "Changes are saved locally. Live preferences apply when the launcher starts." }, p),
        ]
        }
        Page::Appearance => {
            let selected = prefs.map_or("Unavailable", |v| v.appearance.theme.as_str());
            let can_apply = app.custom_theme_can_apply();
            let mut input = text_input("/path/to/theme.ron", &app.theme_input).padding(8).style(move |_, status| p.input(status));
            if editable { input = input.on_input(Message::ThemeInput); }
            if can_apply { input = input.on_submit(Message::SaveTheme); }
            let custom_active = !crate::preferences::custom_theme_input(selected).is_empty() && prefs.is_some();
            let invalid_path = !app.theme_input.trim().is_empty() && !crate::preferences::custom_theme_valid(&app.theme_input);
            let content = column![description("Choose how the launcher and Manager look. Selecting a theme saves it immediately.", p),
                row![theme_card(false, app.dark.palette, p, selected == "forgejo-dark", editable), theme_card(true, app.light.palette, p, selected == "forgejo-light", editable)].spacing(m::MEDIUM),
                section("Custom themes", p),
                description(if custom_active { "Custom theme selected. Enter another absolute path or select a built-in theme above." } else { "Enter an absolute path to a RON theme (legacy TOML themes also work)." }, p),
                components::group([row![input, controls::control("Apply theme", Message::SaveTheme, can_apply, Variant::Primary, controls::STANDARD,p)].spacing(8).align_y(Alignment::Center).into()],p),
            ];
            if invalid_path { content.push(text("Enter an absolute file path, not a theme name.").size(m::CAPTION).color(p.danger)) } else { content }
        }
        Page::Shortcuts => {
            let mut content = column![description("Customize how you interact with the launcher.", p), section("Global shortcuts",p)];
            if cfg!(target_os = "macos") {
                let enabled = app.shortcut_editable();
                let recorder: Element<'_,Message> = if app.recording_shortcut && app.recording_plugin.is_none() {
                    controls::control("Press shortcut…", Message::CancelShortcutRecording, true, Variant::Outline, controls::STANDARD,p)
                } else {
                    button(keycap::keys(&app.shortcut_input,false,p)).padding(4).style(move |_,status| controls::style(p,Variant::Outline,status))
                        .on_press_maybe((enabled && !app.recording_shortcut).then_some(Message::RecordShortcut)).into()
                };
                content = content.push(components::group([components::preference("Toggle launcher", "Open or dismiss the search window.",
                    row![recorder, controls::control("Reset", Message::ResetShortcut, enabled && !app.recording_shortcut,Variant::Ghost,controls::STANDARD,p)].spacing(6).align_y(Alignment::Center).into(),p)],p));
                if app.recording_shortcut { content = content.push(description("Press Control, Option or Command with a letter, digit, Space, Enter, Tab or arrow. Esc cancels.",p)); }
                else if app.shortcut_input.as_str() != shortcut {
                    content = content.push(row![container(description("Review the new shortcut before applying.",p)).width(Length::Fill), controls::control("Apply shortcut",Message::SaveShortcut,enabled,Variant::Primary,controls::STANDARD,p)].spacing(8).align_y(Alignment::Center));
                }
                if !connected { content = content.push(description("Start the launcher to validate and apply a shortcut.", p)); }
            } else {
                content = content.push(description("Linux shortcuts are managed by your desktop environment. Bind your preferred shortcut to:", p))
                    .push(text("oml toggle").color(p.accent_bright));
            }
            if let Ok(entries) = &app.snapshot.plugins {
                let mut rows = Vec::new();
                for entry in entries {
                    rows.extend(plugin_shortcut_rows(app, entry, p));
                }
                if !rows.is_empty() { content = content.push(section("Extension shortcuts", p)).push(components::group(rows, p)); }
            }
            content = content.push(section("Launcher navigation",p)).push(components::group([
                components::preference("Navigate results", "Move selection up or down.", keycap::keys("up+down",false,p),p),
                components::preference("Activate result", "Run the selected result's primary action.", keycap::keys("enter",false,p),p),
                components::preference("Show actions", "Open the contextual action palette.", keycap::keys("alt+enter",false,p),p),
                components::preference("Dismiss launcher", "Close search or return from actions.", keycap::keys("esc",false,p),p),
            ],p)).push(description("Navigation shortcuts are predefined.",p));
            content
        }
        Page::Search => {
            let mut content = column![description("Personalize the ordering of installed applications.", p),
                components::group([switch("Personalized ranking", "Use locally stored recent and frequent application launches.", prefs.is_some_and(|v| v.search.personalized_ranking), editable, Edit::Ranking, p)],p),
                description("Disabling ranking stops new usage recording without deleting existing history. Search queries are not stored in usage history.", p),
                section("Application usage history", p)];
            content = content.push(components::group([components::preference("Clear usage history", "Remove locally stored application launch history.", controls::control("Clear history…", Message::ConfirmReset, editable && connected, Variant::Outline, controls::STANDARD,p),p)],p));
            if !connected { content = content.push(description("Start the launcher to clear history safely.", p)); }
            content
        }
        Page::Discover | Page::Installed | Page::ExtensionUpdates => marketplace(app, p),
        Page::PluginDetail => plugin_settings(app, p),
        Page::Installation => local_installation(app, p),
        Page::Storage => {
            let idle = !app.saving && !app.refreshing;
            column![description("Manage locally compiled plugin artifacts. Installed extensions and Cargo's global cache are retained.", p), components::group([components::preference("Compilation cache", "Remove locally cached build artifacts.", controls::control("Clear cache…", Message::MarketplaceClearCache, idle, Variant::Outline, controls::STANDARD,p),p)],p)]
        }
        Page::Diagnostics => {
            let mut rows = column![row![container(description("Inspect the local connection and saved configuration.",p)).width(Length::Fill), controls::control("Run checks",Message::Refresh,!app.saving && !app.refreshing,Variant::Outline,controls::STANDARD,p)].spacing(8).align_y(Alignment::Center),
                section("Current snapshot",p),
                components::group([
                    preference("Launcher IPC", "Snapshot from the most recent refresh.", app.snapshot.connection.label(), p),
                    preference("Renderer", "Shared software-rendered interface", "tiny-skia", p),
                    preference("Manager PID", "Separate on-demand process", std::process::id().to_string(), p),
                    preference("Login entry", "Registration only; next-login execution is not verified.", match &app.snapshot.login_entry { Ok(true) => "Present", Ok(false) => "Absent", Err(_) => "Unavailable" },p),
                ],p),
                section("Configuration",p),
                components::group([column![text("Configuration file").size(m::BODY).color(p.foreground),text(app.snapshot.config_path.as_deref().unwrap_or("Unavailable")).size(m::CAPTION).color(p.muted)].spacing(4).into(),
                    components::preference("Reload configuration", "Apply the current configuration again.",controls::control("Reload", Message::ReloadConfiguration, !app.saving && !app.refreshing && connected,Variant::Outline,controls::STANDARD,p),p)],p),
            ];
            if app.refreshing { rows = rows.push(operation::indicator(Stage::Preparing,true,p)); }
            if let Connection::Unavailable(error) = &app.snapshot.connection { rows = rows.push(components::feedback("Connection unavailable", error, p.warning, p)); }
            #[cfg(feature = "dev-tools")]
            { rows = rows.push(action("Open performance lab", Message::Navigate(Page::Developer), true, p)); }
            rows.push(description("Checks are manual; no background polling is used.", p))
        }
        #[cfg(feature = "dev-tools")]
        Page::Developer => {
            let state = &app.developer;
            let mut rows = column![description("Developer builds only. On-demand measurements; no polling or telemetry.", p),
                section("Process resources", p),
                components::group([row![controls::control("Sample resources", Message::SampleResources, !state.busy, Variant::Primary, controls::STANDARD,p), controls::control("Copy sample", Message::DeveloperCopy(false), !state.resources.is_empty(), Variant::Outline,controls::STANDARD,p)].spacing(8).into(),
                    report(&state.resources,"No resource sample yet.",p)],p),
                section("Synthetic search benchmark", p),
                description("256 applications, 128 usage entries, 900 samples. Measures filtering, not first paint.", p),
                components::group([row![controls::control("Run benchmark",Message::RunBenchmark,!state.busy,Variant::Primary,controls::STANDARD,p), controls::control("Copy benchmark",Message::DeveloperCopy(true),!state.benchmark.is_empty(),Variant::Outline,controls::STANDARD,p)].spacing(8).into(),
                    report(&state.benchmark,"No benchmark run yet.",p)],p),
                description(if state.busy { "Measurement in progress… Keep both windows undisturbed." } else { "Sample with the launcher hidden. CPU is measured over a quiet interval before memory diagnostics. The Manager itself is included separately." }, p)];
            if let Some(catalogue) = &app.marketplace {
                rows = rows.push(section("Marketplace source", p)).push(components::group([column![text("Source revision").size(m::BODY),text(catalogue.revision.as_str()).size(m::CAPTION).color(p.muted)].spacing(4).into(),column![text("SDK revision").size(m::BODY),text(catalogue.core_revision.as_str()).size(m::CAPTION).color(p.muted)].spacing(4).into()],p));
            }
            rows
        }
        #[cfg(feature = "dev-tools")]
        Page::Gallery => crate::gallery::view(app,p),
        Page::Updates => components::state(&app.artwork, Art::Empty, "Launcher updates", "Self-updates are not available yet. Plugin updates are under Extensions.",p)
            .push(container(controls::control("Extension updates",Message::Navigate(Page::ExtensionUpdates),true,Variant::Outline,controls::STANDARD,p)).width(Length::Fill).align_x(iced::alignment::Horizontal::Center)),
        Page::About => column![row![text("»").size(48).color(p.accent_bright),column![text("One More Launcher").size(20).color(p.foreground),description("Local-first. Lightweight. Extensible.",p)].spacing(4)].spacing(12).align_y(Alignment::Center),
            components::group([preference("Version", "Manager and launcher workspace version", env!("CARGO_PKG_VERSION"), p),
                preference("Interface", "Rust native desktop application", "Iced / tiny-skia", p)],p),
            description("The Manager is a separate executable and terminates when its window is closed.", p)],
    };
    layout.spacing(if app.page.area() == Area::Extensions { 10 } else if app.page == Page::General { 12 } else { 16 }).width(Length::Fill).into()
}

fn marketplace_toolbar(app: &App, p: Palette) -> Column<'_, Message> {
    let idle = !app.saving && !app.refreshing;
    let updates = app.update_count();
    let toolbar = row![container(components::heading("Extensions", p)).width(Length::Fill),
        controls::with_tooltip(controls::icon("↻", Message::MarketplaceRefresh, idle, p), "Refresh catalogue", p),
        dropdown_menu::menu("extensions".into(), vec![Action::new("Install local package…", "↓", Message::Navigate(Page::Installation)), Action::new("Storage & caches", "▤", Message::Navigate(Page::Storage))], idle, p)].spacing(4).align_y(Alignment::Center);
    let tabs = row![nav("All", app.page == Page::Discover, Message::Navigate(Page::Discover), p),
        nav("Installed", app.page == Page::Installed, Message::Navigate(Page::Installed), p),
        nav(if updates > 0 { format!("Updates ({updates})") } else { "Updates".into() }, app.page == Page::ExtensionUpdates, Message::Navigate(Page::ExtensionUpdates), p),
        text("").width(Length::Fill),
        if updates > 1 && app.page == Page::ExtensionUpdates { action("Update all…", Message::MarketplaceUpdateAll, idle, p) } else { text("").into() }]
        .align_y(Alignment::Center).spacing(4);
    column![toolbar].push(text_input("Search extensions…", &app.extension_search).on_input(Message::ExtensionSearch).padding(8).style(move |_, status| p.input(status)))
        .push(tabs).push(divider(p)).spacing(10).width(Length::Fill)
}

fn marketplace(app: &App, p: Palette) -> Column<'_, Message> {
    let idle = !app.saving && !app.refreshing;
    let updates = app.update_count();
    let mut content = column![].width(Length::Fill);
    if app.refreshing && app.snapshot.plugins.is_err() {
        return content.push(components::state(&app.artwork, Art::Loading, "Loading extensions", "Reading your installed extensions.", p));
    }
    let entries = match &app.snapshot.plugins {
        Ok(entries) => entries.as_slice(),
        Err(error) => return content.push(text(error.as_str()).color(p.danger)),
    };
    let mut ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
    if let Some(catalogue) = &app.marketplace { ids.extend(catalogue.offers.iter().map(|offer| offer.manifest.id.as_str())); }
    ids.sort_unstable(); ids.dedup();
    let query = app.extension_search.trim().to_lowercase();
    let mut visible = 0;
    let mut build_visible = false;
    for id in ids {
        let entry = entries.iter().find(|entry| entry.id == id);
        let offer = app.marketplace.as_ref().and_then(|c| c.offers.iter().find(|o| o.manifest.id == id));
        let installed = entry.and_then(|entry| entry.manifest.as_ref().ok());
        let offered = offer.map(|offer| &offer.manifest);
        let update = installed.zip(offered).is_some_and(|(old, new)| crate::marketplace::newer(&old.version, &new.version));
        if (app.page == Page::Installed && entry.is_none()) || (app.page == Page::ExtensionUpdates && !update) { continue; }
        let manifest = installed.or(offered);
        let name = manifest.map_or(id, |m| m.name.as_str());
        let details = manifest.map_or("Invalid local package", |m| m.description.as_str());
        let building = !app.marketplace_loading && app.marketplace_cancel.is_some() && app.building_plugin.as_deref() == Some(id);
        if !building && app.marketplace_review.as_deref() != Some(id) && !query.is_empty() && !format!("{name} {details} {id}").to_lowercase().contains(&query) { continue; }
        visible += 1;
        let version = match (installed, offered) {
            (Some(old), Some(new)) if update => format!("{} → {}", old.version, new.version),
            (Some(old), _) => old.version.clone(), (_, Some(new)) => new.version.clone(), _ => String::new(),
        };
        let (status, status_color) = match entry.map(|entry| &entry.enabled) {
            Some(Ok(true)) => ("Enabled", p.success), Some(Ok(false)) => ("Disabled", p.muted),
            Some(Err(_)) => ("Unavailable", p.warning), None => ("Not installed", p.muted),
        };
        let mut metadata = row![text(version).size(m::CAPTION).color(if update { p.accent_bright } else { p.muted }),
            text("·").size(m::CAPTION).color(p.muted), text(status).size(m::CAPTION).color(status_color)].spacing(5);
        let mut title = row![text(name).size(16).color(p.foreground)].spacing(8).align_y(Alignment::Center);
        if offered.is_some() { title = title.push(components::official_badge(p)); }
        else { metadata = metadata.push(text("· Local").size(m::CAPTION).color(p.muted)); }
        let icon = crate::plugin_icon::preferred(entry.and_then(|e| e.icon.as_deref()), offer.and_then(|o| o.icon.as_deref()));
        let icon_key = format!("{}:{id}", if entry.is_some() { "installed" } else { "catalogue" });
        let mut labels = row![components::plugin_icon(&app.artwork, &icon_key, icon, 38, p),
            column![title, text(details).size(m::CAPTION).color(p.muted), metadata].spacing(2).width(Length::Fill)]
            .spacing(10).align_y(Alignment::Center).width(Length::Fill);
        if entry.is_some() && !building && !update { labels = labels.push(text("›").size(17).color(p.muted)); }
        let left: Element<'_, Message> = if entry.is_some() {
            button(labels).padding([4,6]).width(Length::Fill).style(move |_, status| controls::navigation_style(p, status))
                .on_press_maybe(idle.then(|| Message::SelectPlugin(id.into()))).into()
        } else { container(labels).padding([4,6]).width(Length::Fill).into() };
        let mut line = row![left].spacing(6).align_y(Alignment::Center);
        if building {
            line = line.push(text("Working…").size(m::CAPTION).color(p.muted));
        } else if update { line = line.push(extension_action("Update", Message::MarketplaceSelect(id.into()), idle, p)); }
        else if entry.is_none() { line = line.push(extension_action("Install", Message::MarketplaceSelect(id.into()), idle, p)); }
        content = content.push(list_item::item(line.padding([5,6]).width(Length::Fill).into(), p));
        if building { build_visible = true; content = content.push(build_progress(app, p)); }
        content = content.push(divider(p));
    }
    if app.marketplace_cancel.is_some() && !app.marketplace_loading && !build_visible { content = content.push(build_progress(app, p)); }
    if visible == 0 {
        let (art,title,detail) = if app.page != Page::Installed && app.marketplace.is_none() && app.marketplace_loading {
            (Art::Loading,"Discovering extensions","Retrieving the official catalogue…")
        } else if app.page != Page::Installed && app.marketplace.is_none() && app.catalogue_error.is_some() {
            (Art::Offline,"Catalogue unavailable","Could not reach the official repository. Try again.")
        } else if !query.is_empty() { (Art::Search,"No matching extensions","Try a different search.") }
        else if app.page == Page::Installed { (Art::Empty,"Make it your own","Install extensions to make your launcher more useful.") }
        else if app.page == Page::ExtensionUpdates && app.marketplace.is_some() && updates == 0 {
            (Art::Current,"No updates available","No newer versions in the loaded catalogue.")
        } else { (Art::Empty,"No extensions to display","Refresh the catalogue to discover extensions.") };
        content = content.push(components::state(&app.artwork,art,title,detail,p));
        if art == Art::Offline { content = content.push(container(action("Try again",Message::MarketplaceRefresh,idle,p)).width(Length::Fill).align_x(iced::alignment::Horizontal::Center)); }
        else if app.page == Page::Installed && query.is_empty() { content = content.push(container(action("Explore extensions",Message::Navigate(Page::Discover),true,p)).width(Length::Fill).align_x(iced::alignment::Horizontal::Center)); }
    }
    if app.marketplace_loading { content = content.push(build_progress(app, p)); }
    else if let Some(error) = &app.catalogue_error {
        content = content.push(row![text(if app.marketplace.is_some() { "Refresh failed · Showing saved catalogue" } else { "Catalogue refresh failed" }).size(m::CAPTION).color(p.warning).width(Length::Fill),
            action(if app.build_logs_open { "Hide details" } else { "Details" },Message::ToggleBuildLogs,app.marketplace_cancel.is_none() && app.build_failure.is_none(),p)].align_y(Alignment::Center));
        if app.build_logs_open && app.marketplace_cancel.is_none() && app.build_failure.is_none() { content = content.push(operation::console(error, app.build_log_follow, p)); }
    }
    if app.build_failure.is_some() { content = content.push(build_failure(app,p)); }
    content
}

fn build_progress(app: &App, p: Palette) -> Element<'_, Message> {
    let phase = app.marketplace_progress.lines().next().unwrap_or("Preparing source build…");
    let stage = Stage::from_phase(phase);
    let name = app.building_plugin.as_deref().and_then(|id| app.marketplace.as_ref()?.offers.iter().find(|offer| offer.manifest.id == id)).map(|offer| offer.manifest.name.as_str());
    let title = if app.marketplace_loading { "Refreshing catalogue".to_owned() }
        else if let Some(name) = name {
            let installed = app.building_plugin.as_deref().is_some_and(|id| app.snapshot.plugins.as_ref().is_ok_and(|entries| entries.iter().any(|entry| entry.id == id)));
            format!("{} {name}", if installed { "Updating" } else { "Installing" })
        }
        else { "Updating extensions".to_owned() };
    let cancelling = app.marketplace_cancel.as_ref().is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire));
    let can_cancel = !cancelling && (stage != Stage::Install || app.building_plugin.is_none());
    let status = if cancelling { "Cancelling…" } else if app.marketplace_loading { "Checking the official repository…" } else { stage.label() };
    let heading = row![column![text(title).size(m::BODY).color(p.foreground), text(status).size(m::CAPTION).color(p.muted)].spacing(3).width(Length::Fill),
        action(if app.build_logs_open { "Hide details" } else { "Details" }, Message::ToggleBuildLogs, true, p),
        controls::control(if stage == Stage::Install && app.building_plugin.is_none() && !app.marketplace_loading { "Cancel remaining" } else { "Cancel" }, Message::MarketplaceCancel, can_cancel, Variant::Outline, controls::COMPACT, p)]
        .spacing(6).align_y(Alignment::Center);
    let mut body = column![heading, operation::indicator(stage, app.marketplace_loading, p)].spacing(8).width(Length::Fill);
    if !app.marketplace_loading {
        body = body.push(text(format!("Stage {} of 5", stage.index()+1)).size(m::CAPTION).color(p.muted));
    }
    if app.build_logs_open { body = body.push(operation::console(&app.marketplace_progress, app.build_log_follow, p)); }
    container(body).padding(10).width(Length::Fill).style(move |_| p.surface_panel()).into()
}

fn build_failure(app: &App, p: Palette) -> Element<'_, Message> {
    let Some((_, error)) = &app.build_failure else { return text("").into(); };
    let mut body = column![row![text("Extension operation did not complete").size(m::BODY).color(p.danger).width(Length::Fill),
        action(if app.build_logs_open { "Hide details" } else { "Details" }, Message::ToggleBuildLogs, true, p),
        action("Dismiss", Message::DismissBuildFailure, true,p)].align_y(Alignment::Center).spacing(6)].spacing(8).width(Length::Fill);
    if app.build_logs_open { body = body.push(operation::console(error, app.build_log_follow,p)); }
    container(body).padding(10).width(Length::Fill).style(move |_| p.surface_panel()).into()
}

fn local_installation(app: &App, p: Palette) -> Column<'_, Message> {
    let editable = !app.saving && !app.refreshing;
    let mut input = text_input("Absolute path to the staged package folder", &app.package_path).padding(10).style(move |_, status| p.input(status));
    if editable { input = input.on_input(Message::PackagePath); }
    let mut content = column![action("← Extensions", Message::Navigate(Page::Discover), editable, p), description("Install a local package containing plugin.ron and its executable. Installation never executes the plugin.", p),
        section("Local package", p), input,
        controls::control("Inspect package", Message::InspectPackage, editable && !app.package_path.trim().is_empty(), Variant::Primary, controls::STANDARD, p)];
    if let Some(preview) = &app.package_preview {
        let manifest = &preview.manifest;
        content = content.push(divider(p)).push(text(manifest.name.as_str()).size(20).color(p.foreground))
            .push(description(manifest.description.as_str(), p))
            .push(text(format!("{} · {} · {} bytes", manifest.id, manifest.version, preview.bytes)).size(m::BODY))
            .push(text(format!("Publisher (self-declared): {}", manifest.publisher)).size(m::BODY))
            .push(text(components::permissions(&manifest.capabilities)).size(m::BODY))
            .push(description("Local, unverified package. Native plugins run with your account permissions. Explicitly enable only code you trust.", p));
        match app.snapshot.plugins.as_ref() {
            Ok(entries) => match entries.iter().find(|entry| entry.id == manifest.id) {
                None => content = content.push(controls::control("Install disabled", Message::InstallPackage, editable, Variant::Primary, controls::STANDARD, p)),
                Some(entry) if entry.manifest.as_ref().is_ok_and(|installed| installed.version == manifest.version) => {
                    content = content.push(description("Replace this development build without uninstalling. Settings and shortcuts are retained; the previous package is kept for rollback. The replacement is installed disabled.", p))
                        .push(controls::control("Replace local build (disabled)", Message::ReplaceLocalPackage, editable, Variant::Primary, controls::STANDARD, p));
                }
                Some(_) => content = content.push(description("A different version or invalid package is installed. Use the normal extension update or repair workflow.", p)),
            },
            Err(_) => content = content.push(description("Installed packages could not be inspected. Refresh before installing.", p)),
        }
    }
    content.push(divider(p)).push(description("Use Extensions for official source-based installation.", p))
}

fn plugin_settings(app: &App, p: Palette) -> Column<'_, Message> {
    use oml_plugin_sdk::settings::Kind;
    use crate::local_plugins::Change;
    let editable = !app.saving && !app.refreshing;
    let dirty = app.plugin_dirty();
    let discrete = editable && !dirty;
    let mut content = column![action("← Extensions", Message::Navigate(app.detail_origin), editable, p)];
    let Some(entry) = app.plugin_entry() else { return content.push(description("Plugin no longer installed.", p)); };
    let manifest = match &entry.manifest { Ok(manifest) => manifest, Err(error) => return content.push(text(error.as_str()).color(p.danger)) };
    let enabled = matches!(&entry.enabled, Ok(true));
    let status = match &entry.enabled { Ok(true) => "Enabled", Ok(false) => "Disabled", Err(_) => "Unavailable" };
    let mut toggle = toggler(enabled);
    if discrete && entry.enabled.is_ok() { let id = entry.id.clone(); toggle = toggle.on_toggle(move |value| Message::RequestPluginChange(id.clone(), if value { Change::Enable } else { Change::Disable })); }
    let actions = vec![
        Action::new("Restore defaults…", "↶", Message::RequestPluginDefaults).available(entry.values.as_ref().is_ok_and(|values| manifest.settings.iter().any(|field| values.get(&field.id) != Some(&field.default)))),
        Action::new("Rollback…", "↺", Message::RequestPluginChange(entry.id.clone(), Change::Rollback)).available(entry.rollback.is_some()),
        Action::new("Uninstall…", "×", Message::RequestPluginChange(entry.id.clone(), Change::Uninstall)).destructive().available(entry.enabled.is_ok()),
    ];
    let menu = dropdown_menu::menu(format!("detail:{}", entry.id), actions, discrete, p);
    let offer = app.marketplace.as_ref().and_then(|c| c.offers.iter().find(|o| o.manifest.id == entry.id));
    let icon = crate::plugin_icon::preferred(entry.icon.as_deref(), offer.and_then(|o| o.icon.as_deref()));
    let key = format!("installed:{}",entry.id);
    let mut title = row![text(manifest.name.as_str()).size(24).color(p.foreground)].spacing(8).align_y(Alignment::Center);
    if offer.is_some() { title = title.push(components::official_badge(p)); }
    content = content.push(row![components::plugin_icon(&app.artwork,&key,icon,48,p),
        column![title, text(format!("{} · v{} · {}", manifest.publisher, manifest.version, status)).size(m::CAPTION).color(p.muted),
            text(manifest.description.as_str()).size(m::CAPTION).color(p.muted)].spacing(3).width(Length::Fill),
        controls::with_tooltip(toggle.into(), match &entry.enabled { Ok(true) => "Extension enabled", Ok(false) => "Extension disabled", Err(_) => "Extension unavailable" }, p), menu].spacing(10).align_y(Alignment::Center));
    if detail_building(app) { content = content.push(build_progress(app, p)); }
    else if let Some(offer) = offer.filter(|o| crate::marketplace::newer(&manifest.version, &o.manifest.version)) {
        let update = row![text("↑").size(20).color(p.accent_bright),
            column![text(format!("Version {} available", offer.manifest.version)).size(controls::FONT).color(p.foreground),
                text(format!("Update from {}", manifest.version)).size(m::CAPTION).color(p.muted)].spacing(3).width(Length::Fill),
            extension_action("Update", Message::MarketplaceSelect(entry.id.clone()), discrete, p)]
            .align_y(Alignment::Center).spacing(10);
        content = content.push(container(update).padding([8,10]).width(Length::Fill).style(move |_| p.surface_panel()));
    }
    if app.build_failure.as_ref().is_some_and(|(id,_)| id.as_ref().is_none_or(|id| id == &entry.id)) {
        content = content.push(build_failure(app,p));
    }
    if let Err(error) = &entry.enabled { content = content.push(components::feedback("Extension status unavailable", error, p.danger, p)); }
    let info = app.plugin_info.as_ref().filter(|info| info.manifest.as_ref() == manifest && enabled).map(|info| &info.result);
    if manifest.settings_mode.is_some() {
        let status = match info {
            Some(Ok(info)) => info.status.as_str(), Some(Err(error)) => error.as_str(),
            None if app.plugin_info_loading => "Checking…", None => "Not checked",
        };
        content = content.push(section("Extension information", p)).push(components::group(vec![components::preference(
            "Status", status, controls::control("Refresh", Message::QueryPluginInfo, discrete && enabled && !app.plugin_info_loading && !app.marketplace_loading, Variant::Outline, controls::STANDARD, p), p)], p));
    }
    if entry.values.is_ok() {
        if !manifest.settings.is_empty() {
            let mut preferences = Vec::new();
            for field in &manifest.settings {
                let raw = app.plugin_draft.get(&field.id).map(String::as_str).unwrap_or_default();
                let setting = |value: String| Message::PluginSetting(entry.id.clone(),field.id.clone(),value);
                let dynamic = info.and_then(|result| result.as_ref().ok()).and_then(|info| info.choices.iter().find(|choices| choices.setting_id == field.id));
                let control: Element<'_, Message> = if let Some(choices) = dynamic {
                    let options: Vec<_> = choices.options.iter().cloned().map(DynamicChoice).collect();
                    let selected = options.iter().find(|choice| choice.0.value == raw).cloned()
                        .or_else(|| { let mut matching = options.iter().filter(|choice| choice.0.label == raw); let first = matching.next()?; matching.next().is_none().then(|| first.clone()) });
                    if discrete {
                        let id = field.id.clone(); let plugin = entry.id.clone();
                        pick_list(options, selected, move |choice: DynamicChoice| Message::PluginSetting(plugin.clone(), id.clone(), choice.0.value))
                            .placeholder("Choose…").width(180).text_size(m::BODY).padding(6).style(move |_, status| controls::select_style(p, status)).menu_style(move |_| controls::select_menu_style(p)).into()
                    } else { text(selected.map_or_else(|| "Choose…".into(), |choice| choice.0.label)).size(m::BODY).color(p.muted).into() }
                } else if manifest.dynamic_settings.contains(&field.id) {
                    // Do not display internal identifiers or offer an unvalidated text field.
                    let label = if raw.is_empty() { "Default" } else { "Saved selection" };
                    text(format!("{label} · Refresh to choose")).size(m::BODY).color(p.muted).into()
                } else { match &field.kind {
                    Kind::Boolean => {
                        let mut control = toggler(raw == "true");
                        if discrete { let id = field.id.clone(); let plugin = entry.id.clone(); control = control.on_toggle(move |value| Message::PluginSetting(plugin.clone(),id.clone(),value.to_string())); }
                        control.into()
                    }
                    Kind::Integer { min, max } if max.saturating_sub(*min) <= 100 => {
                        let current = raw.parse::<i64>().unwrap_or(*min).clamp(*min,*max);
                        controls::stepper(current, (discrete && current > *min).then(|| setting(current.saturating_sub(1).to_string())),
                            (discrete && current < *max).then(|| setting(current.saturating_add(1).to_string())),p)
                    }
                    Kind::Select { options } if options.len() <= 2 && options.iter().all(|option| option.len() <= 12) => {
                        let mut choices = row![].spacing(2);
                        for option in options {
                            let selected = option == raw;
                            choices = choices.push(button(text(display_option(option)).size(m::BODY)).padding([7,9]).style(move |_,status| p.result(selected,status))
                                .on_press_maybe((discrete && !selected).then(|| setting(option.clone()))));
                        }
                        choices.into()
                    }
                    Kind::Select { options } => {
                        if discrete {
                            let id = field.id.clone(); let plugin = entry.id.clone();
                            pick_list(options.iter().cloned().map(Choice).collect::<Vec<_>>(), Some(Choice(raw.to_owned())), move |value: Choice| Message::PluginSetting(plugin.clone(),id.clone(),value.0)).width(156).text_size(m::BODY).padding(6).style(move |_, status| controls::select_style(p, status)).menu_style(move |_| controls::select_menu_style(p)).into()
                        } else {
                            container(row![text(display_option(raw)).size(m::BODY).color(p.muted).width(Length::Fill), components::chevron(&app.artwork, false, p)].align_y(Alignment::Center))
                                .width(156).padding(6).style(move |_| p.surface_panel()).into()
                        }
                    }
                    Kind::Text { .. } | Kind::Integer { .. } => {
                        let mut input = text_input("Value",raw).width(180).padding(7).style(move |_,status| p.input(status));
                        if editable { let id = field.id.clone(); let plugin = entry.id.clone(); input = input.on_input(move |value| Message::PluginTextInput(plugin.clone(),id.clone(),value)).on_submit(Message::SavePluginSettings); }
                        let hint = match &field.kind { Kind::Integer { min, max } => format!("{min}–{max}"), Kind::Text { .. } => String::new(), _ => unreachable!() };
                        if hint.is_empty() { input.into() } else { column![input,text(hint).size(m::CAPTION).color(p.muted)].spacing(3).into() }
                    }
                }};
                preferences.push(components::preference(field.label.as_str(),field.description.as_str(),control,p));
            }
            content = content.push(section("Preferences", p))
                .push(components::group(preferences,p));
            let mut tools = row![text("").width(Length::Fill)].spacing(6).align_y(Alignment::Center);
            if dirty && !app.saving {
                tools = tools.push(controls::control("Discard", Message::DiscardPluginDraft, editable, Variant::Outline, controls::STANDARD, p)).push(controls::control("Apply", Message::SavePluginSettings, editable, Variant::Primary, controls::STANDARD, p));
            } else { tools = tools.push(text(if app.marketplace_cancel.is_some() { "Preferences temporarily locked" } else if app.plugin_info_loading { "Checking extension information…" } else if app.saving { "Saving…" } else if matches!(&app.notice,Some(Err(_))) { "Review save error" } else { "Saved automatically" }).size(m::CAPTION).color(p.muted)); }
            content = content.push(tools);
            if dirty && !app.saving { content = content.push(text("Apply or discard text edits before changing other settings. Unapplied text is discarded when leaving this page.").size(m::CAPTION).color(p.muted)); }
        } else { content = content.push(description("This extension has no preferences.",p)); }
    } else if let Err(error) = &entry.values {
        content = content.push(components::feedback("Extension preferences unavailable", error, p.danger, p)).push(description("Existing settings were not overwritten.",p));
    }
    let shortcut_rows = plugin_shortcut_rows(app, entry, p);
    if !shortcut_rows.is_empty() {
        content = content.push(section("Shortcuts", p)).push(components::group(shortcut_rows, p));
    }
    let advanced = if app.advanced_open {
        let lifecycle = match manifest.lifecycle { oml_plugin_sdk::manifest::Lifecycle::OnDemand => "On demand", oml_plugin_sdk::manifest::Lifecycle::Session => "Session", oml_plugin_sdk::manifest::Lifecycle::Background => "Background" };
        let mut info = column![info_row("Permissions", components::permissions(&manifest.capabilities),p), info_row("Lifecycle",lifecycle,p)].spacing(8);
        if let Some(previous) = &entry.rollback { info = info.push(info_row("Previous version",previous.version.clone(),p)); }
        Some(info.into())
    } else { None };
    content = content.push(components::accordion(&app.artwork, "Advanced information", app.advanced_open, Message::ToggleAdvanced, advanced,p));
    content
}

/// Render the same command assignments in Preferences and extension details.
fn plugin_shortcut_rows<'a>(app: &'a App, entry: &'a crate::plugin_settings::Entry, p: Palette) -> Vec<Element<'a, Message>> {
    let Ok(manifest) = &entry.manifest else { return Vec::new(); };
    manifest.commands.iter().filter(|command| command.global_shortcut).map(|command| {
        let saved = app.snapshot.preferences.as_ref().and_then(|prefs| prefs.shortcuts.command(&entry.id, &command.id));
        let recording = app.recording_shortcut && app.recording_plugin.as_ref().is_some_and(|(plugin, id)| plugin == &entry.id && id == &command.id);
        let enabled = app.shortcut_editable() && !app.recording_shortcut && entry.enabled == Ok(true) && !app.plugin_dirty();
        let control: Element<'a, Message> = if !cfg!(target_os = "macos") {
            text("Desktop shortcut").size(m::CAPTION).color(p.muted).into()
        } else if recording {
            controls::control("Press shortcut…", Message::CancelShortcutRecording, true, Variant::Outline, controls::STANDARD, p)
        } else {
            let set = Message::RecordPluginShortcut(entry.id.clone(), command.id.clone());
            let mut buttons = row![].spacing(6).align_y(Alignment::Center);
            buttons = if let Some(saved) = saved {
                buttons.push(button(keycap::keys(saved, false, p)).padding(4).style(move |_, status| controls::style(p, Variant::Outline, status)).on_press_maybe(enabled.then_some(set)))
                    .push(controls::control("Clear", Message::ClearPluginShortcut(entry.id.clone(), command.id.clone()), app.shortcut_editable() && !app.recording_shortcut && !app.plugin_dirty(), Variant::Ghost, controls::STANDARD, p))
            } else { buttons.push(controls::control("Set shortcut", set, enabled, Variant::Outline, controls::STANDARD, p)) };
            buttons.into()
        };
        let detail = if !cfg!(target_os = "macos") {
            format!("oml open --plugin {} --command {}", entry.id, command.id)
        } else if recording { "Press a modified key; Esc cancels. Assignment is saved after recording.".into() }
        else if entry.enabled != Ok(true) { format!("{} · Disabled", manifest.name) }
        else { format!("{} · {}", manifest.name, command.description) };
        row![column![text(command.title.as_str()).size(m::BODY).color(p.foreground), text(detail).size(m::CAPTION).color(p.muted)].spacing(4).width(Length::Fill), control].spacing(16).align_y(Alignment::Center).into()
    }).collect()
}

#[derive(Clone,PartialEq,Eq)]
struct Choice(String);

#[derive(Debug, Clone, PartialEq, Eq)]
struct DynamicChoice(oml_plugin_sdk::presentation::SettingOption);
impl std::fmt::Display for DynamicChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0.label) }
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&display_option(&self.0)) }
}
fn display_option(value: &str) -> String {
    let mut chars = value.chars();
    chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}
fn info_row<'a>(label: &'static str, value: impl Into<String>, p: Palette) -> Element<'a,Message> {
    row![text(label).size(m::CAPTION).color(p.muted).width(Length::Fill),text(value.into()).size(m::BODY).color(p.foreground)].spacing(10).align_y(Alignment::Center).into()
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
            let mut body = column![text("One shortcut away.").size(32), description("Choose how to summon your launcher.", p), shortcut_panel(shortcut, p)];
            if cfg!(target_os = "macos") {
                let mut input = text_input("ctrl+shift+space", &app.shortcut_input).padding(10).style(move |_, status| p.input(status));
                if ready && connected { input = input.on_input(Message::ShortcutInput); }
                body = body.push(row![input, action("Apply shortcut", Message::SaveShortcut, ready && connected && app.shortcut_input.as_str() != shortcut, p)].spacing(8));
            } else {
                body = body.push(description("On Linux, set your global shortcut in desktop settings to ~/.local/bin/oml toggle (use the absolute path).", p));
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
            description("Extensions are optional. Discover and install them in the Extensions section.", p),
            if matches!(&app.snapshot.connection, Connection::Offline) { action("Start launcher", Message::StartLauncher, ready, p) } else { description(app.snapshot.connection.label(), p) }],
    };
    let mut body = body.spacing(20).padding(28).width(Length::Fill);
    if let Some(result) = &app.notice {
        let (message, color) = match result { Ok(message) => (message, p.success), Err(message) => (message, p.danger) };
        body = body.push(text(message.as_str()).size(m::BODY).color(color));
    }
    if let Some(error) = &app.snapshot.config_error { body = body.push(text(error.as_str()).color(p.danger)); }
    let footer = row![controls::control("Back", Message::OnboardingBack, ready && step > 0, Variant::Outline, controls::STANDARD, p), text("").width(Length::Fill),
        text(format!("{} / 4", step + 1)).color(p.muted), text("").width(Length::Fill),
        if step == 3 { controls::control("Finish setup", Message::FinishOnboarding, ready, Variant::Primary, controls::STANDARD, p) } else { controls::control("Continue", Message::OnboardingNext, ready, Variant::Primary, controls::STANDARD, p) }].spacing(12).align_y(Alignment::Center).padding([12, 24]);
    container(column![header, divider(p), scrollable(body).height(Length::Fill), divider(p), footer].height(Length::Fill))
        .height(Length::Fill).width(Length::Fill).style(move |_| p.panel()).into()
}

fn nav(label: impl Into<String>, selected: bool, action: Message, p: Palette) -> Element<'static, Message> {
    let label: String = label.into();
    button(text(label).size(m::BODY).color(if selected { p.selection_text } else { p.foreground }))
        .padding([8, 12]).style(move |_, status| controls::tab_style(p, selected, status)).on_press(action).into()
}

fn divider(p: Palette) -> Element<'static, Message> {
    container(text("")).width(Length::Fill).height(1).style(move |_| p.divider()).into()
}

fn description<'a>(value: &'a str, p: Palette) -> Element<'a, Message> {
    text(value).size(m::BODY).color(p.muted).into()
}

fn section(value: &'static str, p: Palette) -> Element<'static, Message> {
    components::section(value, p)
}

fn preference<'a>(title: &'static str, detail: &'static str, value: impl Into<String>, p: Palette) -> Element<'a, Message> {
    components::preference(title,detail,text(value.into()).size(m::BODY).color(p.foreground).into(),p)
}

fn action(label: &'static str, message: Message, enabled: bool, p: Palette) -> Element<'static, Message> {
    controls::control(label, message, enabled, Variant::Ghost, controls::STANDARD, p)
}

fn extension_action(label: &'static str, message: Message, enabled: bool, p: Palette) -> Element<'static, Message> {
    controls::control(label, message, enabled, if matches!(label, "Install" | "Build & enable") { Variant::Primary } else { Variant::Secondary }, controls::COMPACT, p)
}

fn switch(title: &'static str, detail: &'static str, value: bool, enabled: bool,
    edit: fn(bool) -> Edit, p: Palette) -> Element<'static, Message> {
    let mut control = toggler(value);
    if enabled { control = control.on_toggle(move |value| Message::Edit(edit(value))); }
    components::preference(title,detail,control.into(),p)
}

fn shortcut_panel<'a>(shortcut: &str, p: Palette) -> Element<'a, Message> {
    components::group([components::preference("Global shortcut", "Open the launcher from anywhere.", keycap::keys(shortcut,false,p),p)],p)
}

fn theme_card(light: bool, sample: Palette, p: Palette, selected: bool, enabled: bool) -> Element<'static, Message> {
    let preview = container(column![
        container(text("Search applications…").size(m::CAPTION).color(sample.muted)).padding(8).width(Length::Fill).style(move |_| sample.surface_panel().border(iced::Border {color: sample.accent, width: 1.0, radius: 6.0.into()})),
        container(row![text("›_").color(sample.accent_bright),text("Ghostty").size(m::BODY).color(sample.selection_text)].spacing(7)).padding(6).width(Length::Fill).style(move |_| iced::widget::container::Style::default().background(sample.selection).border(iced::Border {radius: 4.0.into(), ..Default::default()})),
        container(row![text("◎").color(sample.muted),text("Firefox").size(m::BODY).color(sample.foreground)].spacing(7)).padding([0,6]),
        container(text("")).width(Length::Fill).height(1).style(move |_| sample.divider()),
        row![text("»").color(sample.accent_bright).width(Length::Fill),keycap::key("enter",true,sample),text("Open").size(m::CAPTION).color(sample.muted)].spacing(4).align_y(Alignment::Center),
    ].spacing(6)).padding(10).width(Length::Fill).style(move |_| sample.panel().border(iced::Border {color: sample.border, width: 1.0, radius: 8.0.into()}));
    button(column![preview, row![text(if light { "Forgejo Light" } else { "Forgejo Dark" }).size(m::BODY).color(p.foreground).width(Length::Fill),text(if selected { "✓ Active" } else { "" }).size(m::CAPTION).color(p.accent_bright)].align_y(Alignment::Center)].spacing(10))
        .padding(10).width(Length::Fill).style(move |_, status| { let mut style = controls::style(p, Variant::Outline,status); if selected { style.border.color = p.accent; style.background = Some(p.surface.into()); } style }).on_press_maybe((enabled && !selected).then(|| Message::Edit(Edit::Theme(if light { "forgejo-light" } else { "forgejo-dark" }.into())))).into()
}

#[cfg(feature = "dev-tools")]
fn report<'a>(value: &'a str, empty: &'static str,p: Palette) -> Element<'a, Message> {
    container(text(if value.is_empty() { empty } else { value }).font(iced::Font::MONOSPACE).size(m::CAPTION).color(if value.is_empty() { p.muted } else { p.foreground }).width(Length::Fill))
        .padding(10).width(Length::Fill).style(move |_| p.panel()).into()
}
